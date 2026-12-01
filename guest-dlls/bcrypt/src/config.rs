//! The CNG configuration exports (M9 Task 39 slice 2a, D630 to D637): 20
//! functions over the prefix registry, and `BCryptSetAuditingInterface`.
//!
//! The rules are `crates/cng`'s ([`cng::config`]); this module reads the
//! program's arguments, reaches the registry through ntdll's `Nt*Key` calls
//! ([`NtRegistry`]: every call opens the keys it needs and closes them, so
//! nothing is cached and every process of the prefix sees one
//! configuration, D631 item 1), and hands the answers out in the three
//! sizing forms ([`query`]): an allocated block is a process-heap block,
//! which `BCryptFreeBuffer` frees (D632 item 2, D635 item 5).
//!
//! Configuration writes succeed as for an elevated administrator (D637):
//! no token check here, only the registry's own statuses. Not in this
//! slice: `BCryptRegisterConfigChangeNotify`/`Unregister` (the watcher
//! thread, D635 item 8) and the configuration's effect on
//! `BCryptEnumProviders` and `BCryptOpenAlgorithmProvider` (slice 2b).

use crate::imports as im;
use crate::{ObjectAttributes, UnicodeString, process_heap, ptr};
use alloc::vec::Vec;
use cng::config::block::Block;
use cng::config::ops::{self, Action, Buffer, Query, deliver};
use cng::config::resolve::{self, Request};
use cng::config::{self, Image, Interface, OBJECT_NAME_NOT_FOUND, Registration, Registry, W};
use cng::status::*;
use core::sync::atomic::{AtomicBool, Ordering};

const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_SET_VALUE: u32 = 0x2;
const KEY_ENUMERATE_SUB_KEYS: u32 = 0x8;
const KEY_ALL_ACCESS: u32 = 0xF_003F;
const DELETE: u32 = 0x1_0000;
const KEY_BASIC_INFORMATION: u32 = 0;
const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;
const NO_MORE_ENTRIES: u32 = 0x8000_001A;
const BUFFER_OVERFLOW: u32 = 0x8000_0005;
const HEAP_ZERO_MEMORY: u32 = 0x8;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;

static ROOT: [u16; config::ROOT.len()] = crate::wide(config::ROOT);

/// An open key, closed when dropped.
struct Key(u64);

impl Drop for Key {
    fn drop(&mut self) {
        im::NtClose(self.0);
    }
}

/// `\Registry\Machine\...\Cryptography\<path joined by backslashes>`.
fn full_name(path: &[&[u16]]) -> W {
    let mut n: W = ROOT.to_vec();
    for c in path {
        n.push(u16::from(b'\\'));
        n.extend_from_slice(c);
    }
    n
}

/// `NtOpenKey` of the key at `path` (`STATUS_OBJECT_NAME_NOT_FOUND` when
/// it does not exist).
fn open(path: &[&[u16]], access: u32) -> Result<Key, u32> {
    let name = full_name(path);
    if name.len() * 2 > usize::from(u16::MAX - 1) {
        return Err(OBJECT_NAME_NOT_FOUND);
    }
    let mut us = UnicodeString::of(&name);
    let mut oa = ObjectAttributes::named(&mut us);
    let mut h = 0u64;
    match im::NtOpenKey(ptr::addr_of(&mut h), access, ptr::addr_of(&mut oa)) {
        SUCCESS => Ok(Key(h)),
        e => Err(e),
    }
}

/// The registry through ntdll (D631 item 1).
pub struct NtRegistry;

impl Registry for NtRegistry {
    fn subkeys(&mut self, path: &[&[u16]]) -> Result<Vec<W>, u32> {
        let k = open(path, KEY_ENUMERATE_SUB_KEYS)?;
        let mut out = Vec::new();
        let mut buf: Vec<u8> = alloc::vec![0; 1024];
        let mut i = 0u32;
        loop {
            let mut got = 0u32;
            let st = im::NtEnumerateKey(
                k.0,
                i,
                KEY_BASIC_INFORMATION,
                buf.as_mut_ptr() as u64,
                buf.len() as u32,
                ptr::addr_of(&mut got),
            );
            match st {
                SUCCESS => {
                    // KEY_BASIC_INFORMATION: LastWriteTime, TitleIndex,
                    // NameLength, Name.
                    let n = u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]) as usize;
                    let name = buf[16..16 + n].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                    out.push(name);
                    i += 1;
                }
                NO_MORE_ENTRIES => return Ok(out),
                BUFFER_OVERFLOW | BUFFER_TOO_SMALL if got as usize > buf.len() => buf.resize(got as usize, 0),
                e => return Err(e),
            }
        }
    }

    fn get(&mut self, path: &[&[u16]], name: &[u16]) -> Result<Option<(u32, Vec<u8>)>, u32> {
        let k = open(path, KEY_QUERY_VALUE)?;
        let mut us = UnicodeString::of(name);
        let mut buf: Vec<u8> = alloc::vec![0; 512];
        loop {
            let mut got = 0u32;
            let st = im::NtQueryValueKey(
                k.0,
                ptr::addr_of(&mut us),
                KEY_VALUE_PARTIAL_INFORMATION,
                buf.as_mut_ptr() as u64,
                buf.len() as u32,
                ptr::addr_of(&mut got),
            );
            match st {
                SUCCESS => {
                    // KEY_VALUE_PARTIAL_INFORMATION: TitleIndex, Type,
                    // DataLength, Data.
                    let ty = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
                    let n = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]) as usize;
                    return Ok(Some((ty, buf[12..12 + n].to_vec())));
                }
                OBJECT_NAME_NOT_FOUND => return Ok(None),
                BUFFER_OVERFLOW | BUFFER_TOO_SMALL if got as usize > buf.len() => buf.resize(got as usize, 0),
                e => return Err(e),
            }
        }
    }

    fn create(&mut self, path: &[&[u16]]) -> Result<(), u32> {
        let mut us = UnicodeString::of(&ROOT);
        let mut oa = ObjectAttributes::named(&mut us);
        let mut h = 0u64;
        let st = im::NtCreateKey(ptr::addr_of(&mut h), KEY_ALL_ACCESS, ptr::addr_of(&mut oa), 0, 0, 0, 0);
        if st != SUCCESS {
            return Err(st);
        }
        let mut parent = Key(h);
        for c in path.iter().flat_map(|c| c.split(|&u| u == u16::from(b'\\'))) {
            let mut us = UnicodeString::of(c);
            let mut oa = ObjectAttributes {
                length: core::mem::size_of::<ObjectAttributes>() as u32,
                root: parent.0,
                name: ptr::addr_of(&mut us),
                attributes: OBJ_CASE_INSENSITIVE,
                security_descriptor: 0,
                security_qos: 0,
            };
            let mut h = 0u64;
            let st = im::NtCreateKey(ptr::addr_of(&mut h), KEY_ALL_ACCESS, ptr::addr_of(&mut oa), 0, 0, 0, 0);
            if st != SUCCESS {
                return Err(st);
            }
            parent = Key(h);
        }
        Ok(())
    }

    fn set(&mut self, path: &[&[u16]], name: &[u16], ty: u32, data: &[u8]) -> Result<(), u32> {
        let k = open(path, KEY_SET_VALUE)?;
        let mut us = UnicodeString::of(name);
        match im::NtSetValueKey(k.0, ptr::addr_of(&mut us), 0, ty, data.as_ptr() as u64, data.len() as u32) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    }

    fn delete_value(&mut self, path: &[&[u16]], name: &[u16]) -> Result<(), u32> {
        let k = open(path, KEY_SET_VALUE)?;
        let mut us = UnicodeString::of(name);
        match im::NtDeleteValueKey(k.0, ptr::addr_of(&mut us)) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    }

    fn delete_tree(&mut self, path: &[&[u16]]) -> Result<(), u32> {
        for sub in self.subkeys(path)? {
            let mut p: Vec<&[u16]> = path.to_vec();
            p.push(&sub);
            self.delete_tree(&p)?;
        }
        let k = open(path, DELETE)?;
        match im::NtDeleteKey(k.0) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    }
}

/// The process's writers take turns, so a read-modify-write of a list is
/// whole within the process (r1 `concurrent-result`: every list whole).
static WRITING: AtomicBool = AtomicBool::new(false);

fn exclusive<T>(f: impl FnOnce(&mut NtRegistry) -> T) -> T {
    while WRITING.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        im::NtYieldExecution();
    }
    let r = f(&mut NtRegistry);
    WRITING.store(false, Ordering::Release);
    r
}

fn status(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(SUCCESS)
}

/// The NUL-terminated string at `p`, `None` for NULL; a bad pointer faults
/// as Windows' string read does (r1 `hazard-pointers create-name=exc:`).
fn string(p: u64) -> Option<W> {
    (p != 0).then(|| (0..ptr::wcslen(p)).map(|i| ptr::read_u16(p + 2 * i as u64)).collect())
}

/// A `CRYPT_CONTEXT_CONFIG` or `CRYPT_CONTEXT_FUNCTION_CONFIG`.
fn cfg(p: u64) -> Option<(u32, u32)> {
    (p != 0).then(|| (ptr::read_u32(p), ptr::read_u32(p + 4)))
}

/// A `CRYPT_IMAGE_REG` (pointer at `p`).
fn image(p: u64) -> Option<Image> {
    if p == 0 {
        return None;
    }
    let n = ptr::read_u32(p + 8);
    let array = ptr::read_u64(p + 16);
    let mut interfaces = Vec::new();
    for i in 0..u64::from(n) {
        let f = ptr::read_u64(array + 8 * i);
        if f == 0 {
            continue;
        }
        let count = ptr::read_u32(f + 8);
        let names = ptr::read_u64(f + 16);
        let functions = (0..u64::from(count)).filter_map(|j| string(ptr::read_u64(names + 8 * j))).collect::<Vec<_>>();
        interfaces.push(Interface { id: ptr::read_u32(f), flags: ptr::read_u32(f + 4), functions });
    }
    Some(Image { image: string(ptr::read_u64(p)).unwrap_or_default(), interfaces })
}

/// A `CRYPT_PROVIDER_REG`.
fn registration(p: u64) -> Option<Registration> {
    if p == 0 {
        return None;
    }
    let n = ptr::read_u32(p);
    let array = ptr::read_u64(p + 8);
    let aliases = (0..u64::from(n)).filter_map(|i| string(ptr::read_u64(array + 8 * i))).collect();
    Some(Registration { aliases, um: image(ptr::read_u64(p + 16)), km: image(ptr::read_u64(p + 24)) })
}

/// One query (D635 item 5): `pcbBuffer` NULL is `STATUS_INVALID_PARAMETER`;
/// `ppBuffer` NULL a size query; `*ppBuffer` NULL a process-heap block of
/// at least 384 bytes; otherwise the program's buffer of `*pcbBuffer`
/// bytes ([`deliver`]).
fn query(q: Query, pcb: u64, pp: u64, answer: impl FnOnce(&mut NtRegistry) -> Result<Block, u32>) -> u32 {
    if pcb == 0 {
        return INVALID_PARAMETER;
    }
    let buf = if pp == 0 {
        Buffer::Size
    } else if ptr::read_u64(pp) == 0 {
        Buffer::Allocate
    } else {
        Buffer::Caller(ptr::read_u32(pcb))
    };
    let a = exclusive(answer);
    let d = deliver(q, &a, buf);
    match (d.action, &a) {
        (Action::Allocate(n), Ok(b)) => {
            let p = im::RtlAllocateHeap(process_heap(), HEAP_ZERO_MEMORY, u64::from(n));
            if p == 0 {
                return NO_MEMORY;
            }
            b.write(p, ptr::bytes_mut(p, b.bytes.len()));
            ptr::write_u64(pp, p);
        }
        (Action::Write, Ok(b)) => {
            let dst = ptr::read_u64(pp);
            ptr::probe_write(dst, b.bytes.len() as u64);
            b.write(dst, ptr::bytes_mut(dst, b.bytes.len()));
        }
        (Action::Prefix(n), Ok(b)) => {
            let dst = ptr::read_u64(pp);
            ptr::probe_write(dst, n as u64);
            ptr::bytes_mut(dst, n).copy_from_slice(&b.bytes[..n]);
        }
        _ => {}
    }
    if let Some(s) = d.size {
        ptr::write_u32(pcb, s);
    }
    d.status
}

// ------------------------------------------------------------ contexts

/// `NTSTATUS BCryptCreateContext(ULONG dwTable, LPCWSTR pszContext,
/// PCRYPT_CONTEXT_CONFIG pConfig)` ([`ops::create_context`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptCreateContext(table: u32, ctx: u64, config: u64) -> u32 {
    let (name, c) = (string(ctx), cfg(config));
    status(exclusive(|r| ops::create_context(r, table, name.as_deref(), c)))
}

/// `NTSTATUS BCryptDeleteContext(ULONG dwTable, LPCWSTR pszContext)`
/// ([`ops::delete_context`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDeleteContext(table: u32, ctx: u64) -> u32 {
    let name = string(ctx);
    status(exclusive(|r| ops::delete_context(r, table, name.as_deref())))
}

/// `NTSTATUS BCryptConfigureContext(ULONG dwTable, LPCWSTR pszContext,
/// PCRYPT_CONTEXT_CONFIG pConfig)` ([`ops::configure_context`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptConfigureContext(table: u32, ctx: u64, config: u64) -> u32 {
    let (name, c) = (string(ctx), cfg(config));
    status(exclusive(|r| ops::configure_context(r, table, name.as_deref(), c)))
}

/// `NTSTATUS BCryptQueryContextConfiguration(ULONG dwTable, LPCWSTR
/// pszContext, ULONG *pcbBuffer, PCRYPT_CONTEXT_CONFIG *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryContextConfiguration(table: u32, ctx: u64, pcb: u64, pp: u64) -> u32 {
    let name = string(ctx);
    query(Query::ContextConfig, pcb, pp, |r| ops::context_config(r, table, name.as_deref()))
}

/// `NTSTATUS BCryptEnumContexts(ULONG dwTable, ULONG *pcbBuffer,
/// PCRYPT_CONTEXTS *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContexts(table: u32, pcb: u64, pp: u64) -> u32 {
    query(Query::Contexts, pcb, pp, |r| ops::enum_contexts(r, table))
}

// ------------------------------------------------------------ functions

/// `NTSTATUS BCryptAddContextFunction(ULONG dwTable, LPCWSTR pszContext,
/// ULONG dwInterface, LPCWSTR pszFunction, ULONG dwPosition)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptAddContextFunction(table: u32, ctx: u64, iface: u32, func: u64, pos: u32) -> u32 {
    let (c, f) = (string(ctx), string(func));
    status(exclusive(|r| ops::add_function(r, table, c.as_deref(), iface, f.as_deref(), pos)))
}

/// `NTSTATUS BCryptRemoveContextFunction(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRemoveContextFunction(table: u32, ctx: u64, iface: u32, func: u64) -> u32 {
    let (c, f) = (string(ctx), string(func));
    status(exclusive(|r| ops::remove_function(r, table, c.as_deref(), iface, f.as_deref())))
}

/// `NTSTATUS BCryptEnumContextFunctions(ULONG dwTable, LPCWSTR pszContext,
/// ULONG dwInterface, ULONG *pcbBuffer, PCRYPT_CONTEXT_FUNCTIONS
/// *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContextFunctions(table: u32, ctx: u64, iface: u32, pcb: u64, pp: u64) -> u32 {
    let c = string(ctx);
    query(Query::Functions, pcb, pp, |r| ops::enum_functions(r, table, c.as_deref(), iface))
}

/// `NTSTATUS BCryptConfigureContextFunction(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction,
/// PCRYPT_CONTEXT_FUNCTION_CONFIG pConfig)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptConfigureContextFunction(table: u32, ctx: u64, iface: u32, func: u64, config: u64) -> u32 {
    let (c, f, k) = (string(ctx), string(func), cfg(config));
    status(exclusive(|r| ops::configure_function(r, table, c.as_deref(), iface, f.as_deref(), k)))
}

/// `NTSTATUS BCryptQueryContextFunctionConfiguration(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, ULONG *pcbBuffer,
/// PCRYPT_CONTEXT_FUNCTION_CONFIG *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryContextFunctionConfiguration(
    table: u32,
    ctx: u64,
    iface: u32,
    func: u64,
    pcb: u64,
    pp: u64,
) -> u32 {
    let (c, f) = (string(ctx), string(func));
    query(Query::FunctionConfig, pcb, pp, |r| ops::function_config(r, table, c.as_deref(), iface, f.as_deref()))
}

/// `NTSTATUS BCryptEnumContextFunctionProviders(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, ULONG *pcbBuffer,
/// PCRYPT_CONTEXT_FUNCTION_PROVIDERS *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContextFunctionProviders(
    table: u32,
    ctx: u64,
    iface: u32,
    func: u64,
    pcb: u64,
    pp: u64,
) -> u32 {
    let (c, f) = (string(ctx), string(func));
    query(Query::FunctionProviders, pcb, pp, |r| {
        ops::enum_function_providers(r, table, c.as_deref(), iface, f.as_deref())
    })
}

/// `NTSTATUS BCryptAddContextFunctionProvider(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR pszProvider,
/// ULONG dwPosition)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptAddContextFunctionProvider(
    table: u32,
    ctx: u64,
    iface: u32,
    func: u64,
    prov: u64,
    pos: u32,
) -> u32 {
    let (c, f, p) = (string(ctx), string(func), string(prov));
    status(exclusive(|r| ops::add_function_provider(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref(), pos)))
}

/// `NTSTATUS BCryptRemoveContextFunctionProvider(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR
/// pszProvider)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRemoveContextFunctionProvider(
    table: u32,
    ctx: u64,
    iface: u32,
    func: u64,
    prov: u64,
) -> u32 {
    let (c, f, p) = (string(ctx), string(func), string(prov));
    status(exclusive(|r| ops::remove_function_provider(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref())))
}

/// `NTSTATUS BCryptSetContextFunctionProperty(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR pszProperty,
/// ULONG cbValue, PUCHAR pbValue)`: `cbValue` bytes of a non-NULL value.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptSetContextFunctionProperty(
    table: u32,
    ctx: u64,
    iface: u32,
    func: u64,
    prop: u64,
    cb: u32,
    value: u64,
) -> u32 {
    let (c, f, p) = (string(ctx), string(func), string(prop));
    let v: Option<Vec<u8>> = (value != 0).then(|| {
        ptr::probe_read(value, u64::from(cb));
        ptr::bytes(value, cb as usize).to_vec()
    });
    status(exclusive(|r| ops::set_property(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref(), v.as_deref())))
}

/// `NTSTATUS BCryptQueryContextFunctionProperty(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR pszProperty,
/// ULONG *pcbValue, PUCHAR *ppbValue)`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptQueryContextFunctionProperty(
    table: u32,
    ctx: u64,
    iface: u32,
    func: u64,
    prop: u64,
    pcb: u64,
    pp: u64,
) -> u32 {
    let (c, f, p) = (string(ctx), string(func), string(prop));
    query(Query::Property, pcb, pp, |r| ops::query_property(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref()))
}

// ------------------------------------------------------------ providers

/// `NTSTATUS BCryptResolveProviders(LPCWSTR pszContext, ULONG dwInterface,
/// LPCWSTR pszFunction, LPCWSTR pszProvider, ULONG dwMode, ULONG dwFlags,
/// ULONG *pcbBuffer, PCRYPT_PROVIDER_REFS *ppBuffer)`
/// ([`resolve::resolve`]).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptResolveProviders(
    ctx: u64,
    iface: u32,
    func: u64,
    prov: u64,
    mode: u32,
    flags: u32,
    pcb: u64,
    pp: u64,
) -> u32 {
    let (c, f, p) = (string(ctx), string(func), string(prov));
    query(Query::Resolve, pcb, pp, |r| {
        let q = Request {
            context: c.as_deref(),
            interface: iface,
            function: f.as_deref(),
            provider: p.as_deref(),
            mode,
            flags,
        };
        resolve::resolve(r, &q)
    })
}

/// `NTSTATUS BCryptEnumRegisteredProviders(ULONG *pcbBuffer,
/// PCRYPT_PROVIDERS *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumRegisteredProviders(pcb: u64, pp: u64) -> u32 {
    query(Query::Registered, pcb, pp, ops::enum_registered)
}

/// `NTSTATUS BCryptQueryProviderRegistration(LPCWSTR pszProvider, ULONG
/// dwMode, ULONG dwInterface, ULONG *pcbBuffer, PCRYPT_PROVIDER_REG
/// *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryProviderRegistration(prov: u64, mode: u32, iface: u32, pcb: u64, pp: u64) -> u32 {
    let p = string(prov);
    query(Query::Registration, pcb, pp, |r| ops::query_registration(r, p.as_deref(), mode, iface))
}

/// `NTSTATUS BCryptRegisterProvider(LPCWSTR pszProvider, ULONG dwFlags,
/// PCRYPT_PROVIDER_REG pReg)` ([`ops::register_provider`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRegisterProvider(prov: u64, flags: u32, reg: u64) -> u32 {
    let (p, g) = (string(prov), registration(reg));
    status(exclusive(|r| ops::register_provider(r, p.as_deref(), flags, g.as_ref())))
}

/// `NTSTATUS BCryptUnregisterProvider(LPCWSTR pszProvider)`
/// ([`ops::unregister_provider`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptUnregisterProvider(prov: u64) -> u32 {
    let p = string(prov);
    status(exclusive(|r| ops::unregister_provider(r, p.as_deref())))
}

/// `BCryptSetAuditingInterface` (no published prototype): 26100 answers
/// `STATUS_PRIVILEGE_NOT_HELD` to an elevated administrator, for NULL and
/// for a table, and never calls the table (r1 `audit-*`, D635 item 10);
/// minwine's processes are that administrator (D637). A caller holding the
/// privilege is unobserved.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptSetAuditingInterface() -> u32 {
    config::set_auditing_interface()
}
