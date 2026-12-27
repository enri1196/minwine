//! Registry helpers (D1277): the `RTL_REGISTRY_*` places and
//! `RtlQueryRegistryValues` over `rtl::regquery`, the current user's key,
//! values with a fallback, and the image file execution options.

use nt_types::abi::{BuffPtr, ObjectAttributes, UnicodeString};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::registry::{access, value_class, value_type};
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};
use rtl::regquery::{self, HANDLE, OPTIONAL, Registry, Target, USER, Which};

use crate::env::RtlExpandEnvironmentStrings_U;
use crate::mem::{Guest, alloc, release};
use crate::path::{Scratch, scratch};
use crate::ptr::{self, GuestPtr, addr_of, call6, write_ptr, write_u32};
use crate::strings::{caller_buffer, counted, set, units};
use crate::{stubs, uilang};

fn raw(r: Result<(), NtStatus>) -> u32 {
    r.err().unwrap_or(NtStatus::SUCCESS).to_raw()
}

fn status(s: u32) -> Result<(), NtStatus> {
    if NtStatus(s).is_error() { Err(NtStatus(s)) } else { Ok(()) }
}

/// A key this module opened, or the caller's, which stays open.
struct Key {
    handle: u64,
    ours: bool,
}

impl Key {
    /// Hand the open key to the caller.
    fn into_raw(mut self) -> u64 {
        self.ours = false;
        self.handle
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        if self.ours {
            stubs::NtClose(narrow(self.handle));
        }
    }
}

/// Open, or with `create` make, the key `name` under `root`.
fn key(root: u64, mut name: UnicodeString, access: u32, create: bool) -> Result<Key, NtStatus> {
    let mut attributes = ObjectAttributes::new(addr_of(&mut name), OBJ_CASE_INSENSITIVE);
    attributes.root_directory = narrow(root);
    let mut handle = 0u64;
    let (out, attributes) = (narrow(addr_of(&mut handle)), narrow(addr_of(&mut attributes)));
    status(if create {
        stubs::NtCreateKey(out, access, attributes, 0, 0, 0, 0)
    } else {
        stubs::NtOpenKey(out, access, attributes)
    })?;
    Ok(Key { handle, ours: true })
}

/// `base`, a `\` when both have text, and the text of `tail`.
fn join(base: impl ExactSizeIterator<Item = u16>, tail: UnicodeString) -> Result<Scratch, NtStatus> {
    let n = usize::from(tail.length) / 2;
    let separator = usize::from(base.len() != 0 && n != 0);
    let mut out = scratch(base.len() + separator + n).ok_or(NtStatus::NO_MEMORY)?;
    let separator = core::iter::repeat_n(b'\\'.into(), separator);
    for (o, u) in out.iter_mut().zip(base.chain(separator).chain(units(tail.buffer.addr(), n))) {
        *o = u;
    }
    Ok(out)
}

fn at_path(path: &[u16], access: u32, create: bool) -> Result<Key, NtStatus> {
    if path.is_empty() {
        return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
    }
    key(0, UnicodeString::counted(BuffPtr::of(path), path.len()), access, create)
}

/// `path` under the current user's key: Learn's `\Registry\User\CurrentUser`.
fn user_path(path: UnicodeString) -> Result<Scratch, NtStatus> {
    let (user, n) = uilang::user_key().ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    join(user[..n].iter().copied(), path)
}

/// The key `path` of the place `relative` stands for.
fn place(relative: u32, path: Ptr, access: u32, create: bool) -> Result<Key, NtStatus> {
    let base = regquery::place(relative)?;
    if relative & HANDLE != 0 {
        return Ok(Key { handle: wide(path), ours: false });
    }
    let path = counted(wide(path));
    let full = match relative & !OPTIONAL {
        USER => user_path(path)?,
        _ => join(base.bytes().map(u16::from), path)?,
    };
    at_path(&full, access, create)
}

impl Registry for Guest {
    fn open(&mut self, parent: u64, path: u64) -> Result<u64, NtStatus> {
        key(parent, counted(path), access::READ, false).map(Key::into_raw)
    }

    fn close(&mut self, key: u64) {
        stubs::NtClose(narrow(key));
    }

    fn query(&mut self, key: u64, which: Which, info: u64, room: u32) -> (NtStatus, u32) {
        let mut need = 0u32;
        let (out, info) = (narrow(addr_of(&mut need)), narrow(info));
        let s = match which {
            Which::Named(name) => {
                let mut name = counted(name);
                let name = narrow(addr_of(&mut name));
                stubs::NtQueryValueKey(narrow(key), name, value_class::FULL, info, room, out)
            }
            Which::At(i) => stubs::NtEnumerateValueKey(narrow(key), i, value_class::FULL, info, room, out),
        };
        (NtStatus(s), need)
    }

    /// The queries open keys to read: the key is opened again to change it.
    fn delete(&mut self, parent: u64, name: u64) -> NtStatus {
        let mut name = counted(name);
        match key(parent, UnicodeString::default(), access::SET_VALUE, false) {
            Ok(key) => NtStatus(stubs::NtDeleteValueKey(narrow(key.handle), narrow(addr_of(&mut name)))),
            Err(s) => s,
        }
    }

    fn expand(&mut self, environment: u64, text: u64, len: u32) -> Result<(u64, u32), NtStatus> {
        let mut n = len as usize / 2;
        while n > 0 && GuestPtr::<u16>::new(text).add(n - 1).read() == 0 {
            n -= 1;
        }
        let mut source = UnicodeString::counted(BuffPtr::new(text), n);
        let mut to = UnicodeString::default();
        let mut need = 0u32;
        // First for the size; the environment may grow before the second.
        loop {
            let (source, out) = (narrow(addr_of(&mut source)), narrow(addr_of(&mut to)));
            let s = RtlExpandEnvironmentStrings_U(narrow(environment), source, out, narrow(addr_of(&mut need)));
            if s == NtStatus::SUCCESS.to_raw() {
                return Ok((to.buffer.addr(), need));
            }
            release(to.buffer.addr());
            let grows = need > to.maximum_length.into() && need <= 0xFFFE;
            if s != NtStatus::BUFFER_TOO_SMALL.to_raw() || !grows {
                return Err(NtStatus(s));
            }
            let block = alloc(need.into());
            if block == 0 {
                return Err(NtStatus::NO_MEMORY);
            }
            to = UnicodeString { length: 0, maximum_length: need as u16, buffer: BuffPtr::new(block) };
        }
    }

    fn call(&mut self, routine: u64, name: u64, kind: u32, data: u64, len: u32, contexts: [u64; 2]) -> NtStatus {
        NtStatus(call6(routine, name, kind.into(), data, len.into(), contexts[0], contexts[1]) as u32)
    }
}

/// `NTSTATUS RtlQueryRegistryValues(ULONG RelativeTo, PCWSTR Path,
/// PRTL_QUERY_REGISTRY_TABLE QueryTable, PVOID Context, PVOID Environment)`: a
/// missing key is an error with `RTL_REGISTRY_OPTIONAL` too (native run
/// 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryRegistryValues(
    relative: u32,
    path: Ptr,
    table: Ptr,
    context: Ptr,
    environment: Ptr,
) -> u32 {
    let key = match place(relative, path, access::READ, false) {
        Ok(k) => k,
        Err(s) => return s.to_raw(),
    };
    raw(regquery::run(&mut Guest, key.handle, wide(table), wide(context), wide(environment)))
}

/// `NTSTATUS RtlQueryRegistryValuesEx(...)`: `RtlQueryRegistryValues` (phnt
/// gives it the same contract).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryRegistryValuesEx(
    relative: u32,
    path: Ptr,
    table: Ptr,
    context: Ptr,
    environment: Ptr,
) -> u32 {
    RtlQueryRegistryValues(relative, path, table, context, environment)
}

/// `NTSTATUS RtlCheckRegistryKey(ULONG RelativeTo, PWSTR Path)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckRegistryKey(relative: u32, path: Ptr) -> u32 {
    raw(place(relative, path, access::READ, false).map(drop))
}

/// `NTSTATUS RtlCreateRegistryKey(ULONG RelativeTo, PWSTR Path)`: the last
/// key of the path only.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateRegistryKey(relative: u32, path: Ptr) -> u32 {
    raw(place(relative, path, access::WRITE, true).map(drop))
}

/// `NTSTATUS RtlWriteRegistryValue(ULONG RelativeTo, PCWSTR Path, PCWSTR
/// ValueName, ULONG ValueType, PVOID ValueData, ULONG ValueLength)`: makes
/// the last key of the path when it is missing (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RtlWriteRegistryValue(
    relative: u32,
    path: Ptr,
    name: Ptr,
    kind: u32,
    data: Ptr,
    len: u32,
) -> u32 {
    let key = match place(relative, path, access::SET_VALUE, true) {
        Ok(k) => k,
        Err(s) => return s.to_raw(),
    };
    let mut name = counted(wide(name));
    stubs::NtSetValueKey(narrow(key.handle), narrow(addr_of(&mut name)), 0, kind, data, len)
}

/// `RTL_REGISTRY_CONTROL`, and its value that marks a portable system (Windows
/// To Go; the place is inferred).
const CONTROL: u32 = 2;
const PORTABLE: &str = "PortableOperatingSystem";

/// `NTSTATUS RtlCheckPortableOperatingSystem(PBOOLEAN IsPortable)`: a DWORD
/// that is not 0. Without the value it is `STATUS_NOT_FOUND`, and `out` is left
/// alone (native run 52106714478, D1416).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckPortableOperatingSystem(out: Ptr) -> u32 {
    let key = match place(CONTROL, 0, access::QUERY_VALUE, false) {
        Ok(k) => k,
        Err(s) => return s.to_raw(),
    };
    let text: [u16; PORTABLE.len()] = core::array::from_fn(|i| PORTABLE.as_bytes()[i].into());
    let mut name = UnicodeString::counted(BuffPtr::of(&text), text.len());
    // `KEY_VALUE_PARTIAL_INFORMATION` with a DWORD: its index, type, length
    // and data.
    let (mut value, mut need) = ([0u32; 4], 0u32);
    let (info, size) = (narrow(addr_of(&mut value)), size_of_val(&value) as u32);
    let name = narrow(addr_of(&mut name));
    let s =
        stubs::NtQueryValueKey(narrow(key.handle), name, value_class::PARTIAL, info, size, narrow(addr_of(&mut need)));
    if s == NtStatus::OBJECT_NAME_NOT_FOUND.to_raw() {
        return NtStatus::NOT_FOUND.to_raw();
    }
    let dword = s == 0 && value[1] == value_type::DWORD && value[2] == 4;
    ptr::write_u8(wide(out), (dword && value[3] != 0).into());
    0
}

/// `NTSTATUS RtlSetPortableOperatingSystem(BOOLEAN IsPortable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetPortableOperatingSystem(portable: u8) -> u32 {
    let text: [u16; PORTABLE.len() + 1] = core::array::from_fn(|i| PORTABLE.as_bytes().get(i).map_or(0, |&b| b.into()));
    let mut value = u32::from(portable != 0);
    let (name, data) = (narrow(BuffPtr::of(&text).addr()), narrow(addr_of(&mut value)));
    RtlWriteRegistryValue(CONTROL, 0, name, value_type::DWORD, data, 4)
}

/// `NTSTATUS RtlDeleteRegistryValue(ULONG RelativeTo, PCWSTR Path, PCWSTR
/// ValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteRegistryValue(relative: u32, path: Ptr, name: Ptr) -> u32 {
    let key = match place(relative, path, access::SET_VALUE, false) {
        Ok(k) => k,
        Err(s) => return s.to_raw(),
    };
    Guest.delete(key.handle, wide(name)).to_raw()
}

/// `NTSTATUS RtlQueryRegistryValueWithFallback(HANDLE PrimaryHandle, HANDLE
/// FallbackHandle, PCUNICODE_STRING ValueName, ULONG ValueLength, PULONG
/// ValueType, PVOID ValueData, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryRegistryValueWithFallback(
    primary: SPtr,
    fallback: SPtr,
    name: Ptr,
    room: u32,
    kind: Ptr,
    data: Ptr,
    returned: Ptr,
) -> u32 {
    let name = GuestPtr::<UnicodeString>::new(wide(name)).read();
    // The query names a value by terminated text.
    let Some(mut text) = scratch(usize::from(name.length) / 2 + 1) else { return NtStatus::NO_MEMORY.to_raw() };
    let units = units(name.buffer.addr(), usize::from(name.length) / 2);
    for (o, u) in text.iter_mut().zip(units) {
        *o = u;
    }
    let to = Target { buffer: wide(data), room, kind: wide(kind), returned: wide(returned) };
    let keys = [wide_s(primary), wide_s(fallback)];
    raw(regquery::with_fallback(&mut Guest, keys, BuffPtr::of(&text).addr(), to))
}

/// `NTSTATUS RtlFormatCurrentUserKeyPath(PUNICODE_STRING
/// CurrentUserKeyPath)`: a new string, for `RtlFreeUnicodeString`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFormatCurrentUserKeyPath(out: Ptr) -> u32 {
    let path = match user_path(UnicodeString::default()) {
        Ok(p) => p,
        Err(s) => return s.to_raw(),
    };
    let Some(buffer) = caller_buffer(2 * path.len() as u64 + 2) else { return NtStatus::NO_MEMORY.to_raw() };
    let to = GuestPtr::<u16>::new(buffer);
    for (i, &u) in path.iter().chain(&[0]).enumerate() {
        to.add(i).write(u);
    }
    set(GuestPtr::new(wide(out)), UnicodeString::terminated(BuffPtr::new(buffer), path.len()));
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlOpenCurrentUser(ACCESS_MASK DesiredAccess, PHANDLE
/// CurrentUserKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlOpenCurrentUser(access: u32, out: Ptr) -> u32 {
    let opened = user_path(UnicodeString::default()).and_then(|p| at_path(&p, access, false));
    raw(opened.map(|key| write_ptr(wide(out), key.into_raw())))
}

// ------------------------------------------------ image file execution options

const IMAGE_OPTIONS: &str =
    r"\Registry\Machine\Software\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";

/// The options key of the image `path` names: its last part's.
fn image_options(path: Ptr) -> Result<Key, NtStatus> {
    let path = GuestPtr::<UnicodeString>::new(wide(path)).read();
    let n = usize::from(path.length) / 2;
    let start = units(path.buffer.addr(), n).enumerate().filter(|&(_, u)| u == u16::from(b'\\')).last();
    let start = start.map_or(0, |(i, _)| i + 1);
    if start == n {
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    }
    let name = UnicodeString::counted(BuffPtr::new(path.buffer.add(start).addr()), n - start);
    at_path(&join(IMAGE_OPTIONS.bytes().map(u16::from), name)?, access::READ, false)
}

/// `NTSTATUS LdrOpenImageFileOptionsKey(PCUNICODE_STRING SubKey, BOOLEAN
/// Wow64, PHANDLE NewKeyHandle)`: the flag is ignored (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn LdrOpenImageFileOptionsKey(image: Ptr, _wow64: u8, out: Ptr) -> u32 {
    raw(image_options(image).map(|key| write_ptr(wide(out), key.into_raw())))
}

/// `NTSTATUS LdrQueryImageFileKeyOption(HANDLE KeyHandle, PCWSTR ValueName,
/// ULONG Type, PVOID Buffer, ULONG BufferSize, PULONG ReturnedLength)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryImageFileKeyOption(
    key: SPtr,
    name: Ptr,
    kind: u32,
    buffer: Ptr,
    size: u32,
    returned: Ptr,
) -> u32 {
    raw(regquery::option(&mut Guest, wide_s(key), wide(name), kind, wide(buffer), size, wide(returned)))
}

/// `NTSTATUS LdrQueryImageFileExecutionOptions(PCUNICODE_STRING SubKey,
/// PCWSTR ValueName, ULONG Type, PVOID Buffer, ULONG BufferSize, PULONG
/// ReturnedLength)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryImageFileExecutionOptions(
    image: Ptr,
    name: Ptr,
    kind: u32,
    buffer: Ptr,
    size: u32,
    returned: Ptr,
) -> u32 {
    match image_options(image) {
        Ok(key) => LdrQueryImageFileKeyOption(narrow(key.handle), name, kind, buffer, size, returned),
        Err(s) => s.to_raw(),
    }
}

/// `NTSTATUS LdrQueryImageFileExecutionOptionsEx(..., BOOLEAN Wow64)`: the
/// flag is ignored (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryImageFileExecutionOptionsEx(
    image: Ptr,
    name: Ptr,
    kind: u32,
    buffer: Ptr,
    size: u32,
    returned: Ptr,
    _wow64: u8,
) -> u32 {
    LdrQueryImageFileExecutionOptions(image, name, kind, buffer, size, returned)
}

/// `NTSTATUS RtlGetPersistedStateLocation(PCWSTR SourceID, PCWSTR
/// CustomValue, PCWSTR DefaultPath, STATE_LOCATION_TYPE StateLocationType,
/// PWCHAR TargetPath, ULONG BufferLengthIn, PULONG BufferLengthOut)`: no
/// location is redirected here, so the default is the answer (Learn);
/// without one, `STATUS_OBJECT_NAME_NOT_FOUND` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetPersistedStateLocation(
    source: Ptr,
    _custom: Ptr,
    default: Ptr,
    kind: u32,
    target: Ptr,
    room: u32,
    returned: Ptr,
) -> u32 {
    /// `LocationTypeMaximum`.
    const KINDS: u32 = 2;
    if source == 0 || kind >= KINDS || (target == 0 && room != 0) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    if default == 0 {
        return NtStatus::OBJECT_NAME_NOT_FOUND.to_raw();
    }
    let need = 2 * (ptr::wcslen(wide(default)) as u32 + 1);
    if returned != 0 {
        write_u32(wide(returned), need);
    }
    if room < need {
        return NtStatus::BUFFER_OVERFLOW.to_raw();
    }
    ptr::copy(wide(target), wide(default), need.into());
    NtStatus::SUCCESS.to_raw()
}
