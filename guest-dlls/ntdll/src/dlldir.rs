//! The DLL directory of `SetDllDirectory` (M11, D908, D912): ntdll keeps
//! it, as Windows' loader does, so that every `LdrLoadDll` without a search
//! path sees it: kernelbase's `LoadLibraryEx` without `LOAD_LIBRARY_SEARCH_*`
//! flags, the delay-load resolver ([`crate::delayload`]) and ntdll's own
//! loads. `LdrLoadDll` passes the runtime's loader a search path string
//! (`DllPath`):
//!
//! - none set (never, or after NULL): `;<current directory>;<PATH>`, the
//!   current directory after System32 (native run 49848658812 found a DLL
//!   only there; its rank after System32 is the documented one, D912);
//! - a directory set: `<directory>;;<PATH>`, made absolute against the
//!   current directory of the moment, searched after the application
//!   directory and before System32, and the current directory is not
//!   searched;
//! - "" set: `;<PATH>`, the current directory is not searched (run
//!   49848658812: `empty-a fail 126`).
//!
//! The directories of the `PATH` variable of the moment end every one of
//! them, as Microsoft documents the standard order (D1210; that they stay
//! after `SetDllDirectory` is documented too, not observed).
//!
//! `LdrSetDllDirectory` and `LdrGetDllDirectory` are real ntdll exports; their
//! prototypes are phnt's (`ntldr.h`) and what they do beyond storing and
//! returning the string is inferred, not observed (D908).
//!
//! The directories of `AddDllDirectory` and the flags of
//! `SetDefaultDllDirectories` are kept here too (D1277): phnt has
//! `LdrAddDllDirectory`, `LdrRemoveDllDirectory` and
//! `LdrSetDefaultDllDirectories` under the Win32 functions, whose rules
//! (Learn, D179) they have. A bare name is looked for in the added
//! directories, then in the DLL directory, before the runtime's loader looks
//! elsewhere: their order "is unspecified" (Learn).

use core::sync::atomic::{AtomicU32, Ordering};

use nt_types::abi::{BuffPtr, UnicodeString};
use nt_types::{NtStatus, Ptr, Sysno, narrow, wide};

use guest_common::sync::SpinLock;

use crate::path::{self, Scratch};
use crate::ptr::{GuestPtr, GuestSlice, addr_of, write_ptr};
use crate::shared_list::SharedList;
use crate::stubs::call;

/// The DLL directory's state.
enum State {
    /// Never set, or set to NULL: the standard order, the current
    /// directory in it.
    Default,
    /// Set to "": the standard order without the current directory.
    Empty,
    /// Set to a directory (no NUL), kept as given.
    Dir(Scratch),
}

static DLL_DIRECTORY: SpinLock<State> = SpinLock::new(State::Default);

/// What [`snapshot`] copies.
enum Seen {
    Default,
    Empty,
    Dir(Scratch),
}

/// A copy of the state, a directory with room for one more unit. The copy
/// is made under the lock into a block allocated outside it, so no heap
/// call or guest write happens under the lock.
fn snapshot() -> Result<Seen, NtStatus> {
    loop {
        let n = match &*DLL_DIRECTORY.lock() {
            State::Default => return Ok(Seen::Default),
            State::Empty => return Ok(Seen::Empty),
            State::Dir(v) => v.len(),
        };
        let mut copy = path::scratch(n + 1).ok_or(NtStatus::NO_MEMORY)?;
        let fits = DLL_DIRECTORY.with(|d| match d {
            State::Dir(cur) if cur.len() <= n => {
                copy.truncate(cur.len());
                copy.copy_from_slice(cur);
                Some(true)
            }
            State::Dir(_) => Some(false),
            State::Default | State::Empty => None,
        });
        match fits {
            Some(true) => return Ok(Seen::Dir(copy)),
            Some(false) | None => continue,
        }
    }
}

/// `NTSTATUS LdrSetDllDirectory(PCUNICODE_STRING DllDirectory)`: replaces
/// the directory. NULL restores the default order; an empty string
/// (`Length` 0) sets none and takes the current directory out of the
/// order (D912; how kernelbase hands "" over is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LdrSetDllDirectory(dir: Ptr) -> u32 {
    let dir = nt_types::wide(dir);
    let new = if dir == 0 {
        State::Default
    } else {
        let s = GuestPtr::<UnicodeString>::new(dir).read();
        let n = usize::from(s.length) / 2;
        if n == 0 || s.buffer.addr() == 0 {
            State::Empty
        } else {
            let Some(mut v) = path::scratch(n) else { return NtStatus::NO_MEMORY.to_raw() };
            GuestSlice::new(GuestPtr::<u16>::new(s.buffer.addr()), n).read_into(&mut v);
            State::Dir(v)
        }
    };
    // The old copy is freed after the lock is let go.
    let old = DLL_DIRECTORY.with(|d| core::mem::replace(d, new));
    drop(old);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS LdrGetDllDirectory(PUNICODE_STRING DllDirectory)`: the
/// directory into the caller's buffer with a NUL, `Length` its bytes
/// without the NUL; with no room for both, `STATUS_BUFFER_TOO_SMALL` and
/// `Length` still the bytes it needs without the NUL (D908, inferred). No
/// directory is an empty string.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllDirectory(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let dir = match snapshot() {
        Ok(d) => d,
        Err(s) => return s.to_raw(),
    };
    let units: &[u16] = match &dir {
        Seen::Dir(v) => v,
        Seen::Default | Seen::Empty => &[],
    };
    let s = GuestPtr::<UnicodeString>::new(out);
    let cur = s.read();
    let bytes = 2 * units.len();
    if bytes + 2 > usize::from(cur.maximum_length) || cur.buffer.addr() == 0 {
        s.write(UnicodeString { length: bytes.min(0xFFFE) as u16, ..cur });
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    let buf = GuestPtr::<u16>::new(cur.buffer.addr());
    GuestSlice::new(buf, units.len()).copy_from(units);
    buf.add(units.len()).write(0);
    s.write(UnicodeString { length: bytes as u16, ..cur });
    NtStatus::SUCCESS.to_raw()
}

/// Longest search path string the loader takes, without its NUL.
const MAX_SEARCH_PATH: usize = 32766;

/// The search path string `LdrLoadDll` passes for a load without one,
/// NUL-terminated (see the module documentation); `Ok(None)` for none.
fn search_path() -> Result<Option<Scratch>, NtStatus> {
    // What comes before the variable's directories, and the separators
    // that keep those behind System32.
    let (head, separators) = match snapshot()? {
        Seen::Dir(d) => (absolute(d)?, 2),
        Seen::Empty => (None, 1),
        Seen::Default => (current_directory()?, 1),
    };
    let head = head.as_deref().unwrap_or(&[]);
    let list = crate::env::query(&PATH)?;
    let room = MAX_SEARCH_PATH.saturating_sub(head.len() + separators);
    let list = rtl::path::list_within(list.as_deref().unwrap_or(&[]), room);
    if head.is_empty() && list.is_empty() {
        return Ok(None);
    }
    let end = head.len() + separators;
    let mut out = path::scratch(end + list.len() + 1).ok_or(NtStatus::NO_MEMORY)?;
    out[..head.len()].copy_from_slice(head);
    out[head.len()..end].fill(b';' as u16);
    out[end..end + list.len()].copy_from_slice(list);
    Ok(Some(out))
}

/// `PATH`.
const PATH: [u16; 4] = [b'P' as u16, b'A' as u16, b'T' as u16, b'H' as u16];

/// The DLL directory made absolute, or `None` for one that has no full
/// path.
fn absolute(mut dir: Scratch) -> Result<Option<Scratch>, NtStatus> {
    dir.push(0);
    let src = dir.as_ptr() as u64;
    let need = path::RtlGetFullPathName_U(nt_types::narrow(src), 0, 0, 0);
    if need == 0 {
        return Ok(None);
    }
    let mut full = path::scratch(need as usize / 2 + 1).ok_or(NtStatus::NO_MEMORY)?;
    let len = path::RtlGetFullPathName_U(
        nt_types::narrow(src),
        2 * full.len() as u32,
        nt_types::narrow(full.as_mut_ptr() as u64),
        0,
    );
    if len == 0 || len as usize >= 2 * full.len() {
        return Ok(None);
    }
    full.truncate(len as usize / 2);
    Ok(Some(full))
}

/// `;<current directory>`: the current directory after System32 (D912).
fn current_directory() -> Result<Option<Scratch>, NtStatus> {
    let need = path::RtlGetCurrentDirectory_U(0, 0) as usize;
    // One more unit for the leading `;`, and room for a racing change.
    let mut s = path::scratch(need / 2 + 64).ok_or(NtStatus::NO_MEMORY)?;
    let cap = 2 * (s.len() - 1) as u32;
    let len = path::RtlGetCurrentDirectory_U(cap, nt_types::narrow(s.as_mut_ptr() as u64 + 2)) as usize;
    if len == 0 || len >= cap as usize {
        return Ok(None);
    }
    s[0] = b';' as u16;
    s.truncate(len / 2 + 1);
    Ok(Some(s))
}

/// Where a load without a search path looks between the application
/// directory and System32, and whether the current directory comes after the
/// Windows directory.
pub(crate) fn standard_dirs() -> Result<(Option<Scratch>, bool), NtStatus> {
    Ok(match snapshot()? {
        Seen::Dir(d) => (absolute(d)?, false),
        Seen::Empty => (None, false),
        Seen::Default => (None, true),
    })
}

// ------------------------------------------------------------ user directories

/// `LOAD_LIBRARY_SEARCH_*`, and `LOAD_WITH_ALTERED_SEARCH_PATH`.
pub(crate) mod search {
    pub const ALTERED: u32 = 0x8;
    pub const DLL_LOAD_DIR: u32 = 0x100;
    pub const APPLICATION_DIR: u32 = 0x200;
    pub const USER_DIRS: u32 = 0x400;
    pub const SYSTEM32: u32 = 0x800;
    /// The three above (Learn).
    pub const DEFAULT_DIRS: u32 = 0x1000;
    pub const ANY: u32 = DLL_LOAD_DIR | APPLICATION_DIR | USER_DIRS | SYSTEM32 | DEFAULT_DIRS;
}

/// The directories added, NUL-terminated; the list's cookies are the
/// program's.
static USER_DIRS: SharedList<Scratch> = SharedList::new();

/// The flags of a load that names no directories; 0 is the standard order.
static DEFAULT_FLAGS: AtomicU32 = AtomicU32::new(0);

/// `NTSTATUS LdrAddDllDirectory(PCUNICODE_STRING NewDirectory,
/// PDLL_DIRECTORY_COOKIE Cookie)`: a path that is not absolute is
/// `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrAddDllDirectory(dir: Ptr, cookie: Ptr) -> u32 {
    let Some(mut copy) = path::copy_string(GuestPtr::<UnicodeString>::new(wide(dir)).read()) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    copy.push(0);
    // UNC, drive-absolute, rooted, local device.
    if !matches!(path::RtlDetermineDosPathNameType_U(narrow(copy.as_ptr() as u64)), 1 | 2 | 4 | 6) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    match USER_DIRS.add(copy) {
        Some(c) => {
            write_ptr(wide(cookie), c);
            NtStatus::SUCCESS.to_raw()
        }
        None => NtStatus::NO_MEMORY.to_raw(),
    }
}

/// `NTSTATUS LdrRemoveDllDirectory(DLL_DIRECTORY_COOKIE Cookie)`: a cookie
/// that is not in use is `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrRemoveDllDirectory(cookie: Ptr) -> u32 {
    match USER_DIRS.take(|c, _| c == wide(cookie)) {
        Some(_) => NtStatus::SUCCESS.to_raw(),
        None => NtStatus::INVALID_PARAMETER.to_raw(),
    }
}

/// `NTSTATUS LdrSetDefaultDllDirectories(ULONG DirectoryFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrSetDefaultDllDirectories(flags: u32) -> u32 {
    if flags == 0 || flags & !(search::ANY & !search::DLL_LOAD_DIR) != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    DEFAULT_FLAGS.store(flags, Ordering::Relaxed);
    NtStatus::SUCCESS.to_raw()
}

/// The search flags a load with `flags` has: its own, or the default ones.
pub(crate) fn effective(flags: u32) -> u32 {
    if flags & search::ANY != 0 { flags } else { flags | DEFAULT_FLAGS.load(Ordering::Relaxed) }
}

/// Call `each` with every directory of `LOAD_LIBRARY_SEARCH_USER_DIRS` until
/// it has an answer: "directories added using the AddDllDirectory or the
/// SetDllDirectory function are searched" (Learn).
pub(crate) fn user_dirs<R>(mut each: impl FnMut(&[u16]) -> Result<Option<R>, NtStatus>) -> Result<Option<R>, NtStatus> {
    let mut at = 0;
    loop {
        // The copy is made in memory taken before the lock is.
        let mut copy = path::scratch(260).ok_or(NtStatus::NO_MEMORY)?;
        let next = loop {
            let fits = USER_DIRS.after(at, |dir| {
                let n = dir.len() - 1;
                if n <= copy.len() {
                    copy[..n].copy_from_slice(&dir[..n]);
                }
                n
            });
            match fits {
                Some((_, n)) if n > copy.len() => copy = path::scratch(n).ok_or(NtStatus::NO_MEMORY)?,
                other => break other,
            }
        };
        let Some((cookie, n)) = next else { break };
        if let Some(r) = each(&copy[..n])? {
            return Ok(Some(r));
        }
        at = cookie;
    }
    match standard_dirs()?.0 {
        Some(dir) => each(&dir),
        None => Ok(None),
    }
}

/// `LdrLoadDll`: the search flags are resolved here, and a name without a
/// path is tried in the user directories they ask for (D179, D908).
pub(crate) fn load(dll_path: u64, characteristics: u64, name: u64, handle: u64) -> u32 {
    // An odd DllPath is search flags (LdrLoadDll's own form of them).
    let given = if dll_path & 1 != 0 { dll_path as u32 & !1 } else { 0 };
    let flags = if given == 0 && dll_path <= 1 { effective(0) } else { given };
    let raw = |dll_path: u64, name: u64| call(Sysno::LdrLoadDll, &[dll_path, characteristics, name, handle]);
    // A load by the standard order.
    let standard = |name: u64| match search_path() {
        Ok(Some(dirs)) => raw(dirs.as_ptr() as u64, name),
        Ok(None) => raw(0, name),
        Err(s) => s.to_raw(),
    };
    if flags & (search::USER_DIRS | search::DEFAULT_DIRS) != 0 {
        // What the DLL itself needs is found by the standard order.
        match in_user_dirs(name, |full| {
            let mut full = UnicodeString::terminated(BuffPtr::of(full), full.len() - 1);
            NtStatus(standard(addr_of(&mut full)))
        }) {
            Ok(false) => {}
            Ok(true) => return NtStatus::SUCCESS.to_raw(),
            Err(s) => return s.to_raw(),
        }
    }
    if flags != 0 {
        return raw(u64::from(flags) | 1, name);
    }
    if dll_path != 0 { raw(dll_path, name) } else { standard(name) }
}

/// `load` the bare DLL name `name` from the user directories: whether one had
/// it. A failure other than not found ends the search.
fn in_user_dirs(name: u64, load: impl Fn(&[u16]) -> NtStatus) -> Result<bool, NtStatus> {
    let name = path::copy_string(GuestPtr::<UnicodeString>::new(name).read()).ok_or(NtStatus::NO_MEMORY)?;
    if name.is_empty() || !rtl::path::is_bare_name(name.iter().copied()) {
        return Ok(false);
    }
    let extension: &str = if name.contains(&u16::from(b'.')) { "" } else { ".dll" };
    let found = user_dirs(|dir| {
        let separator = if dir.ends_with(&[u16::from(b'\\')]) { "" } else { "\\" };
        let parts = [dir.len(), separator.len(), name.len(), extension.len()];
        let mut full = path::scratch(parts.iter().sum::<usize>() + 1).ok_or(NtStatus::NO_MEMORY)?;
        let units = dir.iter().copied().chain(separator.encode_utf16());
        let units = units.chain(name.iter().copied()).chain(extension.encode_utf16());
        for (o, u) in full.iter_mut().zip(units) {
            *o = u;
        }
        match load(&full) {
            NtStatus::DLL_NOT_FOUND => Ok(None),
            s if s.is_error() => Err(s),
            _ => Ok(Some(())),
        }
    })?;
    Ok(found.is_some())
}
