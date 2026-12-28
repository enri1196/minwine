//! The Win32 registry functions of `api-ms-win-core-registry-l1` (M9 Task
//! 19, D307) over our ntdll's key calls (D305, D306, D308): predefined
//! keys, `HKEY_CLASSES_ROOT`'s two halves, and the W functions. The A
//! functions are in [`crate::registry_a`].
//!
//! The functions return a Win32 error and leave the last error alone, as
//! Windows' do.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use guest_common::ptr::{
    self, GuestPtr, GuestSlice, addr_of, copy, fill, gate_call, read_u16, read_u32, write_ptr, write_u32, write_u64,
};
use nt_types::abi::{
    KeyBasicInformation, KeyFullInformation, KeyNameInformation, KeyNodeInformation, KeyValueBasicInformation,
    KeyValueEntry, KeyValueFullInformation, KeyValuePartialInformation, SecurityAttributes, ValentW,
};
use nt_types::registry::{access as ka, key_class as kc, options as ko, value_class as vc, value_type as ty};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::base::{self, BuffPtr, IoStatusBlock, NtPath, OBJ_CASE_INSENSITIVE, ObjectAttributes, UnicodeString};
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

/// Win32 errors these functions return.
pub mod e {
    pub const SUCCESS: u32 = 0;
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const ACCESS_DENIED: u32 = 5;
    pub const INVALID_HANDLE: u32 = 6;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
    pub const BAD_NETPATH: u32 = 53;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const CALL_NOT_IMPLEMENTED: u32 = 120;
    pub const BAD_PATHNAME: u32 = 161;
    pub const MORE_DATA: u32 = 234;
    pub const NO_MORE_ITEMS: u32 = 259;
    pub const NOACCESS: u32 = 998;
    pub const BADKEY: u32 = 1010;
    pub const UNSUPPORTED_TYPE: u32 = 1630;
    pub const INVALID_TRANSACTION: u32 = 6700;
}

const NOT_FOUND: u32 = NtStatus::OBJECT_NAME_NOT_FOUND.0;
const BUFFER_OVERFLOW: u32 = NtStatus::BUFFER_OVERFLOW.0;
const BUFFER_TOO_SMALL: u32 = NtStatus::BUFFER_TOO_SMALL.0;
const NO_MORE_ENTRIES: u32 = NtStatus::NO_MORE_ENTRIES.0;
const BACKSLASH: u16 = b'\\' as u16;

/// The Win32 error of an NTSTATUS (0 for a success).
pub fn st(s: u32) -> u32 {
    if s == 0 { 0 } else { imports::RtlNtStatusToDosError(s) }
}

// ---------------------------------------------------------------------------
// Growable heap buffers (kernelbase has no allocator crate).

/// Bytes on the process heap, grown as needed, freed on drop.
#[derive(Default)]
pub struct Buf {
    block: Option<HeapBlock>,
    cap: usize,
    pub len: usize,
}

impl Buf {
    pub fn new() -> Buf {
        Buf::default()
    }

    /// The bytes' address (0 before the first `reserve`).
    pub fn p(&self) -> u64 {
        self.block.as_ref().map_or(0, HeapBlock::addr)
    }

    pub fn with(n: usize) -> Option<Buf> {
        let mut b = Buf::new();
        b.reserve(n).then_some(b)
    }

    /// Room for `n` bytes in all.
    pub fn reserve(&mut self, n: usize) -> bool {
        if n <= self.cap {
            return true;
        }
        let cap = n.max(64).max(self.cap * 2);
        let grown = match &mut self.block {
            Some(b) => b.reallocate(0, cap as u64),
            None => {
                self.block = HeapBlock::new(cap as u64);
                self.block.is_some()
            }
        };
        if grown {
            self.cap = cap;
        }
        grown
    }

    pub fn push(&mut self, src: u64, n: usize) -> bool {
        if !self.reserve(self.len + n) {
            return false;
        }
        if n != 0 {
            copy(self.p() + self.len as u64, src, n as u64);
        }
        self.len += n;
        true
    }

    pub fn push_u16(&mut self, v: u16) -> bool {
        let mut v = v;
        self.push(addr_of(&mut v), 2)
    }

    pub fn push_u32(&mut self, v: u32) -> bool {
        let mut v = v;
        self.push(addr_of(&mut v), 4)
    }

    pub fn units(&self) -> usize {
        self.len / 2
    }

    pub fn us(&self) -> UnicodeString {
        UnicodeString::counted(BuffPtr::new(self.p()), self.units())
    }
}

/// A UTF-16 path: `parts` joined with `\`.
fn join(parts: &[(u64, usize)]) -> Option<Buf> {
    let mut b = Buf::new();
    for &(p, n) in parts {
        if n == 0 {
            continue;
        }
        if b.len != 0 && !b.push_u16(BACKSLASH) {
            return None;
        }
        if !b.push(p, 2 * n) {
            return None;
        }
    }
    b.reserve(b.len + 2).then_some(b)
}

/// The units of the NUL-terminated string at `s` (0 for NULL).
fn wlen(s: u64) -> usize {
    if s == 0 { 0 } else { ptr::wcslen(s) }
}

fn ascii(s: &str) -> Buf {
    let mut b = Buf::new();
    for c in s.bytes() {
        b.push_u16(c as u16);
    }
    b
}

// ---------------------------------------------------------------------------
// NT calls.

/// `NtOpenKeyEx(root\name)`.
pub fn nt_open(root: u64, name: (u64, usize), access: u32, options: u32) -> Result<u64, u32> {
    let mut us = UnicodeString::counted(BuffPtr::new(name.0), name.1);
    let mut oa = ObjectAttributes::new(addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    oa.root_directory = nt_types::narrow(root);
    let mut h = 0u64;
    let s = imports::NtOpenKeyEx(addr_of(&mut h), access, addr_of(&mut oa), options);
    if s == 0 { Ok(h) } else { Err(s) }
}

/// `NtCreateKey(root\name)`, with its disposition.
fn nt_create(root: u64, name: (u64, usize), access: u32, options: u32, class: u64, sa: u64) -> Result<(u64, u32), u32> {
    let mut us = UnicodeString::counted(BuffPtr::new(name.0), name.1);
    let sa = GuestPtr::<SecurityAttributes>::new(sa);
    let sd = if sa.is_null() { 0 } else { field!(sa, SecurityAttributes.security_descriptor).read() };
    let mut oa = ObjectAttributes::new(addr_of(&mut us), OBJ_CASE_INSENSITIVE | base::inherit(sa.addr()));
    oa.root_directory = nt_types::narrow(root);
    oa.security_descriptor = sd;
    let mut cls = base::unicode_string(class);
    let class = if class == 0 { 0 } else { addr_of(&mut cls) };
    let (mut h, mut disp) = (0u64, 0u32);
    let s = imports::NtCreateKey(addr_of(&mut h), access, addr_of(&mut oa), 0, class, options, addr_of(&mut disp));
    if s == 0 { Ok((h, disp)) } else { Err(s) }
}

/// A key information or value information class, read whole: `(buffer,
/// length)`. `index` is `None` for the query forms.
fn info(h: u64, index: Option<u32>, class: u32, value: Option<&mut UnicodeString>, of_value: bool) -> Result<Buf, u32> {
    let mut b = Buf::with(512).ok_or(NtStatus::NO_MEMORY.0)?;
    let name = match value {
        Some(v) => addr_of(v),
        None => 0,
    };
    loop {
        let mut rl = 0u32;
        let s = match (of_value, index) {
            (false, None) => imports::NtQueryKey(h, class, b.p(), b.cap as u32, addr_of(&mut rl)),
            (false, Some(i)) => imports::NtEnumerateKey(h, i, class, b.p(), b.cap as u32, addr_of(&mut rl)),
            (true, None) => imports::NtQueryValueKey(h, name, class, b.p(), b.cap as u32, addr_of(&mut rl)),
            (true, Some(i)) => imports::NtEnumerateValueKey(h, i, class, b.p(), b.cap as u32, addr_of(&mut rl)),
        };
        if s == BUFFER_OVERFLOW || s == BUFFER_TOO_SMALL {
            if !b.reserve(rl as usize + 8) {
                return Err(NtStatus::NO_MEMORY.0);
            }
            continue;
        }
        if s != 0 {
            return Err(s);
        }
        b.len = rl as usize;
        return Ok(b);
    }
}

/// A value's type and data: `(type, buffer, data offset, data length)`.
fn value(h: u64, name: u64) -> Result<(u32, Buf, usize, usize), u32> {
    let mut us = base::unicode_string(name);
    let b = info(h, None, vc::PARTIAL, Some(&mut us), true)?;
    let v = GuestPtr::<KeyValuePartialInformation>::new(b.p()).read();
    Ok((v.type_, b, size_of::<KeyValuePartialInformation>(), v.data_length as usize))
}

/// The UTF-16 name or class `bytes` long that follows the fixed part at
/// `p` (a class's `Name` tail): its address and units.
fn tail<T>(p: GuestPtr<T>, bytes: u32) -> (u64, usize) {
    (p.add(1).addr(), bytes as usize / 2)
}

/// A key's full name (`KeyNameInformation`).
fn name_of(h: u64) -> Result<Buf, u32> {
    let b = info(h, None, kc::NAME, None, false)?;
    let k = GuestPtr::<KeyNameInformation>::new(b.p());
    let n = field!(k, KeyNameInformation.name_length).read() as usize;
    let mut out = Buf::with(n + 2).ok_or(NtStatus::NO_MEMORY.0)?;
    out.push(k.add(1).addr(), n);
    Ok(out)
}

fn tag_of(h: u64) -> u32 {
    let (mut t, mut rl) = (0u32, 0u32);
    if imports::NtQueryKey(h, kc::HANDLE_TAGS, addr_of(&mut t), 4, addr_of(&mut rl)) == 0 { t } else { 0 }
}

fn set_tag(h: u64, tag: u32) {
    let mut t = tag;
    imports::NtSetInformationKey(h, nt_types::registry::set_class::SET_HANDLE_TAGS, addr_of(&mut t), 4);
}

// ---------------------------------------------------------------------------
// Predefined keys (D307).

pub const HKCR: u64 = 0xFFFF_FFFF_8000_0000;
pub const HKCU: u64 = HKCR + 1;
pub const HKLM: u64 = HKCR + 2;
pub const HKU: u64 = HKCR + 3;
pub const HKPD: u64 = HKCR + 4;
pub const HKCC: u64 = HKCR + 5;

/// The predefined key a handle value names: 0 to 6, or 0x50 and 0x60.
pub fn predefined(h: u64) -> Option<u32> {
    let (hi, lo) = ((h >> 32) as u32, h as u32);
    if (hi == 0 || hi == u32::MAX) && lo & 0xFFFF_FF00 == 0x8000_0000 { Some(lo & 0xFF) } else { None }
}

/// The cached handles of HKCR to HKCC (0 when not opened yet) and their
/// overrides (`RegOverridePredefKey`).
static CACHE: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static OVERRIDE: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
/// The machine half of HKCR, `\REGISTRY\MACHINE\SOFTWARE\Classes`.
static MACHINE_CLASSES: AtomicU64 = AtomicU64::new(0);

/// The user's SID string, once found: units in `SID`, count in `SID_LEN`.
static SID: [AtomicU32; 96] = [const { AtomicU32::new(0) }; 96];
static SID_LEN: AtomicU32 = AtomicU32::new(0);

/// The user's SID: the key of `\REGISTRY\USER` that is a user's
/// (`S-1-5-21-…`), not its `_Classes` hive.
fn sid() -> Option<Buf> {
    let n = SID_LEN.load(Ordering::Acquire) as usize;
    let mut out = Buf::new();
    if n != 0 {
        for c in SID.iter().take(n) {
            out.push_u16(c.load(Ordering::Relaxed) as u16);
        }
        return Some(out);
    }
    let users = ascii(r"\REGISTRY\USER");
    let h = nt_open(0, (users.p(), users.units()), ka::ENUMERATE_SUB_KEYS, 0).ok()?;
    let mut found = None;
    for i in 0.. {
        let Ok(b) = info(h, Some(i), kc::BASIC, None, false) else { break };
        let k = GuestPtr::<KeyBasicInformation>::new(b.p());
        let (at, n) = tail(k, field!(k, KeyBasicInformation.name_length).read());
        let units = GuestSlice::new(GuestPtr::<u16>::new(at), n);
        let name = |j: usize| units.get(j);
        let prefix = "S-1-5-21-".encode_utf16().enumerate().all(|(j, c)| j < n && name(j) == c);
        let classes = n > 8 && (0..8).all(|j| name(n - 8 + j) == "_Classes".as_bytes()[j] as u16);
        if prefix && !classes && n <= SID.len() {
            for (j, slot) in SID.iter().enumerate().take(n) {
                slot.store(name(j) as u32, Ordering::Relaxed);
                out.push_u16(name(j));
            }
            SID_LEN.store(n as u32, Ordering::Release);
            found = Some(());
            break;
        }
    }
    base::close(h);
    found.map(|()| out)
}

/// `\REGISTRY\USER\<SID>` (classes: `…_Classes`).
fn user_path(classes: bool) -> Option<Buf> {
    let mut p = ascii(r"\REGISTRY\USER\");
    let s = sid()?;
    p.push(s.p(), s.len);
    if classes {
        let c = ascii("_Classes");
        p.push(c.p(), c.len);
    }
    Some(p)
}

/// Open an absolute NT path.
fn open_abs(path: &Buf, access: u32) -> Result<u64, u32> {
    nt_open(0, (path.p(), path.units()), access, 0)
}

/// The handle behind predefined key `i`: opened once and cached (D307).
fn predef_handle(i: u32) -> Result<u64, u32> {
    match i {
        0..=3 | 5 => {}
        4 | 0x50 | 0x60 => return Err(e::INVALID_HANDLE),
        6 => return Err(e::CALL_NOT_IMPLEMENTED),
        _ => return Err(e::INVALID_HANDLE),
    }
    let i = i as usize;
    let o = OVERRIDE[i].load(Ordering::Acquire);
    if o != 0 {
        return Ok(o);
    }
    let c = CACHE[i].load(Ordering::Acquire);
    if c != 0 {
        return Ok(c);
    }
    let path = match i {
        0 => user_path(true),
        1 => user_path(false),
        2 => Some(ascii(r"\REGISTRY\MACHINE")),
        3 => Some(ascii(r"\REGISTRY\USER")),
        _ => Some(ascii(r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\Hardware Profiles\Current")),
    }
    .ok_or(e::FILE_NOT_FOUND)?;
    let h = open_abs(&path, ka::ALL).map_err(st)?;
    if i == 0 {
        set_tag(h, 1);
    }
    match CACHE[i].compare_exchange(0, h, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Ok(h),
        Err(other) => {
            base::close(h);
            Ok(other)
        }
    }
}

/// The machine half's root.
fn machine_classes() -> Result<u64, u32> {
    let c = MACHINE_CLASSES.load(Ordering::Acquire);
    if c != 0 {
        return Ok(c);
    }
    let h = open_abs(&ascii(r"\REGISTRY\MACHINE\SOFTWARE\Classes"), ka::ALL).map_err(st)?;
    set_tag(h, 2);
    match MACHINE_CLASSES.compare_exchange(0, h, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Ok(h),
        Err(other) => {
            base::close(h);
            Ok(other)
        }
    }
}

/// A key a function was given: the handle the NT calls take, and its HKCR
/// half (0: not an HKCR key; 1: the user half; 2: the machine half).
#[derive(Clone, Copy)]
pub struct Key {
    pub h: u64,
    pub half: u32,
}

/// Resolve a handle value to the handle the NT calls take, without its HKCR
/// half: for the functions that act on the handle's own key whatever its
/// half (a value set, a flush), which then make one NT call, not two.
pub fn handle(h: u64) -> Result<u64, u32> {
    if h == 0 {
        return Err(e::INVALID_HANDLE);
    }
    match predefined(h) {
        Some(i) => predef_handle(i),
        None => Ok(h),
    }
}

/// Resolve a handle value: a predefined key's cached handle, or the handle.
pub fn key(h: u64) -> Result<Key, u32> {
    if h == 0 {
        return Err(e::INVALID_HANDLE);
    }
    match predefined(h) {
        Some(i) => {
            let real = predef_handle(i)?;
            let half = if i == 0 && OVERRIDE[0].load(Ordering::Relaxed) == 0 { 1 } else { 0 };
            Ok(Key { h: real, half })
        }
        None => Ok(Key { h, half: tag_of(h) & 3 }),
    }
}

/// An HKCR key's path below its half's root (no leading `\`).
fn classes_rel(k: Key) -> Result<Buf, u32> {
    let full = name_of(k.h)?;
    let root =
        if k.half == 1 { user_path(true).ok_or(NOT_FOUND)? } else { ascii(r"\REGISTRY\MACHINE\SOFTWARE\Classes") };
    let skip = (root.units() + 1).min(full.units());
    let mut out = Buf::new();
    out.push(full.p() + 2 * skip as u64, 2 * (full.units() - skip));
    Ok(out)
}

/// Open `rel` below HKCR: the user half's key if it exists, else the
/// machine half's (D307). The handle is tagged with its half.
fn hkcr_open(rel: &Buf, access: u32, options: u32) -> Result<(u64, u32), u32> {
    let user = predef_handle(0).map_err(|_| NOT_FOUND)?;
    match nt_open(user, (rel.p(), rel.units()), access, options) {
        Ok(h) => {
            set_tag(h, 1);
            return Ok((h, 1));
        }
        Err(s) if s != NOT_FOUND => return Err(s),
        Err(_) => {}
    }
    let m = machine_classes().map_err(|_| NOT_FOUND)?;
    let h = nt_open(m, (rel.p(), rel.units()), access, options)?;
    set_tag(h, 2);
    Ok((h, 2))
}

/// The other half's key of an HKCR user-half key: the machine key of the
/// same path, if there is one.
fn counterpart(k: Key, access: u32) -> Option<u64> {
    if k.half != 1 {
        return None;
    }
    let rel = classes_rel(k).ok()?;
    let m = machine_classes().ok()?;
    nt_open(m, (rel.p(), rel.units()), access, 0).ok()
}

/// Open `sub` below `k` (`(0, 0)`: the key itself, as a new handle).
pub fn open_sub(k: Key, sub: (u64, usize), access: u32, options: u32) -> Result<u64, u32> {
    if k.half != 0 {
        let rel = classes_rel(k)?;
        let path = join(&[(rel.p(), rel.units()), sub]).ok_or(NtStatus::NO_MEMORY.0)?;
        return hkcr_open(&path, access, options).map(|(h, _)| h);
    }
    nt_open(k.h, sub, access, options)
}

/// A key the caller closes when done: either a new handle or the caller's.
pub struct Opened {
    pub k: Key,
    owned: bool,
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.owned {
            base::close(self.k.h);
        }
    }
}

/// `hkey\sub` for a function that takes an optional subkey: the key itself
/// when `sub` is NULL or empty.
pub fn open_opt(hkey: u64, sub: u64, access: u32) -> Result<Opened, u32> {
    let k = key(hkey)?;
    let n = wlen(sub);
    if n == 0 {
        return Ok(Opened { k, owned: false });
    }
    let h = open_sub(k, (sub, n), access, 0).map_err(st)?;
    Ok(Opened { k: Key { h, half: tag_of(h) & 3 }, owned: true })
}

// ---------------------------------------------------------------------------
// Opening, creating, closing.

/// `LSTATUS RegOpenKeyExW(HKEY hKey, LPCWSTR lpSubKey, DWORD ulOptions,
/// REGSAM samDesired, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenKeyExW(hkey: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let out = nt_types::wide(out);
    if out == 0 {
        return e::INVALID_PARAMETER;
    }
    let n = wlen(sub);
    if n == 0 && predefined(hkey).is_some() {
        // The predefined value itself (r3 `same=1`), once it can be opened.
        return match key(hkey) {
            Ok(_) => {
                write_ptr(out, hkey);
                e::SUCCESS
            }
            Err(x) => x,
        };
    }
    if n != 0 && read_u16(sub) == BACKSLASH {
        return e::BAD_PATHNAME;
    }
    let r = key(hkey).and_then(|k| open_sub(k, (sub, n), sam, options & ko::OPEN_VALID).map_err(st));
    match r {
        Ok(h) => {
            write_ptr(out, h);
            e::SUCCESS
        }
        Err(x) => {
            write_ptr(out, 0);
            x
        }
    }
}

/// Create `path` below `root` one component at a time, the last with
/// `access`, `class` and `sa`.
fn create_path(
    root: u64,
    path: (u64, usize),
    access: u32,
    options: u32,
    class: u64,
    sa: u64,
) -> Result<(u64, u32), u32> {
    // The whole path first: the common case, and links and views stay the
    // NT layer's.
    match nt_create(root, path, access, options, class, sa) {
        Err(s) if s == NOT_FOUND || s == NtStatus::OBJECT_PATH_NOT_FOUND.0 => {}
        r => return r,
    }
    let mut cur = root;
    let mut owned = false;
    let mut at = 0;
    // The program's string, read a unit at a time: `nt_create` reads the
    // same memory, and no Rust reference may cover it meanwhile.
    let units = GuestSlice::new(GuestPtr::<u16>::new(path.0), path.1);
    let unit = |i: usize| units.get(i);
    let mut result = Err(NOT_FOUND);
    while at < path.1 {
        let mut end = at;
        while end < path.1 && unit(end) != BACKSLASH {
            end += 1;
        }
        let last = (end..path.1).all(|i| unit(i) == BACKSLASH);
        if end > at {
            let comp = (units.ptr().add(at).addr(), end - at);
            let r = if last {
                nt_create(cur, comp, access, options, class, sa)
            } else {
                nt_create(cur, comp, ka::CREATE_SUB_KEY | (access & ka::WOW64_RES), options, 0, 0)
            };
            if owned {
                base::close(cur);
            }
            match r {
                Ok((h, d)) if last => {
                    result = Ok((h, d));
                    owned = false;
                    break;
                }
                Ok((h, _)) => {
                    cur = h;
                    owned = true;
                }
                Err(s) => {
                    result = Err(s);
                    owned = false;
                    break;
                }
            }
        }
        at = end + 1;
    }
    if owned {
        base::close(cur);
    }
    result
}

/// `RegCreateKeyExW` for a resolved key.
pub fn create(k: Key, sub: (u64, usize), class: u64, options: u32, sam: u32, sa: u64) -> Result<(u64, u32), u32> {
    if k.half == 0 {
        return create_path(k.h, sub, sam, options, class, sa).map_err(st);
    }
    // HKCR: an existing key as an open finds it; a new one goes to the
    // machine half (r4).
    let rel = classes_rel(k).map_err(st)?;
    let path = join(&[(rel.p(), rel.units()), sub]).ok_or(e::NOT_ENOUGH_MEMORY)?;
    match hkcr_open(&path, sam, 0) {
        Ok((h, _)) => return Ok((h, nt_types::registry::disposition::OPENED_EXISTING_KEY)),
        Err(s) if s != NOT_FOUND => return Err(st(s)),
        Err(_) => {}
    }
    let m = machine_classes()?;
    let (h, d) = create_path(m, (path.p(), path.units()), sam, options, class, sa).map_err(st)?;
    set_tag(h, 2);
    Ok((h, d))
}

/// `LSTATUS RegCreateKeyExW(HKEY hKey, LPCWSTR lpSubKey, DWORD Reserved, LPWSTR lpClass,
/// DWORD dwOptions, REGSAM samDesired, const LPSECURITY_ATTRIBUTES lpSecurityAttributes,
/// PHKEY phkResult, LPDWORD lpdwDisposition)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegCreateKeyExW(
    hkey: SPtr,
    sub: Ptr,
    reserved: u32,
    class: Ptr,
    options: u32,
    sam: u32,
    sa: Ptr,
    out: Ptr,
    disposition: Ptr,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let class = nt_types::wide(class);
    let sa = nt_types::wide(sa);
    let out = nt_types::wide(out);
    let disposition = nt_types::wide(disposition);
    if out == 0 || sub == 0 {
        return e::BADKEY;
    }
    if reserved != 0 {
        return e::INVALID_PARAMETER;
    }
    let n = wlen(sub);
    if n != 0 && read_u16(sub) == BACKSLASH {
        return e::BAD_PATHNAME;
    }
    let r = key(hkey).and_then(|k| create(k, (sub, n), class, options, sam, sa));
    match r {
        Ok((h, d)) => {
            write_ptr(out, h);
            if disposition != 0 {
                write_u32(disposition, d);
            }
            e::SUCCESS
        }
        Err(x) => x,
    }
}

/// `LSTATUS RegCloseKey(HKEY hKey)`: a predefined key stays open (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegCloseKey(hkey: SPtr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    if predefined(hkey).is_some() {
        return e::SUCCESS;
    }
    if hkey == 0 {
        return e::INVALID_HANDLE;
    }
    st(imports::NtClose(hkey))
}

/// `LSTATUS RegOverridePredefKey(HKEY hKey, HKEY hNewHKey)`: maps a
/// predefined key for this process; NULL restores it (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegOverridePredefKey(hkey: SPtr, new: SPtr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let new = nt_types::wide_s(new);
    let Some(i) = predefined(hkey).filter(|&i| i <= 5 && i != 4) else { return e::INVALID_HANDLE };
    let mut dup = 0u64;
    if new != 0 {
        let real = match key(new) {
            Ok(k) => k.h,
            Err(x) => return x,
        };
        let s =
            imports::NtDuplicateObject(base::CURRENT_PROCESS, real, base::CURRENT_PROCESS, addr_of(&mut dup), 0, 0, 2);
        if s != 0 {
            return st(s);
        }
    }
    let old = OVERRIDE[i as usize].swap(dup, Ordering::AcqRel);
    if old != 0 {
        base::close(old);
    }
    e::SUCCESS
}

/// `LSTATUS RegDisablePredefinedCacheEx(void)`: succeeds (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegDisablePredefinedCacheEx() -> u32 {
    e::SUCCESS
}

/// `LSTATUS RegOpenCurrentUser(REGSAM samDesired, PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenCurrentUser(sam: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    open_user(false, sam, out)
}

/// `LSTATUS RegOpenUserClassesRoot(HANDLE hToken, DWORD dwOptions, REGSAM samDesired,
/// PHKEY phkResult)`
#[unsafe(no_mangle)]
pub extern "system" fn RegOpenUserClassesRoot(_token: SPtr, options: u32, sam: u32, out: Ptr) -> u32 {
    let _token = nt_types::wide_s(_token);
    let out = nt_types::wide(out);
    if options != 0 {
        return e::INVALID_PARAMETER;
    }
    open_user(true, sam, out)
}

// A user's own values, for the locale (D1279): each call opens the key by its
// absolute path, so that it needs no predefined key.

/// `path` below the user's key.
fn below_user(path: &str) -> Option<Buf> {
    let (mut p, below) = (user_path(false)?, ascii(path));
    (p.push_u16(BACKSLASH) && p.push(below.p(), below.len)).then_some(p)
}

/// The user's key `path`, to read values.
pub(crate) fn open_user_key(path: &str) -> Option<u64> {
    open_abs(&below_user(path)?, ka::QUERY_VALUE).ok()
}

/// The string `name` of the key `h`: its units in `out`, without the
/// terminator. Another type or a longer string is `None`.
pub(crate) fn user_text(h: u64, name: &str, out: &mut [u16]) -> Option<usize> {
    let mut name = ascii(name);
    if !name.push_u16(0) {
        return None;
    }
    let (kind, data, at, len) = value(h, name.p()).ok()?;
    let units = GuestSlice::new(GuestPtr::<u16>::new(data.p() + at as u64), len / 2);
    let n = (0..len / 2).find(|&i| units.get(i) == 0).unwrap_or(len / 2);
    if kind != ty::SZ || n > out.len() {
        return None;
    }
    for (i, to) in out.iter_mut().enumerate().take(n) {
        *to = units.get(i);
    }
    Some(n)
}

/// Set the string `name` of the user's key `path`, creating the key: the
/// Win32 error.
pub(crate) fn set_user_text(path: &str, name: &str, text: &[u16]) -> u32 {
    let Some(user) = user_path(false) else { return e::FILE_NOT_FOUND };
    let (path, mut name, mut data) = (ascii(path), ascii(name), Buf::new());
    if !name.push_u16(0) || !text.iter().chain(&[0]).all(|&c| data.push_u16(c)) {
        return e::NOT_ENOUGH_MEMORY;
    }
    let user = match open_abs(&user, ka::CREATE_SUB_KEY) {
        Ok(h) => h,
        Err(s) => return st(s),
    };
    let made = create_path(user, (path.p(), path.units()), ka::SET_VALUE, 0, 0, 0);
    base::close(user);
    let h = match made {
        Ok((h, _)) => h,
        Err(s) => return st(s),
    };
    let r = set_value(h, name.p(), ty::SZ, data.p(), data.len as u32);
    base::close(h);
    r
}

/// The machine's `CurrentControlSet`.
const CONTROL_SET: &str = r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet";

/// The string `name` of the key `path` below [`CONTROL_SET`], as
/// [`user_text`] (D1305).
pub(crate) fn system_text(path: &str, name: &str, out: &mut [u16]) -> Option<usize> {
    let mut whole = ascii(CONTROL_SET);
    let rest = ascii(path);
    if !whole.push_u16(BACKSLASH) || !whole.push(rest.p(), rest.len) {
        return None;
    }
    let h = open_abs(&whole, ka::QUERY_VALUE).ok()?;
    let n = user_text(h, name, out);
    base::close(h);
    n
}

/// Set strings of the key `path` below [`CONTROL_SET`], creating the key with
/// `options`: its disposition, or the Win32 error (D1305).
pub(crate) fn set_system_text(path: &str, options: u32, values: &[(&str, &[u16])]) -> Result<u32, u32> {
    let root = open_abs(&ascii(CONTROL_SET), ka::CREATE_SUB_KEY).map_err(st)?;
    // The keys above it are kept whatever `options` say.
    let made = match path.rsplit_once('\\') {
        Some((above, last)) => {
            let (above, last) = (ascii(above), ascii(last));
            create_path(root, (above.p(), above.units()), ka::CREATE_SUB_KEY, 0, 0, 0).and_then(|(h, _)| {
                let made = nt_create(h, (last.p(), last.units()), ka::SET_VALUE, options, 0, 0);
                base::close(h);
                made
            })
        }
        None => {
            let path = ascii(path);
            nt_create(root, (path.p(), path.units()), ka::SET_VALUE, options, 0, 0)
        }
    };
    base::close(root);
    let (h, disposition) = made.map_err(st)?;
    let r = values.iter().try_for_each(|(name, text)| {
        let (mut name, mut data) = (ascii(name), Buf::new());
        if !name.push_u16(0) || !text.iter().chain(&[0]).all(|&c| data.push_u16(c)) {
            return Err(e::NOT_ENOUGH_MEMORY);
        }
        match set_value(h, name.p(), ty::SZ, data.p(), data.len as u32) {
            0 => Ok(()),
            e => Err(e),
        }
    });
    base::close(h);
    r.map(|()| disposition)
}

fn open_user(classes: bool, sam: u32, out: u64) -> u32 {
    if out == 0 {
        return e::INVALID_PARAMETER;
    }
    let Some(p) = user_path(classes) else { return e::FILE_NOT_FOUND };
    match open_abs(&p, sam) {
        Ok(h) => {
            write_ptr(out, h);
            e::SUCCESS
        }
        Err(s) => st(s),
    }
}

// ---------------------------------------------------------------------------
// Deleting.

/// `LSTATUS RegDeleteKeyExW(HKEY hKey, LPCWSTR lpSubKey, REGSAM samDesired, DWORD Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyExW(hkey: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    if sub == 0 || reserved != 0 {
        return e::INVALID_PARAMETER;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    match open_sub(k, (sub, wlen(sub)), ka::DELETE | (sam & ka::WOW64_RES), 0) {
        Ok(h) => {
            let s = imports::NtDeleteKey(h);
            base::close(h);
            st(s)
        }
        Err(s) => st(s),
    }
}

/// Delete value `name` of `k`; an HKCR user key's falls back to the
/// machine half's (D307).
fn delete_value(k: Key, name: u64) -> u32 {
    let mut us = base::unicode_string(name);
    let s = imports::NtDeleteValueKey(k.h, addr_of(&mut us));
    if s == NOT_FOUND
        && let Some(m) = counterpart(k, ka::SET_VALUE)
    {
        let s = imports::NtDeleteValueKey(m, addr_of(&mut us));
        base::close(m);
        return st(s);
    }
    st(s)
}

/// `LSTATUS RegDeleteValueW(HKEY hKey, LPCWSTR lpValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteValueW(hkey: SPtr, name: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    match key(hkey) {
        Ok(k) => delete_value(k, name),
        Err(x) => x,
    }
}

/// `LSTATUS RegDeleteKeyValueW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteKeyValueW(hkey: SPtr, sub: Ptr, name: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let name = nt_types::wide(name);
    match open_opt(hkey, sub, ka::SET_VALUE) {
        Ok(o) => delete_value(o.k, name),
        Err(x) => x,
    }
}

/// Delete every subkey and value of `h`, depth first.
fn clear(h: u64) -> u32 {
    loop {
        let b = match info(h, Some(0), kc::BASIC, None, false) {
            Ok(b) => b,
            Err(NO_MORE_ENTRIES) => break,
            Err(s) => return st(s),
        };
        let k = GuestPtr::<KeyBasicInformation>::new(b.p());
        let c = match nt_open(h, tail(k, field!(k, KeyBasicInformation.name_length).read()), ka::ALL, ko::OPEN_LINK) {
            Ok(c) => c,
            Err(s) => return st(s),
        };
        let r = clear(c);
        let s = imports::NtDeleteKey(c);
        base::close(c);
        if r != 0 {
            return r;
        }
        if s != 0 {
            return st(s);
        }
    }
    loop {
        let b = match info(h, Some(0), vc::BASIC, None, true) {
            Ok(b) => b,
            Err(NO_MORE_ENTRIES) => return e::SUCCESS,
            Err(s) => return st(s),
        };
        let v = GuestPtr::<KeyValueBasicInformation>::new(b.p());
        let (at, n) = tail(v, field!(v, KeyValueBasicInformation.name_length).read());
        let mut us = UnicodeString::counted(BuffPtr::new(at), n);
        let s = imports::NtDeleteValueKey(h, addr_of(&mut us));
        if s != 0 {
            return st(s);
        }
    }
}

/// `LSTATUS RegDeleteTreeW(HKEY hKey, LPCWSTR lpSubKey)`: the subkey and
/// everything below it; with no subkey, the key's subkeys and values.
#[unsafe(no_mangle)]
pub extern "system" fn RegDeleteTreeW(hkey: SPtr, sub: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let n = wlen(sub);
    let o = match open_opt(hkey, sub, ka::ALL) {
        Ok(o) => o,
        Err(x) => return x,
    };
    let r = clear(o.k.h);
    if r != 0 || n == 0 {
        return r;
    }
    st(imports::NtDeleteKey(o.k.h))
}

// ---------------------------------------------------------------------------
// Values.

/// `LSTATUS RegSetValueExW(HKEY hKey, LPCWSTR lpValueName, DWORD Reserved, DWORD dwType,
/// const BYTE *lpData, DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetValueExW(hkey: SPtr, name: Ptr, reserved: u32, t: u32, data: Ptr, size: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    if reserved != 0 {
        return e::INVALID_PARAMETER;
    }
    if data == 0 && size != 0 {
        return e::NOACCESS;
    }
    match handle(hkey) {
        Ok(h) => set_value(h, name, t, data, size),
        Err(x) => x,
    }
}

pub fn set_value(h: u64, name: u64, t: u32, data: u64, size: u32) -> u32 {
    let mut us = base::unicode_string(name);
    st(imports::NtSetValueKey(h, addr_of(&mut us), 0, t, data, size))
}

/// `LSTATUS RegSetKeyValueW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpValueName, DWORD dwType,
/// LPCVOID lpData, DWORD cbData)`
#[unsafe(no_mangle)]
pub extern "system" fn RegSetKeyValueW(hkey: SPtr, sub: Ptr, name: Ptr, t: u32, data: Ptr, size: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    if data == 0 && size != 0 {
        return e::NOACCESS;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    let n = wlen(sub);
    if n == 0 {
        return set_value(k.h, name, t, data, size);
    }
    match create(k, (sub, n), 0, 0, ka::SET_VALUE, 0) {
        Ok((h, _)) => {
            let r = set_value(h, name, t, data, size);
            base::close(h);
            r
        }
        Err(x) => x,
    }
}

/// A value of `k`, an HKCR user key's falling back to the machine half's.
pub fn read_value(k: Key, name: u64) -> Result<(u32, Buf, usize, usize), u32> {
    match value(k.h, name) {
        Err(NOT_FOUND) => {
            let m = counterpart(k, ka::QUERY_VALUE).ok_or(NOT_FOUND)?;
            let r = value(m, name);
            base::close(m);
            r
        }
        r => r,
    }
}

/// `LSTATUS RegQueryValueExW(HKEY hKey, LPCWSTR lpValueName, LPDWORD lpReserved,
/// LPDWORD lpType, LPBYTE lpData, LPDWORD lpcbData)`: `ERROR_MORE_DATA` copies
/// nothing and stores the size needed (r3).
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryValueExW(hkey: SPtr, name: Ptr, reserved: Ptr, t: Ptr, data: Ptr, size: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let reserved = nt_types::wide(reserved);
    let t = nt_types::wide(t);
    let data = nt_types::wide(data);
    let size = nt_types::wide(size);
    if reserved != 0 || (data != 0 && size == 0) {
        return e::INVALID_PARAMETER;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    let (vt, b, off, n) = match read_value(k, name) {
        Ok(v) => v,
        Err(s) => return st(s),
    };
    if t != 0 {
        write_u32(t, vt);
    }
    let mut r = e::SUCCESS;
    if data != 0 {
        if n > read_u32(size) as usize {
            r = e::MORE_DATA;
        } else {
            copy(data, b.p() + off as u64, n as u64);
        }
    }
    if size != 0 {
        write_u32(size, n as u32);
    }
    r
}

/// The size a string type's data has with its terminators: one NUL for
/// `REG_SZ` and `REG_EXPAND_SZ`, two for `REG_MULTI_SZ` (D307).
fn terminated(t: u32, p: u64, n: usize) -> usize {
    let n = n & !1;
    let unit = |i: usize| GuestPtr::<u16>::new(p).add(i).read();
    let u = n / 2;
    match t {
        ty::SZ | ty::EXPAND_SZ => {
            if u > 0 && unit(u - 1) == 0 {
                n
            } else {
                n + 2
            }
        }
        ty::MULTI_SZ => {
            if u >= 2 && unit(u - 1) == 0 && unit(u - 2) == 0 {
                n
            } else if u >= 1 && unit(u - 1) == 0 {
                n + 2
            } else {
                n + 4
            }
        }
        _ => n,
    }
}

/// `RRF_*` flags.
pub mod rrf {
    pub const RT_ANY: u32 = 0xFFFF;
    pub const NOEXPAND: u32 = 0x1000_0000;
    pub const ZEROONFAILURE: u32 = 0x2000_0000;
    pub const SUBKEY_WOW6464KEY: u32 = 0x0001_0000;
    pub const SUBKEY_WOW6432KEY: u32 = 0x0002_0000;
}

/// Does `RRF_RT_*` mask `rt` take type `t`?
fn type_ok(rt: u32, t: u32) -> bool {
    if rt == rrf::RT_ANY {
        return true;
    }
    let bit = match t {
        ty::NONE => 0x01,
        ty::SZ => 0x02,
        ty::EXPAND_SZ => 0x04,
        ty::BINARY => 0x08,
        ty::DWORD => 0x10,
        ty::MULTI_SZ => 0x20,
        ty::QWORD => 0x40,
        _ => 0,
    };
    rt & bit != 0
}

/// `LSTATUS RegGetValueW(HKEY hkey, LPCWSTR lpSubKey, LPCWSTR lpValue, DWORD dwFlags,
/// LPDWORD pdwType, PVOID pvData, LPDWORD pcbData)`, as r3 measured it (D307).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegGetValueW(hkey: SPtr, sub: Ptr, name: Ptr, flags: u32, t: Ptr, data: Ptr, size: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let name = nt_types::wide(name);
    let t = nt_types::wide(t);
    let data = nt_types::wide(data);
    let size = nt_types::wide(size);
    let rt = flags & rrf::RT_ANY;
    if rt == 0 || (data != 0 && size == 0) {
        return e::INVALID_PARAMETER;
    }
    let cap = if data != 0 { read_u32(size) as usize } else { 0 };
    let r = get_value(hkey, sub, name, flags, t, data, size, cap);
    if r != 0 && data != 0 && flags & rrf::ZEROONFAILURE != 0 {
        fill(data, cap as u64, 0);
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn get_value(hkey: u64, sub: u64, name: u64, flags: u32, t: u64, data: u64, size: u64, cap: usize) -> u32 {
    let rt = flags & rrf::RT_ANY;
    let mut view = 0;
    if flags & rrf::SUBKEY_WOW6464KEY != 0 {
        view |= ka::WOW64_64KEY;
    }
    if flags & rrf::SUBKEY_WOW6432KEY != 0 {
        view |= ka::WOW64_32KEY;
    }
    let o = match open_opt(hkey, sub, ka::QUERY_VALUE | view) {
        Ok(o) => o,
        Err(x) => return x,
    };
    let (vt, b, off, n) = match read_value(o.k, name) {
        Ok(v) => v,
        Err(s) => {
            if s == NOT_FOUND && t != 0 {
                write_u32(t, ty::NONE);
            }
            return st(s);
        }
    };
    let raw = b.p() + off as u64;
    // Without a size only the value's presence and type are asked for.
    let put_size = |n: usize| {
        if size != 0 {
            write_u32(size, n as u32);
        }
    };
    if vt == ty::EXPAND_SZ && flags & rrf::NOEXPAND == 0 {
        // Expanded: reported as REG_SZ with the stored size, or the
        // expansion's if larger (r3 `tree-getvalue-exp`).
        let mut src = Buf::new();
        src.push(raw, n & !1);
        src.push_u16(0);
        let need = 2 * crate::env::ExpandEnvironmentStringsW(GuestPtr::new(src.p()), GuestPtr::null(), 0) as usize;
        let report = n.max(need);
        if t != 0 {
            write_u32(t, ty::SZ);
        }
        put_size(report);
        if data != 0 {
            if n <= cap {
                copy(data, raw, n as u64);
            }
            if need > cap {
                return e::MORE_DATA;
            }
            crate::env::ExpandEnvironmentStringsW(GuestPtr::new(src.p()), GuestPtr::new(data), (cap / 2) as u32);
        }
        return if type_ok(rt, ty::SZ) { e::SUCCESS } else { e::UNSUPPORTED_TYPE };
    }
    if t != 0 {
        write_u32(t, vt);
    }
    let string = matches!(vt, ty::SZ | ty::EXPAND_SZ | ty::MULTI_SZ);
    let full = if string { terminated(vt, raw, n) } else { n };
    let (reported, fits) = if data == 0 {
        (if string { full + 2 } else { full }, true)
    } else if full <= cap {
        (full, true)
    } else {
        (if string { full + 2 } else { full }, false)
    };
    put_size(reported);
    if !type_ok(rt, vt) {
        return e::UNSUPPORTED_TYPE;
    }
    if !fits {
        return e::MORE_DATA;
    }
    if data != 0 {
        copy(data, raw, n as u64);
        fill(data + n as u64, (full - n) as u64, 0);
    }
    e::SUCCESS
}

/// `LSTATUS RegQueryMultipleValuesW(HKEY hKey, PVALENTW val_list, DWORD num_vals,
/// LPWSTR lpValueBuf, LPDWORD ldwTotsize)`: `NtQueryMultipleValueKey`'s
/// packing (D305); a NULL buffer is `ERROR_NOACCESS` (D307).
#[unsafe(no_mangle)]
pub extern "system" fn RegQueryMultipleValuesW(hkey: SPtr, list: Ptr, count: u32, buffer: Ptr, total: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let list = nt_types::wide(list);
    let buffer = nt_types::wide(buffer);
    let total = nt_types::wide(total);
    if total == 0 {
        return e::INVALID_PARAMETER;
    }
    if buffer == 0 {
        return e::NOACCESS;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    // The KEY_VALUE_ENTRYs, then the names' UNICODE_STRINGs.
    let n = count as usize;
    let Some(mut tab) = Buf::with(n * (size_of::<KeyValueEntry>() + size_of::<UnicodeString>()) + 8) else {
        return e::NOT_ENOUGH_MEMORY;
    };
    let list = GuestPtr::<ValentW>::new(list);
    let entries = GuestPtr::<KeyValueEntry>::new(tab.p());
    let strings = entries.add(n).cast::<UnicodeString>();
    for i in 0..n {
        let name = field!(list.add(i), ValentW.valuename).read();
        strings.add(i).write(base::unicode_string(nt_types::wide(name)));
        field!(entries.add(i), KeyValueEntry.value_name).write(nt_types::narrow(strings.add(i).addr()));
    }
    tab.len = tab.cap;
    let mut length = read_u32(total);
    let mut required = 0u32;
    let s = imports::NtQueryMultipleValueKey(k.h, tab.p(), count, buffer, addr_of(&mut length), addr_of(&mut required));
    if s == BUFFER_OVERFLOW {
        write_u32(total, required);
        return e::MORE_DATA;
    }
    if s != 0 {
        return st(s);
    }
    write_u32(total, length);
    // The three fields in this order, never the name or the holes.
    for i in 0..n {
        let entry = entries.add(i).read();
        let v = list.add(i);
        field!(v, ValentW.valuelen).write(entry.data_length);
        field!(v, ValentW.valueptr).write(nt_types::narrow(buffer + entry.data_offset as u64));
        field!(v, ValentW.type_).write(entry.type_);
    }
    e::SUCCESS
}

// ---------------------------------------------------------------------------
// Enumeration and information, with HKCR's halves merged (D307).

/// The merged entries of an HKCR key's two halves: names (UTF-16, in
/// `chars`) with the half and index they come from, sorted by upcased
/// name, the user's entry first.
struct Merged {
    chars: Buf,
    /// [`MergedEntry`]s.
    entries: Buf,
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// One merged entry in `Merged::entries`' process-heap block: its name
    /// (`off` and `units` in `chars`), and the key and index it is read from.
    /// 24 bytes, as the six words written before (its block's size grows with
    /// it, D688 rule 3).
    #[repr(C)]
    struct MergedEntry {
        off: u32 = 0,
        units: u32 = 4,
        key: u64 = 8,
        index: u32 = 16,
        /// Zero.
        _pad: u32 = 20,
    }
}

impl Merged {
    fn count(&self) -> usize {
        self.entries.len / size_of::<MergedEntry>()
    }

    fn at(&self, i: usize) -> GuestPtr<MergedEntry> {
        GuestPtr::<MergedEntry>::new(self.entries.p()).add(i)
    }

    fn entry(&self, i: usize) -> (usize, usize, u64, u32) {
        let e = self.at(i);
        (
            field!(e, MergedEntry.off).read() as usize,
            field!(e, MergedEntry.units).read() as usize,
            field!(e, MergedEntry.key).read(),
            field!(e, MergedEntry.index).read(),
        )
    }

    fn name(&self, i: usize) -> (u64, usize) {
        let (off, n, _, _) = self.entry(i);
        (self.chars.p() + 2 * off as u64, n)
    }
}

fn cmp_fold(a: (u64, usize), b: (u64, usize)) -> core::cmp::Ordering {
    for i in 0..a.1.min(b.1) {
        let (x, y) = (
            rtl::case::upcase(GuestPtr::<u16>::new(a.0).add(i).read()),
            rtl::case::upcase(GuestPtr::<u16>::new(b.0).add(i).read()),
        );
        if x != y {
            return x.cmp(&y);
        }
    }
    a.1.cmp(&b.1)
}

/// The merged subkeys (`values` false) or values of `k` and its machine
/// counterpart; `m` is that counterpart (closed by the caller).
fn merge(k: Key, m: u64, values: bool) -> Result<Merged, u32> {
    let mut out = Merged { chars: Buf::new(), entries: Buf::new() };
    for h in [k.h, m] {
        for i in 0.. {
            let b = match info(h, Some(i), if values { vc::BASIC } else { kc::BASIC }, None, values) {
                Ok(b) => b,
                Err(NO_MORE_ENTRIES) => break,
                Err(s) => return Err(s),
            };
            let (p, n) = if values {
                let v = GuestPtr::<KeyValueBasicInformation>::new(b.p());
                tail(v, field!(v, KeyValueBasicInformation.name_length).read())
            } else {
                let k = GuestPtr::<KeyBasicInformation>::new(b.p());
                tail(k, field!(k, KeyBasicInformation.name_length).read())
            };
            // The user's entry wins a name both halves have.
            if h == m && (0..out.count()).any(|j| cmp_fold(out.name(j), (p, n)).is_eq()) {
                continue;
            }
            let off = out.chars.units();
            if !out.chars.push(p, 2 * n) {
                return Err(NtStatus::NO_MEMORY.0);
            }
            let mut rec = MergedEntry { off: off as u32, units: n as u32, key: h, index: i, _pad: 0 };
            if !out.entries.push(addr_of(&mut rec), size_of::<MergedEntry>()) {
                return Err(NtStatus::NO_MEMORY.0);
            }
        }
    }
    // Insertion sort by upcased name.
    let count = out.count();
    for i in 1..count {
        let mut j = i;
        while j > 0 && cmp_fold(out.name(j - 1), out.name(j)).is_gt() {
            const N: usize = size_of::<MergedEntry>();
            let (a, b) = (out.at(j - 1).addr(), out.at(j).addr());
            let mut tmp = [0u8; N];
            copy(addr_of(&mut tmp), a, N as u64);
            copy(a, b, N as u64);
            copy(b, addr_of(&mut tmp), N as u64);
            j -= 1;
        }
    }
    Ok(out)
}

/// The key and index entry `index` of an enumeration is read from.
fn source(k: Key, index: u32, values: bool) -> Result<(u64, u32, Option<u64>), u32> {
    let Some(m) = counterpart(k, if values { ka::QUERY_VALUE } else { ka::ENUMERATE_SUB_KEYS }) else {
        return Ok((k.h, index, None));
    };
    let r = merge(k, m, values).map(|mg| {
        if (index as usize) < mg.count() {
            let (_, _, h, i) = mg.entry(index as usize);
            (h, i)
        } else {
            (k.h, u32::MAX)
        }
    });
    match r {
        Ok((h, i)) => Ok((h, i, Some(m))),
        Err(s) => {
            base::close(m);
            Err(s)
        }
    }
}

/// Copy `n` units at `src` with a NUL to `dst` of `*cch` units: the name
/// must fit with its NUL (r3 `buf-enumkey-exact-no-nul`).
fn put_name(src: u64, n: usize, dst: u64, cch: u64) -> bool {
    if n + 1 > read_u32(cch) as usize {
        return false;
    }
    copy(dst, src, 2 * n as u64);
    GuestPtr::<u16>::new(dst).add(n).write(0);
    write_u32(cch, n as u32);
    true
}

/// `LSTATUS RegEnumKeyExW(HKEY hKey, DWORD dwIndex, LPWSTR lpName, LPDWORD lpcchName,
/// LPDWORD lpReserved, LPWSTR lpClass, LPDWORD lpcchClass, PFILETIME lpftLastWriteTime)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegEnumKeyExW(
    hkey: SPtr,
    index: u32,
    name: Ptr,
    cch: Ptr,
    reserved: Ptr,
    class: Ptr,
    cch_class: Ptr,
    time: Ptr,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let cch = nt_types::wide(cch);
    let reserved = nt_types::wide(reserved);
    let class = nt_types::wide(class);
    let cch_class = nt_types::wide(cch_class);
    let time = nt_types::wide(time);
    if name == 0 || cch == 0 || reserved != 0 || (class != 0 && cch_class == 0) {
        return e::INVALID_PARAMETER;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    let (h, i, m) = match source(k, index, false) {
        Ok(v) => v,
        Err(s) => return st(s),
    };
    let r = if i == u32::MAX { Err(NO_MORE_ENTRIES) } else { info(h, Some(i), kc::NODE, None, false) };
    if let Some(m) = m {
        base::close(m);
    }
    let b = match r {
        Ok(b) => b,
        Err(s) => return st(s),
    };
    let p = GuestPtr::<KeyNodeInformation>::new(b.p());
    let node = p.read();
    let (at, nlen) = tail(p, node.name_length);
    if !put_name(at, nlen, name, cch) {
        return e::MORE_DATA;
    }
    if class != 0 && !put_name(b.p() + node.class_offset as u64, node.class_length as usize / 2, class, cch_class) {
        return e::MORE_DATA;
    }
    if time != 0 {
        write_u64(time, node.last_write_time as u64);
    }
    e::SUCCESS
}

/// `LSTATUS RegEnumValueW(HKEY hKey, DWORD dwIndex, LPWSTR lpValueName,
/// LPDWORD lpcchValueName, LPDWORD lpReserved, LPDWORD lpType, LPBYTE lpData,
/// LPDWORD lpcbData)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegEnumValueW(
    hkey: SPtr,
    index: u32,
    name: Ptr,
    cch: Ptr,
    reserved: Ptr,
    t: Ptr,
    data: Ptr,
    size: Ptr,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let name = nt_types::wide(name);
    let cch = nt_types::wide(cch);
    let reserved = nt_types::wide(reserved);
    let t = nt_types::wide(t);
    let data = nt_types::wide(data);
    let size = nt_types::wide(size);
    if name == 0 || cch == 0 || reserved != 0 || (data != 0 && size == 0) {
        return e::INVALID_PARAMETER;
    }
    let (vt, b, nlen, doff, dlen) = match enum_value(hkey, index) {
        Ok(v) => v,
        Err(x) => return x,
    };
    let names_fit = nlen < read_u32(cch) as usize;
    let data_fits = data == 0 || dlen <= read_u32(size) as usize;
    if t != 0 {
        write_u32(t, vt);
    }
    if size != 0 {
        write_u32(size, dlen as u32);
    }
    if !names_fit || !data_fits {
        return e::MORE_DATA;
    }
    put_name(full_name(&b), nlen, name, cch);
    if data != 0 {
        copy(data, b.p() + doff as u64, dlen as u64);
    }
    e::SUCCESS
}

/// Value `index` of `hkey` (merged for HKCR): `(type, KEY_VALUE_FULL_INFORMATION,
/// name units, data offset, data length)`; the name follows the fixed part
/// ([`full_name`]).
pub fn enum_value(hkey: u64, index: u32) -> Result<(u32, Buf, usize, usize, usize), u32> {
    let k = key(hkey)?;
    let (h, i, m) = source(k, index, true).map_err(st)?;
    let r = if i == u32::MAX { Err(NO_MORE_ENTRIES) } else { info(h, Some(i), vc::FULL, None, true) };
    if let Some(m) = m {
        base::close(m);
    }
    let b = r.map_err(st)?;
    let v = GuestPtr::<KeyValueFullInformation>::new(b.p()).read();
    Ok((v.type_, b, v.name_length as usize / 2, v.data_offset as usize, v.data_length as usize))
}

/// The name in [`enum_value`]'s `KEY_VALUE_FULL_INFORMATION` `b`.
pub fn full_name(b: &Buf) -> u64 {
    GuestPtr::<KeyValueFullInformation>::new(b.p()).add(1).addr()
}

/// `RegQueryInfoKey`'s numbers: `[subkeys, max subkey name, max class,
/// values, max value name, max data]` (names in units), the class, the
/// time.
pub struct KeyInfo {
    pub n: [u32; 6],
    pub class: Buf,
    pub time: u64,
    pub sd: u32,
}

pub fn query_info(hkey: u64) -> Result<KeyInfo, u32> {
    if let Some(i) = predefined(hkey)
        && matches!(i, 4 | 0x50 | 0x60)
    {
        // The performance keys: zeros (r3 `predef-info`).
        return Ok(KeyInfo { n: [0; 6], class: Buf::new(), time: 0, sd: 0 });
    }
    let k = key(hkey)?;
    let full = |h: u64| -> Result<([u32; 6], Buf, u64), u32> {
        let b = info(h, None, kc::FULL, None, false)?;
        let f = GuestPtr::<KeyFullInformation>::new(b.p()).read();
        let n = [
            f.sub_keys,
            f.max_name_len / 2,
            f.max_class_len / 2,
            f.values,
            f.max_value_name_len / 2,
            f.max_value_data_len,
        ];
        let mut class = Buf::new();
        class.push(b.p() + f.class_offset as u64, f.class_length as usize);
        Ok((n, class, f.last_write_time as u64))
    };
    let (mut n, class, time) = full(k.h).map_err(st)?;
    if let Some(m) = counterpart(k, ka::READ) {
        let r = (|| {
            let (mn, _, _) = full(m)?;
            for j in [1, 2, 4, 5] {
                n[j] = n[j].max(mn[j]);
            }
            n[0] = merge(k, m, false)?.count() as u32;
            n[3] = merge(k, m, true)?.count() as u32;
            Ok::<(), u32>(())
        })();
        base::close(m);
        r.map_err(st)?;
    }
    let mut sd = 0u32;
    let _ = gate_call(&RawCall::new(Sysno::MinwineQueryKeySecurity, &[k.h, 7, 0, 0, addr_of(&mut sd)]));
    Ok(KeyInfo { n, class, time, sd })
}

/// `LSTATUS RegQueryInfoKeyW(HKEY hKey, LPWSTR lpClass, LPDWORD lpcchClass, LPDWORD
/// lpReserved, LPDWORD lpcSubKeys, LPDWORD lpcbMaxSubKeyLen, LPDWORD lpcbMaxClassLen,
/// LPDWORD lpcValues, LPDWORD lpcbMaxValueNameLen, LPDWORD lpcbMaxValueLen,
/// LPDWORD lpcbSecurityDescriptor, PFILETIME lpftLastWriteTime)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RegQueryInfoKeyW(
    hkey: SPtr,
    class: Ptr,
    cch_class: Ptr,
    reserved: Ptr,
    subkeys: Ptr,
    max_sub: Ptr,
    max_class: Ptr,
    values: Ptr,
    max_name: Ptr,
    max_data: Ptr,
    sd: Ptr,
    time: Ptr,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let class = nt_types::wide(class);
    let cch_class = nt_types::wide(cch_class);
    let reserved = nt_types::wide(reserved);
    let subkeys = nt_types::wide(subkeys);
    let max_sub = nt_types::wide(max_sub);
    let max_class = nt_types::wide(max_class);
    let values = nt_types::wide(values);
    let max_name = nt_types::wide(max_name);
    let max_data = nt_types::wide(max_data);
    let sd = nt_types::wide(sd);
    let time = nt_types::wide(time);
    if reserved != 0 || (class != 0 && cch_class == 0) {
        return e::INVALID_PARAMETER;
    }
    let ki = match query_info(hkey) {
        Ok(v) => v,
        Err(x) => return x,
    };
    let mut r = e::SUCCESS;
    if class != 0 && !put_name(ki.class.p(), ki.class.units(), class, cch_class) {
        write_u32(cch_class, ki.class.units() as u32);
        r = e::MORE_DATA;
    } else if class == 0 && cch_class != 0 {
        write_u32(cch_class, ki.class.units() as u32);
    }
    for (p, v) in [
        (subkeys, ki.n[0]),
        (max_sub, ki.n[1]),
        (max_class, ki.n[2]),
        (values, ki.n[3]),
        (max_name, ki.n[4]),
        (max_data, ki.n[5]),
        (sd, ki.sd),
    ] {
        if p != 0 {
            write_u32(p, v);
        }
    }
    if time != 0 {
        write_u64(time, ki.time);
    }
    r
}

/// `LSTATUS RegFlushKey(HKEY hKey)`
#[unsafe(no_mangle)]
pub extern "system" fn RegFlushKey(hkey: SPtr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    match handle(hkey) {
        Ok(h) => st(imports::NtFlushKey(h)),
        Err(x) => x,
    }
}

// ---------------------------------------------------------------------------
// Copying a tree.

fn copy_tree(src: u64, dst: u64) -> u32 {
    for i in 0.. {
        let b = match info(src, Some(i), vc::FULL, None, true) {
            Ok(b) => b,
            Err(NO_MORE_ENTRIES) => break,
            Err(s) => return st(s),
        };
        let p = GuestPtr::<KeyValueFullInformation>::new(b.p());
        let v = p.read();
        let (at, n) = tail(p, v.name_length);
        let mut us = UnicodeString::counted(BuffPtr::new(at), n);
        let s = imports::NtSetValueKey(dst, addr_of(&mut us), 0, v.type_, b.p() + v.data_offset as u64, v.data_length);
        if s != 0 {
            return st(s);
        }
    }
    for i in 0.. {
        let b = match info(src, Some(i), kc::NODE, None, false) {
            Ok(b) => b,
            Err(NO_MORE_ENTRIES) => break,
            Err(s) => return st(s),
        };
        let p = GuestPtr::<KeyNodeInformation>::new(b.p());
        let node = p.read();
        let name = tail(p, node.name_length);
        let mut cls = Buf::new();
        cls.push(b.p() + node.class_offset as u64, node.class_length as usize);
        cls.push_u16(0);
        let c = match nt_open(src, name, ka::READ, 0) {
            Ok(c) => c,
            Err(s) => return st(s),
        };
        let r = match nt_create(dst, name, ka::ALL, 0, if cls.len > 2 { cls.p() } else { 0 }, 0) {
            Ok((d, _)) => {
                let r = copy_tree(c, d);
                base::close(d);
                r
            }
            Err(s) => st(s),
        };
        base::close(c);
        if r != 0 {
            return r;
        }
    }
    e::SUCCESS
}

/// `LSTATUS RegCopyTreeW(HKEY hKeySrc, LPCWSTR lpSubKey, HKEY hKeyDest)`
#[unsafe(no_mangle)]
pub extern "system" fn RegCopyTreeW(src: SPtr, sub: Ptr, dst: SPtr) -> u32 {
    let src = nt_types::wide_s(src);
    let sub = nt_types::wide(sub);
    let dst = nt_types::wide_s(dst);
    let d = match key(dst) {
        Ok(k) => k,
        Err(x) => return x,
    };
    match open_opt(src, sub, ka::READ) {
        Ok(o) => copy_tree(o.k.h, d.h),
        Err(x) => x,
    }
}

// ---------------------------------------------------------------------------
// Notification and security.

/// The `IO_STATUS_BLOCK` of asynchronous `RegNotifyChangeKeyValue` requests:
/// the event reports the change, so no one reads it (D306).
static NOTIFY_IOSB: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// `LSTATUS RegNotifyChangeKeyValue(HKEY hKey, BOOL bWatchSubtree, DWORD dwNotifyFilter,
/// HANDLE hEvent, BOOL fAsynchronous)`
#[unsafe(no_mangle)]
pub extern "system" fn RegNotifyChangeKeyValue(
    hkey: SPtr,
    tree: u32,
    filter: u32,
    event: SPtr,
    asynchronous: u32,
) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let event = nt_types::wide_s(event);
    if asynchronous != 0 && event == 0 {
        return e::INVALID_PARAMETER;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    let filter = filter & !nt_types::registry::notify::THREAD_AGNOSTIC;
    let mut local = IoStatusBlock::default();
    let iosb = if asynchronous != 0 { NOTIFY_IOSB.as_ptr() as u64 } else { addr_of(&mut local) };
    let s =
        imports::NtNotifyChangeKey(k.h, event, 0, 0, iosb, filter, (tree != 0) as u8, 0, 0, (asynchronous != 0) as u8);
    if NtStatus(s).is_success() { e::SUCCESS } else { st(s) }
}

/// `LSTATUS RegGetKeySecurity(HKEY hKey, SECURITY_INFORMATION SecurityInformation,
/// PSECURITY_DESCRIPTOR pSecurityDescriptor, LPDWORD lpcbSecurityDescriptor)` (D307)
#[unsafe(no_mangle)]
pub extern "system" fn RegGetKeySecurity(hkey: SPtr, info: u32, sd: Ptr, size: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sd = nt_types::wide(sd);
    let size = nt_types::wide(size);
    if size == 0 {
        return e::NOACCESS;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    let len = read_u32(size) as u64;
    let s = gate_call(&RawCall::new(Sysno::MinwineQueryKeySecurity, &[k.h, info as u64, sd, len, size]));
    st(s.0)
}

/// `LSTATUS RegSetKeySecurity(HKEY hKey, SECURITY_INFORMATION SecurityInformation,
/// PSECURITY_DESCRIPTOR pSecurityDescriptor)` (D307)
#[unsafe(no_mangle)]
pub extern "system" fn RegSetKeySecurity(hkey: SPtr, info: u32, sd: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sd = nt_types::wide(sd);
    if sd == 0 {
        return e::INVALID_PARAMETER;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    st(gate_call(&RawCall::new(Sysno::MinwineSetKeySecurity, &[k.h, info as u64, sd])).0)
}

// ---------------------------------------------------------------------------
// Hive files (D308).

/// An `OBJECT_ATTRIBUTES` over the NT path of DOS path `file`.
fn file_oa(p: &mut NtPath) -> ObjectAttributes {
    ObjectAttributes::new(addr_of(&mut p.us), OBJ_CASE_INSENSITIVE)
}

/// `LSTATUS RegLoadKeyW(HKEY hKey, LPCWSTR lpSubKey, LPCWSTR lpFile)`: the
/// hive mounted at `hKey\lpSubKey` (directly below MACHINE or USER, r6).
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadKeyW(hkey: SPtr, sub: Ptr, file: Ptr) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let sub = nt_types::wide(sub);
    let file = nt_types::wide(file);
    if sub == 0 || file == 0 {
        return e::INVALID_PARAMETER;
    }
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    let base_name = match name_of(k.h) {
        Ok(b) => b,
        Err(s) => return st(s),
    };
    let Some(target) = join(&[(base_name.p(), base_name.units()), (sub, wlen(sub))]) else {
        return e::NOT_ENOUGH_MEMORY;
    };
    let mut tus = target.us();
    let mut toa = ObjectAttributes::new(addr_of(&mut tus), OBJ_CASE_INSENSITIVE);
    let mut p = match NtPath::new(file) {
        Ok(p) => p,
        Err(s) => return st(s),
    };
    let mut foa = file_oa(&mut p);
    st(imports::NtLoadKey(addr_of(&mut toa), addr_of(&mut foa)))
}

/// `LSTATUS RegUnLoadKeyW(HKEY hKey, LPCWSTR lpSubKey)`: the hive
/// `RegLoadKeyW` mounted at `hKey\lpSubKey`, or at `hKey` itself without a
/// name (D1281). Any handle still open in it is `ERROR_ACCESS_DENIED`.
#[unsafe(no_mangle)]
pub extern "system" fn RegUnLoadKeyW(hkey: SPtr, sub: Ptr) -> u32 {
    let sub = nt_types::wide(sub);
    let base = match key(nt_types::wide_s(hkey)).and_then(|k| name_of(k.h).map_err(st)) {
        Ok(b) => b,
        Err(x) => return x,
    };
    let len = if sub == 0 { 0 } else { wlen(sub) };
    let Some(target) = join(&[(base.p(), base.units()), (sub, len)]) else {
        return e::NOT_ENOUGH_MEMORY;
    };
    let mut us = target.us();
    let mut oa = ObjectAttributes::new(addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    st(imports::NtUnloadKey(addr_of(&mut oa)))
}

static APP_HIVES: AtomicU32 = AtomicU32::new(0);

/// `LSTATUS RegLoadAppKeyW(LPCWSTR lpFile, PHKEY phkResult, REGSAM samDesired,
/// DWORD dwOptions, DWORD Reserved)`: mounted at `\REGISTRY\A\{GUID}` (r4).
#[unsafe(no_mangle)]
pub extern "system" fn RegLoadAppKeyW(file: Ptr, out: Ptr, sam: u32, options: u32, reserved: u32) -> u32 {
    let file = nt_types::wide(file);
    let out = nt_types::wide(out);
    if file == 0 || out == 0 || reserved != 0 {
        return e::INVALID_PARAMETER;
    }
    // A GUID of its own for each load.
    let seed = ptr::rdtsc_ordered() ^ ((APP_HIVES.fetch_add(1, Ordering::Relaxed) as u64) << 40) ^ ptr::peb().addr();
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut target = ascii(r"\REGISTRY\A\{");
    let hex = b"0123456789ABCDEF";
    for (i, group) in [8, 4, 4, 4, 12].iter().enumerate() {
        if i != 0 {
            target.push_u16(b'-' as u16);
        }
        for _ in 0..*group {
            x = x.rotate_left(4) ^ (x >> 7).wrapping_mul(31);
            target.push_u16(hex[(x & 15) as usize] as u16);
        }
    }
    target.push_u16(b'}' as u16);
    let mut tus = target.us();
    let mut toa = ObjectAttributes::new(addr_of(&mut tus), OBJ_CASE_INSENSITIVE);
    let mut p = match NtPath::new(file) {
        Ok(p) => p,
        Err(s) => return st(s),
    };
    let mut foa = file_oa(&mut p);
    // REG_APP_HIVE, and REG_PROCESS_PRIVATE for REG_PROCESS_APPKEY.
    let flags = 0x10 | if options & 1 != 0 { 0x20 } else { 0 };
    let mut h = 0u64;
    let s = imports::NtLoadKeyEx(addr_of(&mut toa), addr_of(&mut foa), flags, 0, 0, sam, addr_of(&mut h), 0);
    if s != 0 {
        return st(s);
    }
    write_ptr(out, h);
    e::SUCCESS
}

/// Open DOS path `file` for a hive call.
fn hive_file(file: u64, write: bool) -> Result<u64, u32> {
    let mut p = NtPath::new(file)?;
    let mut oa = file_oa(&mut p);
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    // GENERIC_WRITE or GENERIC_READ with SYNCHRONIZE; FILE_CREATE or
    // FILE_OPEN; synchronous, not a directory.
    let (access, disposition) = if write { (0x4000_0000, 2) } else { (0x8000_0000, 1) };
    let s = imports::NtCreateFile(
        addr_of(&mut h),
        access | 0x0010_0000,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        0,
        0x80,
        if write { 0 } else { 1 },
        disposition,
        0x60,
        0,
        0,
    );
    if s == 0 { Ok(h) } else { Err(s) }
}

/// `LSTATUS RegRestoreKeyW(HKEY hKey, LPCWSTR lpFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RegRestoreKeyW(hkey: SPtr, file: Ptr, flags: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let file = nt_types::wide(file);
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    match hive_file(file, false) {
        Ok(f) => {
            let s = imports::NtRestoreKey(k.h, f, flags);
            base::close(f);
            st(s)
        }
        Err(s) => st(s),
    }
}

/// `LSTATUS RegSaveKeyExW(HKEY hKey, LPCWSTR lpFile, const LPSECURITY_ATTRIBUTES
/// lpSecurityAttributes, DWORD Flags)`: `REG_STANDARD_FORMAT` (1) or
/// `REG_LATEST_FORMAT` (2), the latter optionally with `REG_NO_COMPRESSION`
/// (4); an existing file is `ERROR_ALREADY_EXISTS` (r4).
#[unsafe(no_mangle)]
pub extern "system" fn RegSaveKeyExW(hkey: SPtr, file: Ptr, _sa: Ptr, flags: u32) -> u32 {
    let hkey = nt_types::wide_s(hkey);
    let file = nt_types::wide(file);
    let _sa = nt_types::wide(_sa);
    let format = match flags {
        1 => Some(1),
        2 | 6 => Some(2),
        _ => None,
    };
    save(hkey, file, format)
}

/// Save `hkey` to a new file. The file is created before the format is
/// checked, and a refused format leaves it (r7 `hive-save-bad-flags`: the
/// next save to it is `ERROR_ALREADY_EXISTS`).
pub fn save(hkey: u64, file: u64, format: Option<u32>) -> u32 {
    let k = match key(hkey) {
        Ok(k) => k,
        Err(x) => return x,
    };
    match hive_file(file, true) {
        Ok(f) => {
            let r = match format {
                Some(fmt) => st(imports::NtSaveKeyEx(k.h, f, fmt)),
                None => e::INVALID_PARAMETER,
            };
            base::close(f);
            r
        }
        Err(s) => st(s),
    }
}

/// The NUL-terminated units of `s`, for the A functions' callers.
pub fn units(s: u64) -> usize {
    wlen(s)
}
