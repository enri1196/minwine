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
//! no token check here, only the registry's own statuses. Writes take a
//! named mutant shared by the prefix's processes ([`write`], D639 item 6)
//! and set this process's notification events; a watcher thread brings
//! other processes' changes (`BCryptRegisterConfigChangeNotify`, D639
//! item 4). Opening and enumerating through the configuration are
//! `crate`'s `BCryptOpenAlgorithmProvider` and `BCryptEnumProviders` over
//! [`cng::config::open`] (D639 item 5).

use crate::imports::{self as im, HeapBlock};
use crate::ptr::{self, GuestPtr};
use alloc::vec::Vec;
use cng::config::block::Block;
use cng::config::ops::{self, Action, Buffer, Query, deliver};
use cng::config::resolve::{self, Request};
use cng::config::{
    self, CryptContextConfig, CryptImageReg, CryptInterfaceReg, CryptProviderReg, Image, Interface,
    OBJECT_NAME_NOT_FOUND, Registration, Registry, W,
};
use cng::status::*;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{
    AnsiString, BuffPtr, IoStatusBlock, KeyBasicInformation, KeyValueFullInformation, KeyValuePartialInformation,
    KuserSharedData, ObjectAttributes, Plain, UnicodeString,
};

const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_SET_VALUE: u32 = 0x2;
const KEY_ENUMERATE_SUB_KEYS: u32 = 0x8;
const KEY_ALL_ACCESS: u32 = 0xF_003F;
const DELETE: u32 = 0x1_0000;
const KEY_BASIC_INFORMATION: u32 = 0;
const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;
const KEY_VALUE_FULL_INFORMATION: u32 = 1;
const KEY_NOTIFY: u32 = 0x10;
const OBJECT_PATH_NOT_FOUND: u32 = 0xC000_003A;
const STATUS_ABANDONED: u32 = 0x80;
const EVENT_ALL_ACCESS: u32 = 0x1F_0003;
const MUTANT_ALL_ACCESS: u32 = 0x1F_0001;
const THREAD_ALL_ACCESS: u32 = 0x1F_FFFF;
const SYNCHRONIZATION_EVENT: u32 = 1;
const OBJ_OPENIF: u32 = 0x80;
/// `REG_NOTIFY_CHANGE_NAME | ATTRIBUTES | LAST_SET | SECURITY`.
const NOTIFY_ANY: u32 = 0xF;
const WAIT_ANY: u32 = 1;
const CURRENT_PROCESS: u64 = u64::MAX;
const NO_MORE_ENTRIES: u32 = 0x8000_001A;
const BUFFER_OVERFLOW: u32 = 0x8000_0005;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;

static ROOT: [u16; config::ROOT.len()] = crate::wide(config::ROOT);
static POLICY: [u16; config::POLICY.len()] = crate::wide(config::POLICY);
static FUNCTIONS: [u16; 9] = crate::wide("Functions");
static CONFIGURATION: [u16; 13] = crate::wide("Configuration");
static PROVIDERS: [u16; 9] = crate::wide("Providers");
static MUTANT: [u16; WRITER_LOCK.len()] = crate::wide(WRITER_LOCK);

/// The writers' lock (D639 item 6): a named mutant in the prefix's shared
/// named-object namespace (D532), one more object than 26100 makes there.
const WRITER_LOCK: &str = r"\BaseNamedObjects\minwine-bcrypt-cng-configuration-writer";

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
    let mut us = UnicodeString::counted(BuffPtr::of(&name), name.len());
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    let mut h = 0u64;
    match im::NtOpenKey(ptr::addr_of(&mut h), access, ptr::addr_of(&mut oa)) {
        SUCCESS => Ok(Key(h)),
        e => Err(e),
    }
}

/// The value `name` of the open key `key` (`None` when absent).
fn query_value(key: u64, name: &[u16]) -> Result<Option<(u32, Vec<u8>)>, u32> {
    let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
    let mut buf: Vec<u8> = alloc::vec![0; 512];
    loop {
        let mut got = 0u32;
        let st = im::NtQueryValueKey(
            key,
            ptr::addr_of(&mut us),
            KEY_VALUE_PARTIAL_INFORMATION,
            buf.as_mut_ptr() as u64,
            buf.len() as u32,
            ptr::addr_of(&mut got),
        );
        match st {
            SUCCESS => {
                let v = KeyValuePartialInformation::read_from(&buf).expect("the buffer holds the fixed part");
                let at = KeyValuePartialInformation::SIZE;
                return Ok(Some((v.type_, buf[at..at + v.data_length as usize].to_vec())));
            }
            OBJECT_NAME_NOT_FOUND => return Ok(None),
            BUFFER_OVERFLOW | BUFFER_TOO_SMALL if got as usize > buf.len() => buf.resize(got as usize, 0),
            e => return Err(e),
        }
    }
}

/// ntdll's loader for opening through a registered provider (D639 item 5).
pub struct NtLoader {
    /// The open's `phAlgorithm` and `dwFlags`, for the router (D641 item 2).
    pub out: u64,
    pub flags: u32,
}

impl cng::config::open::Loader for NtLoader {
    /// `<NtSystemRoot>\System32\<name>` by full path (D643): the system
    /// directory only, never the program's or the search path.
    fn load(&mut self, name: &[u16]) -> Result<u64, u32> {
        let kusd = GuestPtr::<KuserSharedData>::new(nt_types::layout::KUSER_SHARED_DATA);
        let root = field!(kusd, KuserSharedData.nt_system_root).cast::<u16>();
        let mut path: Vec<u16> = (0..).map(|i| root.add(i).read()).take_while(|&c| c != 0).collect();
        path.extend(r"\System32\".encode_utf16());
        path.extend_from_slice(name);
        let mut us = UnicodeString::counted(BuffPtr::of(&path), path.len());
        let mut h = 0u64;
        match im::LdrLoadDll(0, 0, ptr::addr_of(&mut us), ptr::addr_of(&mut h)) {
            SUCCESS => Ok(h),
            e => Err(e),
        }
    }
    fn export(&mut self, module: u64, name: &str) -> Option<u64> {
        let mut a = AnsiString {
            length: name.len() as u16,
            maximum_length: name.len() as u16,
            buffer: BuffPtr::of(name.as_bytes()),
        };
        let mut addr = 0u64;
        let st = im::LdrGetProcedureAddress(module, ptr::addr_of(&mut a), 0, ptr::addr_of(&mut addr));
        (st == SUCCESS && addr != 0).then_some(addr)
    }
    fn unload(&mut self, module: u64) {
        im::LdrUnloadDll(module);
    }
    fn route(&mut self, module: u64, f: u64, iface: u32, provider: &[u16], alg: &[u16]) -> cng::config::open::Outcome {
        crate::router::open(self.out, self.flags, module, f, iface, provider, alg)
    }
    fn chosen(&mut self, alg: &[u16]) -> Option<W> {
        crate::router::chosen(alg)
    }
    fn choose(&mut self, alg: &[u16], provider: &[u16]) {
        crate::router::choose(alg, provider)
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
                    let k = KeyBasicInformation::read_from(&buf).expect("the buffer holds the fixed part");
                    let at = KeyBasicInformation::SIZE;
                    let name = buf[at..at + k.name_length as usize]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_le_bytes(*c))
                        .collect();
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
        query_value(k.0, name)
    }

    fn create(&mut self, path: &[&[u16]]) -> Result<(), u32> {
        let mut us = UnicodeString::counted(BuffPtr::of(&ROOT), ROOT.len());
        let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
        let mut h = 0u64;
        let st = im::NtCreateKey(ptr::addr_of(&mut h), KEY_ALL_ACCESS, ptr::addr_of(&mut oa), 0, 0, 0, 0);
        if st != SUCCESS {
            return Err(st);
        }
        let mut parent = Key(h);
        for c in path.iter().flat_map(|c| c.split(|&u| u == u16::from(b'\\'))) {
            let mut us = UnicodeString::counted(BuffPtr::of(c), c.len());
            let oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
            let mut oa = ObjectAttributes { root_directory: nt_types::narrow(parent.0), ..oa };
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
        let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
        match im::NtSetValueKey(k.0, ptr::addr_of(&mut us), 0, ty, data.as_ptr() as u64, data.len() as u32) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    }

    fn delete_value(&mut self, path: &[&[u16]], name: &[u16]) -> Result<(), u32> {
        let k = open(path, KEY_SET_VALUE)?;
        let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
        match im::NtDeleteValueKey(k.0, ptr::addr_of(&mut us)) {
            SUCCESS => Ok(()),
            e => Err(e),
        }
    }

    fn values(&mut self, path: &[&[u16]]) -> Result<Vec<(W, u32, Vec<u8>)>, u32> {
        let k = open(path, KEY_QUERY_VALUE)?;
        let mut out = Vec::new();
        let mut buf: Vec<u8> = alloc::vec![0; 1024];
        let mut i = 0u32;
        loop {
            let mut got = 0u32;
            let st = im::NtEnumerateValueKey(
                k.0,
                i,
                KEY_VALUE_FULL_INFORMATION,
                buf.as_mut_ptr() as u64,
                buf.len() as u32,
                ptr::addr_of(&mut got),
            );
            match st {
                SUCCESS => {
                    let v = KeyValueFullInformation::read_from(&buf).expect("the buffer holds the fixed part");
                    let (off, len) = (v.data_offset as usize, v.data_length as usize);
                    let at = KeyValueFullInformation::SIZE;
                    let name = buf[at..at + v.name_length as usize]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_le_bytes(*c))
                        .collect();
                    out.push((name, v.type_, buf[off..off + len].to_vec()));
                    i += 1;
                }
                NO_MORE_ENTRIES => return Ok(out),
                BUFFER_OVERFLOW | BUFFER_TOO_SMALL if got as usize > buf.len() => buf.resize(got as usize, 0),
                e => return Err(e),
            }
        }
    }

    /// `KEY_BASIC_INFORMATION.LastWriteTime` through `NtQueryKey` (D647
    /// item 6).
    fn written(&mut self, path: &[&[u16]]) -> Result<u64, u32> {
        let k = open(path, KEY_QUERY_VALUE)?;
        let mut buf = [0u8; 600];
        let mut got = 0u32;
        let st = im::NtQueryKey(
            k.0,
            KEY_BASIC_INFORMATION,
            buf.as_mut_ptr() as u64,
            buf.len() as u32,
            ptr::addr_of(&mut got),
        );
        match st {
            SUCCESS | BUFFER_OVERFLOW => {
                let k = KeyBasicInformation::read_from(&buf).expect("the buffer holds the fixed part");
                Ok(k.last_write_time as u64)
            }
            e => Err(e),
        }
    }

    fn policy(&mut self) -> Result<Option<(u32, Vec<u8>)>, u32> {
        let mut us = UnicodeString::counted(BuffPtr::of(&POLICY), POLICY.len());
        let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
        let mut h = 0u64;
        match im::NtOpenKey(ptr::addr_of(&mut h), KEY_QUERY_VALUE, ptr::addr_of(&mut oa)) {
            SUCCESS => {}
            OBJECT_NAME_NOT_FOUND | OBJECT_PATH_NOT_FOUND => return Ok(None),
            e => return Err(e),
        }
        let k = Key(h);
        query_value(k.0, &FUNCTIONS)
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

/// The writers' mutant, opened at the first write (0 until then).
static WRITER: AtomicU64 = AtomicU64::new(0);

/// The writers' mutant, created or opened (`OBJ_OPENIF`).
fn writer_lock() -> Result<u64, u32> {
    let h = WRITER.load(Ordering::Acquire);
    if h != 0 {
        return Ok(h);
    }
    let mut us = UnicodeString::counted(BuffPtr::of(&MUTANT), MUTANT.len());
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    oa.attributes = OBJ_OPENIF;
    let mut m = 0u64;
    let st = im::NtCreateMutant(ptr::addr_of(&mut m), MUTANT_ALL_ACCESS, ptr::addr_of(&mut oa), 0);
    if st & 0xC000_0000 == 0xC000_0000 {
        return Err(st);
    }
    match WRITER.compare_exchange(0, m, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Ok(m),
        Err(winner) => {
            im::NtClose(m);
            Ok(winner)
        }
    }
}

/// A configuration write (D639 item 6): every process of the prefix takes
/// the writers' mutant around its read-modify-write, so lists stay whole
/// across processes (r1 `concurrent-result`); a writer that died leaves it
/// abandoned, which counts as acquired. A write that succeeds sets this
/// process's notification events at once (D639 item 4).
fn write(f: impl FnOnce(&mut NtRegistry) -> Result<(), u32>) -> u32 {
    let m = match writer_lock() {
        Ok(m) => m,
        Err(e) => return e,
    };
    match im::NtWaitForSingleObject(m, 0, 0) {
        SUCCESS | STATUS_ABANDONED => {}
        e => return e,
    }
    OWN_WRITES.fetch_add(1, Ordering::AcqRel);
    let r = f(&mut NtRegistry);
    OWN_WRITES.fetch_add(1, Ordering::AcqRel);
    im::NtReleaseMutant(m, 0);
    match r {
        Ok(()) => {
            signal_all();
            SUCCESS
        }
        Err(e) => e,
    }
}

// ------------------------------------------------------------ notification

/// The events `BCryptRegisterConfigChangeNotify` made, 0 for a free slot.
static EVENTS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
/// The watcher thread runs.
static WATCHING: AtomicBool = AtomicBool::new(false);

/// Set every registered event.
fn signal_all() {
    for e in &EVENTS {
        let h = e.load(Ordering::Acquire);
        if h != 0 {
            im::NtSetEvent(h, 0);
        }
    }
}

/// `KEY_NOTIFY` on `Configuration` or `Providers` below [`ROOT`].
fn notify_key(name: &[u16]) -> Option<u64> {
    open(&[name], KEY_NOTIFY).ok().map(|k| {
        let h = k.0;
        core::mem::forget(k);
        h
    })
}

/// Writes this process makes, counted at their start and end: the watcher
/// leaves a change to them, whose events are set already ([`write`]).
static OWN_WRITES: AtomicU64 = AtomicU64::new(0);

/// The watcher's quiet period: completions closer together are one change.
const QUIET_100NS: i64 = -500_000;
/// `STATUS_TIMEOUT`.
const TIMEOUT: u32 = 0x102;

/// The watcher (D639 item 4, D635 item 8): `NtNotifyChangeKey` (subtree,
/// any change) on `Configuration` and `Providers`, each with an event of
/// its own. When either completes, it is armed again and the watcher waits
/// until neither completes for 50 ms (one write is several registry
/// changes; the events are auto-reset, so a change sets them once, as
/// 26100's `notify-create-context e1-again=timeout`); then every
/// registered event is set, unless this process wrote meanwhile (its write
/// set them already). Another process's writes reach this process this
/// way; so does a direct registry write (a recorded difference).
extern "system" fn watcher(_: Ptr) -> u32 {
    let keys = [notify_key(&CONFIGURATION), notify_key(&PROVIDERS)];
    // The waits take an array of `HANDLE`s: 4 bytes each in a 32-bit process.
    let mut events = [0 as nt_types::Ptr; 2];
    let mut iosb = [IoStatusBlock::default(); 2];
    for e in &mut events {
        im::NtCreateEvent(ptr::addr_of(e), EVENT_ALL_ACCESS, 0, SYNCHRONIZATION_EVENT, 0);
    }
    let arm = |i: usize, iosb: &mut [IoStatusBlock; 2]| {
        if let Some(k) = keys[i] {
            im::NtNotifyChangeKey(
                k,
                nt_types::wide(events[i]),
                0,
                0,
                ptr::addr_of(&mut iosb[i]),
                NOTIFY_ANY,
                1,
                0,
                0,
                1,
            );
        }
    };
    arm(0, &mut iosb);
    arm(1, &mut iosb);
    let mut seen = OWN_WRITES.load(Ordering::Acquire);
    loop {
        let st = im::NtWaitForMultipleObjects(2, events.as_ptr() as u64, WAIT_ANY, 0, 0);
        if st > 1 {
            return st;
        }
        arm(st as usize, &mut iosb);
        loop {
            let mut quiet = QUIET_100NS;
            let st = im::NtWaitForMultipleObjects(2, events.as_ptr() as u64, WAIT_ANY, 0, ptr::addr_of(&mut quiet));
            match st {
                0 | 1 => arm(st as usize, &mut iosb),
                TIMEOUT => break,
                e => return e,
            }
        }
        let now = OWN_WRITES.load(Ordering::Acquire);
        if now == seen {
            signal_all();
        }
        seen = now;
    }
}

/// Start the watcher once per process.
fn start_watcher() {
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut t = 0u64;
    let st = im::NtCreateThreadEx(
        ptr::addr_of(&mut t),
        THREAD_ALL_ACCESS,
        0,
        CURRENT_PROCESS,
        watcher as extern "system" fn(Ptr) -> u32 as usize as u64,
        0,
        0,
        0,
        0,
        0,
        0,
    );
    if st == SUCCESS {
        im::NtClose(t);
    } else {
        WATCHING.store(false, Ordering::Release);
    }
}

/// `NTSTATUS BCryptRegisterConfigChangeNotify(HANDLE *phEvent)` (D639 item
/// 4, r1 `notify-register`): a new unnamed auto-reset (`SynchronizationEvent`)
/// event with `EVENT_ALL_ACCESS`, not inheritable, each registration its
/// own; NULL is `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRegisterConfigChangeNotify(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return INVALID_PARAMETER;
    }
    let mut h = 0u64;
    let st = im::NtCreateEvent(ptr::addr_of(&mut h), EVENT_ALL_ACCESS, 0, SYNCHRONIZATION_EVENT, 0);
    if st != SUCCESS {
        return st;
    }
    if !EVENTS.iter().any(|e| e.compare_exchange(0, h, Ordering::AcqRel, Ordering::Acquire).is_ok()) {
        im::NtClose(h);
        return NO_MEMORY;
    }
    start_watcher();
    ptr::write_ptr(out, h);
    SUCCESS
}

/// `NTSTATUS BCryptUnregisterConfigChangeNotify(HANDLE hEvent)` (D639 item
/// 4, r1 `notify-unregister`): the handle out of the list and closed, the
/// close's status returned, for a handle the list never held too (a second
/// call `STATUS_INVALID_HANDLE`); NULL is `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptUnregisterConfigChangeNotify(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    if h == 0 {
        return INVALID_PARAMETER;
    }
    for e in &EVENTS {
        let _ = e.compare_exchange(h, 0, Ordering::AcqRel, Ordering::Acquire);
    }
    im::NtClose(h)
}

/// The NUL-terminated string at `p`, `None` for NULL; a bad pointer faults
/// as Windows' string read does (r1 `hazard-pointers create-name=exc:`).
pub(crate) fn string(p: u64) -> Option<W> {
    (p != 0).then(|| ptr::wide_str(GuestPtr::new(p)).iter().collect())
}

/// A `CRYPT_CONTEXT_CONFIG` or `CRYPT_CONTEXT_FUNCTION_CONFIG`.
fn cfg(p: u64) -> Option<(u32, u32)> {
    let p = GuestPtr::<CryptContextConfig>::new(p);
    (!p.is_null()).then(|| (field!(p, CryptContextConfig.flags).read(), field!(p, CryptContextConfig.reserved).read()))
}

/// A `CRYPT_IMAGE_REG` (pointer at `p`).
fn image(p: u64) -> Option<Image> {
    if p == 0 {
        return None;
    }
    let p = GuestPtr::<CryptImageReg>::new(p);
    let n = field!(p, CryptImageReg.c_interfaces).read();
    let array = GuestPtr::<Ptr>::new(nt_types::wide(field!(p, CryptImageReg.rgp_interfaces).read()));
    let mut interfaces = Vec::new();
    for i in 0..n as usize {
        let f = array.add(i).read();
        if f == 0 {
            continue;
        }
        let f = GuestPtr::<CryptInterfaceReg>::new(nt_types::wide(f));
        let count = field!(f, CryptInterfaceReg.c_functions).read();
        let names = GuestPtr::<Ptr>::new(nt_types::wide(field!(f, CryptInterfaceReg.rgpsz_functions).read()));
        let functions =
            (0..count as usize).filter_map(|j| string(nt_types::wide(names.add(j).read()))).collect::<Vec<_>>();
        let (id, flags) = (field!(f, CryptInterfaceReg.interface).read(), field!(f, CryptInterfaceReg.flags).read());
        interfaces.push(Interface { id, flags, functions });
    }
    Some(Image { image: string(nt_types::wide(field!(p, CryptImageReg.image).read())).unwrap_or_default(), interfaces })
}

/// A `CRYPT_PROVIDER_REG`.
fn registration(p: u64) -> Option<Registration> {
    if p == 0 {
        return None;
    }
    let p = GuestPtr::<CryptProviderReg>::new(p);
    let n = field!(p, CryptProviderReg.c_aliases).read();
    let array = GuestPtr::<Ptr>::new(nt_types::wide(field!(p, CryptProviderReg.rgpsz_aliases).read()));
    let aliases = (0..n as usize).filter_map(|i| string(nt_types::wide(array.add(i).read()))).collect();
    let um = image(nt_types::wide(field!(p, CryptProviderReg.um).read()));
    Some(Registration { aliases, um, km: image(nt_types::wide(field!(p, CryptProviderReg.km).read())) })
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
    } else if ptr::read_ptr(pp) == 0 {
        Buffer::Allocate
    } else {
        Buffer::Caller(ptr::read_u32(pcb))
    };
    let a = answer(&mut NtRegistry);
    let d = deliver(q, &a, buf);
    match (d.action, &a) {
        (Action::Allocate(n), Ok(b)) => {
            let Some(p) = HeapBlock::new_zeroed(u64::from(n)) else { return NO_MEMORY };
            if let Err(e) = ptr::copy_out(p.addr(), b.bytes.len(), |o| b.write(p.addr(), o)) {
                return e;
            }
            // The program's: BCryptFreeBuffer frees it.
            ptr::write_ptr(pp, p.into_raw());
        }
        (Action::Write, Ok(b)) => {
            let dst = ptr::read_ptr(pp);
            ptr::probe_write(dst, b.bytes.len() as u64);
            if let Err(e) = ptr::copy_out(dst, b.bytes.len(), |o| b.write(dst, o)) {
                return e;
            }
        }
        (Action::Prefix(n), Ok(b)) => {
            let dst = ptr::read_ptr(pp);
            ptr::probe_write(dst, n as u64);
            ptr::write_bytes(GuestPtr::new(dst), &b.bytes[..n]);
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
pub extern "system" fn BCryptCreateContext(table: u32, ctx: Ptr, config: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let config = nt_types::wide(config);
    let (name, c) = (string(ctx), cfg(config));
    write(|r| ops::create_context(r, table, name.as_deref(), c))
}

/// `NTSTATUS BCryptDeleteContext(ULONG dwTable, LPCWSTR pszContext)`
/// ([`ops::delete_context`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptDeleteContext(table: u32, ctx: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let name = string(ctx);
    write(|r| ops::delete_context(r, table, name.as_deref()))
}

/// `NTSTATUS BCryptConfigureContext(ULONG dwTable, LPCWSTR pszContext,
/// PCRYPT_CONTEXT_CONFIG pConfig)` ([`ops::configure_context`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptConfigureContext(table: u32, ctx: Ptr, config: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let config = nt_types::wide(config);
    let (name, c) = (string(ctx), cfg(config));
    write(|r| ops::configure_context(r, table, name.as_deref(), c))
}

/// `NTSTATUS BCryptQueryContextConfiguration(ULONG dwTable, LPCWSTR
/// pszContext, ULONG *pcbBuffer, PCRYPT_CONTEXT_CONFIG *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryContextConfiguration(table: u32, ctx: Ptr, pcb: Ptr, pp: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
    let name = string(ctx);
    query(Query::ContextConfig, pcb, pp, |r| ops::context_config(r, table, name.as_deref()))
}

/// `NTSTATUS BCryptEnumContexts(ULONG dwTable, ULONG *pcbBuffer,
/// PCRYPT_CONTEXTS *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContexts(table: u32, pcb: Ptr, pp: Ptr) -> u32 {
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
    query(Query::Contexts, pcb, pp, |r| ops::enum_contexts(r, table))
}

// ------------------------------------------------------------ functions

/// `NTSTATUS BCryptAddContextFunction(ULONG dwTable, LPCWSTR pszContext,
/// ULONG dwInterface, LPCWSTR pszFunction, ULONG dwPosition)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptAddContextFunction(table: u32, ctx: Ptr, iface: u32, func: Ptr, pos: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let (c, f) = (string(ctx), string(func));
    write(|r| ops::add_function(r, table, c.as_deref(), iface, f.as_deref(), pos))
}

/// `NTSTATUS BCryptRemoveContextFunction(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRemoveContextFunction(table: u32, ctx: Ptr, iface: u32, func: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let (c, f) = (string(ctx), string(func));
    write(|r| ops::remove_function(r, table, c.as_deref(), iface, f.as_deref()))
}

/// `NTSTATUS BCryptEnumContextFunctions(ULONG dwTable, LPCWSTR pszContext,
/// ULONG dwInterface, ULONG *pcbBuffer, PCRYPT_CONTEXT_FUNCTIONS
/// *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContextFunctions(table: u32, ctx: Ptr, iface: u32, pcb: Ptr, pp: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
    let c = string(ctx);
    query(Query::Functions, pcb, pp, |r| ops::enum_functions(r, table, c.as_deref(), iface))
}

/// `NTSTATUS BCryptConfigureContextFunction(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction,
/// PCRYPT_CONTEXT_FUNCTION_CONFIG pConfig)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptConfigureContextFunction(table: u32, ctx: Ptr, iface: u32, func: Ptr, config: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let config = nt_types::wide(config);
    let (c, f, k) = (string(ctx), string(func), cfg(config));
    write(|r| ops::configure_function(r, table, c.as_deref(), iface, f.as_deref(), k))
}

/// `NTSTATUS BCryptQueryContextFunctionConfiguration(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, ULONG *pcbBuffer,
/// PCRYPT_CONTEXT_FUNCTION_CONFIG *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryContextFunctionConfiguration(
    table: u32,
    ctx: Ptr,
    iface: u32,
    func: Ptr,
    pcb: Ptr,
    pp: Ptr,
) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
    let (c, f) = (string(ctx), string(func));
    query(Query::FunctionConfig, pcb, pp, |r| ops::function_config(r, table, c.as_deref(), iface, f.as_deref()))
}

/// `NTSTATUS BCryptEnumContextFunctionProviders(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, ULONG *pcbBuffer,
/// PCRYPT_CONTEXT_FUNCTION_PROVIDERS *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptEnumContextFunctionProviders(
    table: u32,
    ctx: Ptr,
    iface: u32,
    func: Ptr,
    pcb: Ptr,
    pp: Ptr,
) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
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
    ctx: Ptr,
    iface: u32,
    func: Ptr,
    prov: Ptr,
    pos: u32,
) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let prov = nt_types::wide(prov);
    let (c, f, p) = (string(ctx), string(func), string(prov));
    write(|r| ops::add_function_provider(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref(), pos))
}

/// `NTSTATUS BCryptRemoveContextFunctionProvider(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR
/// pszProvider)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRemoveContextFunctionProvider(
    table: u32,
    ctx: Ptr,
    iface: u32,
    func: Ptr,
    prov: Ptr,
) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let prov = nt_types::wide(prov);
    let (c, f, p) = (string(ctx), string(func), string(prov));
    write(|r| ops::remove_function_provider(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref()))
}

/// `NTSTATUS BCryptSetContextFunctionProperty(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR pszProperty,
/// ULONG cbValue, PUCHAR pbValue)`: `cbValue` bytes of a non-NULL value.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptSetContextFunctionProperty(
    table: u32,
    ctx: Ptr,
    iface: u32,
    func: Ptr,
    prop: Ptr,
    cb: u32,
    value: Ptr,
) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let prop = nt_types::wide(prop);
    let value = nt_types::wide(value);
    let (c, f, p) = (string(ctx), string(func), string(prop));
    let v = match (value != 0).then(|| ptr::copy_in(value, cb as usize)).transpose() {
        Ok(v) => v,
        Err(e) => return e,
    };
    write(|r| ops::set_property(r, table, c.as_deref(), iface, f.as_deref(), p.as_deref(), v.as_deref()))
}

/// `NTSTATUS BCryptQueryContextFunctionProperty(ULONG dwTable, LPCWSTR
/// pszContext, ULONG dwInterface, LPCWSTR pszFunction, LPCWSTR pszProperty,
/// ULONG *pcbValue, PUCHAR *ppbValue)`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn BCryptQueryContextFunctionProperty(
    table: u32,
    ctx: Ptr,
    iface: u32,
    func: Ptr,
    prop: Ptr,
    pcb: Ptr,
    pp: Ptr,
) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let prop = nt_types::wide(prop);
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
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
    ctx: Ptr,
    iface: u32,
    func: Ptr,
    prov: Ptr,
    mode: u32,
    flags: u32,
    pcb: Ptr,
    pp: Ptr,
) -> u32 {
    let ctx = nt_types::wide(ctx);
    let func = nt_types::wide(func);
    let prov = nt_types::wide(prov);
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
    let (c, f, p) = (string(ctx), string(func), string(prov));
    let q = Query::Resolve { arguments_ok: resolve::mode_and_flags_ok(mode, flags) };
    query(q, pcb, pp, |r| {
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
pub extern "system" fn BCryptEnumRegisteredProviders(pcb: Ptr, pp: Ptr) -> u32 {
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
    query(Query::Registered, pcb, pp, ops::enum_registered)
}

/// `NTSTATUS BCryptQueryProviderRegistration(LPCWSTR pszProvider, ULONG
/// dwMode, ULONG dwInterface, ULONG *pcbBuffer, PCRYPT_PROVIDER_REG
/// *ppBuffer)`.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptQueryProviderRegistration(prov: Ptr, mode: u32, iface: u32, pcb: Ptr, pp: Ptr) -> u32 {
    let prov = nt_types::wide(prov);
    let pcb = nt_types::wide(pcb);
    let pp = nt_types::wide(pp);
    let p = string(prov);
    query(Query::Registration, pcb, pp, |r| ops::query_registration(r, p.as_deref(), mode, iface))
}

/// `NTSTATUS BCryptRegisterProvider(LPCWSTR pszProvider, ULONG dwFlags,
/// PCRYPT_PROVIDER_REG pReg)` ([`ops::register_provider`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptRegisterProvider(prov: Ptr, flags: u32, reg: Ptr) -> u32 {
    let prov = nt_types::wide(prov);
    let reg = nt_types::wide(reg);
    let (p, g) = (string(prov), registration(reg));
    write(|r| ops::register_provider(r, p.as_deref(), flags, g.as_ref()))
}

/// `NTSTATUS BCryptUnregisterProvider(LPCWSTR pszProvider)`
/// ([`ops::unregister_provider`]).
#[unsafe(no_mangle)]
pub extern "system" fn BCryptUnregisterProvider(prov: Ptr) -> u32 {
    let prov = nt_types::wide(prov);
    let p = string(prov);
    write(|r| ops::unregister_provider(r, p.as_deref()))
}

/// `BCryptSetAuditingInterface` (no published prototype): 26100 answers
/// `STATUS_PRIVILEGE_NOT_HELD` to an elevated administrator, for NULL and
/// for a table, and never calls the table (r1 `audit-*`, D635 item 10);
/// minwine's processes are that administrator (D637). A caller holding the
/// privilege is unobserved.
#[unsafe(no_mangle)]
pub extern "system" fn BCryptSetAuditingInterface(_table: Ptr) -> u32 {
    config::set_auditing_interface()
}
