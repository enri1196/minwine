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
use nt_types::{NtStatus, Sysno};

use guest_common::handle::HModule;
use guest_common::sync::SpinLock;
use rtl::path::PathType;

use crate::env;
use crate::path::{self, FullPath};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::shared_list::SharedList;
use crate::strings::set;
use crate::stubs::{Slot, call};
use crate::text::{self, Text, copied, counted, gathered};

guest_common::handle_types! {
    /// A `DLL_DIRECTORY_COOKIE`: a directory that `LdrAddDllDirectory` added.
    DirectoryCookie;
}

/// The DLL directory's state.
enum State {
    /// Never set, or set to NULL: the standard order, the current
    /// directory in it.
    Default,
    /// Set to "": the standard order without the current directory.
    Empty,
    /// Set to a directory (no NUL), kept as given.
    Dir(Text),
}

static DLL_DIRECTORY: SpinLock<State> = SpinLock::new(State::Default);

/// A copy of the state.
fn snapshot() -> Result<State, NtStatus> {
    let mut without = None;
    let dir = gathered(|room| {
        let state = DLL_DIRECTORY.lock();
        let (n, other) = match &*state {
            State::Default => (0, Some(State::Default)),
            State::Empty => (0, Some(State::Empty)),
            State::Dir(dir) => (text::fit_own(dir, room), None),
        };
        without = other;
        n
    })?;
    Ok(without.unwrap_or(State::Dir(dir)))
}

/// `NTSTATUS LdrSetDllDirectory(PCUNICODE_STRING DllDirectory)`: replaces
/// the directory. NULL restores the default order; an empty string
/// (`Length` 0) sets none and takes the current directory out of the
/// order (D912; how kernelbase hands "" over is inferred). One with a `;` in it
/// is `STATUS_INVALID_PARAMETER` (native run 52296322397).
#[unsafe(no_mangle)]
pub extern "system" fn LdrSetDllDirectory(dir: GuestPtr<UnicodeString>) -> NtStatus {
    let new = if dir.is_null() {
        State::Default
    } else {
        let units = counted(dir.read());
        if units.is_empty() || units.is_null() {
            State::Empty
        } else {
            match copied(units) {
                Ok(text) if text.contains(&SEMICOLON) => return NtStatus::INVALID_PARAMETER,
                Ok(text) => State::Dir(text),
                Err(s) => return s,
            }
        }
    };
    // The old copy is freed after the lock is let go.
    let old = DLL_DIRECTORY.with(|d| core::mem::replace(d, new));
    drop(old);
    NtStatus::SUCCESS
}

/// `NTSTATUS LdrGetDllDirectory(PUNICODE_STRING DllDirectory)`: the
/// directory into the caller's buffer with a NUL, `Length` its bytes
/// without the NUL; with no room for both, `STATUS_BUFFER_TOO_SMALL` and
/// `Length` still the bytes it needs without the NUL (D908, inferred). No
/// directory is an empty string.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllDirectory(out: GuestPtr<UnicodeString>) -> NtStatus {
    let dir = match snapshot() {
        Ok(State::Dir(dir)) => Ok(dir),
        Ok(State::Default | State::Empty) => text::with_room(0),
        Err(s) => Err(s),
    };
    let give = |dir: &mut Text| {
        let to = out.read();
        let bytes = 2 * dir.len();
        let fits = bytes + 2 <= usize::from(to.maximum_length) && !to.buffer.is_null();
        if fits {
            let buffer = GuestPtr::from(to.buffer);
            GuestSlice::new(buffer, dir.len()).copy_from(dir);
            buffer.add(dir.len()).write(0);
        }
        set(out, UnicodeString { length: bytes.min(0xFFFE) as u16, ..to });
        if fits { NtStatus::SUCCESS } else { NtStatus::BUFFER_TOO_SMALL }
    };
    dir.map_or_else(|s| s, |dir| ptr::keeping(dir, give).1)
}

/// Longest search path string the loader takes, without its NUL.
const MAX_SEARCH_PATH: usize = 32766;

const SEMICOLON: u16 = b';' as u16;

/// The search path string `LdrLoadDll` passes for a load without one,
/// NUL-terminated (see the module documentation); `Ok(None)` for none.
fn search_path() -> Result<Option<Text>, NtStatus> {
    // What comes before the variable's directories, and the separators
    // that keep those behind System32.
    let (head, separators): (_, &[u16]) = match snapshot()? {
        State::Dir(dir) => (absolute(&dir), &[SEMICOLON; 2]),
        State::Empty => (None, &[SEMICOLON]),
        // `;<current directory>`: the current directory after System32 (D912).
        State::Default => {
            let current = path::directory_name()?;
            (if current.is_empty() { None } else { Some(text::joined([&[SEMICOLON], &current])?) }, &[SEMICOLON])
        }
    };
    let head = head.as_deref().unwrap_or(&[]);
    let list = env::query(&PATH)?;
    let room = MAX_SEARCH_PATH.saturating_sub(head.len() + separators.len());
    let list = rtl::path::list_within(list.as_deref().unwrap_or(&[]), room);
    if head.is_empty() && list.is_empty() {
        return Ok(None);
    }
    text::joined([head, separators, list, &[0]]).map(Some)
}

/// `PATH`.
const PATH: [u16; 4] = [b'P' as u16, b'A' as u16, b'T' as u16, b'H' as u16];

/// The DLL directory made absolute, or `None` for one that has no full
/// path.
fn absolute(dir: &[u16]) -> Option<Text> {
    let end = dir.iter().position(|&u| u == 0).unwrap_or(dir.len());
    FullPath::new(&dir[..end]).ok().map(|path| path.text)
}

/// Where a load without a search path looks between the application
/// directory and System32, and whether the current directory comes after the
/// Windows directory.
pub(crate) fn standard_dirs() -> Result<(Option<Text>, bool), NtStatus> {
    Ok(match snapshot()? {
        State::Dir(dir) => (absolute(&dir), false),
        State::Empty => (None, false),
        State::Default => (None, true),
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

/// The directories added; the list's cookies are the program's.
static USER_DIRS: SharedList<Text> = SharedList::new();

/// The flags of a load that names no directories; 0 is the standard order.
static DEFAULT_FLAGS: AtomicU32 = AtomicU32::new(0);

/// `NTSTATUS LdrAddDllDirectory(PCUNICODE_STRING NewDirectory,
/// PDLL_DIRECTORY_COOKIE Cookie)`: a path that is not absolute is
/// `STATUS_INVALID_PARAMETER`; one of the current drive, and a directory that is
/// not there, `STATUS_OBJECT_NAME_NOT_FOUND` (native run 52296322397).
#[unsafe(no_mangle)]
pub extern "system" fn LdrAddDllDirectory(dir: GuestPtr<UnicodeString>, cookie: GuestPtr<DirectoryCookie>) -> NtStatus {
    let dir = match copied(counted(dir.read())) {
        Ok(dir) => dir,
        Err(s) => return s,
    };
    match rtl::path::path_type(&dir) {
        PathType::UncAbsolute | PathType::DriveAbsolute | PathType::LocalDevice => {
            if let Err(s) = path::is_there(&dir) {
                return s;
            }
        }
        PathType::Rooted => return NtStatus::OBJECT_NAME_NOT_FOUND,
        _ => return NtStatus::INVALID_PARAMETER,
    }
    let Some(added) = USER_DIRS.add(dir) else { return NtStatus::NO_MEMORY };
    let remove = || drop(USER_DIRS.take(|c, _| c == added));
    ptr::give(cookie, DirectoryCookie::from_wide(added), remove);
    NtStatus::SUCCESS
}

/// `NTSTATUS LdrRemoveDllDirectory(DLL_DIRECTORY_COOKIE Cookie)`: a cookie
/// that is not in use is `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrRemoveDllDirectory(cookie: DirectoryCookie) -> NtStatus {
    match USER_DIRS.take(|c, _| DirectoryCookie::from_wide(c) == cookie) {
        Some(_) => NtStatus::SUCCESS,
        None => NtStatus::INVALID_PARAMETER,
    }
}

/// `NTSTATUS LdrSetDefaultDllDirectories(ULONG DirectoryFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrSetDefaultDllDirectories(flags: u32) -> NtStatus {
    if flags == 0 || flags & !(search::ANY & !search::DLL_LOAD_DIR) != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    DEFAULT_FLAGS.store(flags, Ordering::Relaxed);
    NtStatus::SUCCESS
}

/// The search flags a load with `flags` has: its own, or the default ones.
pub(crate) fn effective(flags: u32) -> u32 {
    if flags & search::ANY != 0 { flags } else { flags | DEFAULT_FLAGS.load(Ordering::Relaxed) }
}

/// Call `each` with every directory of `LOAD_LIBRARY_SEARCH_USER_DIRS` until
/// it has an answer: "directories added using the AddDllDirectory or the
/// SetDllDirectory function are searched" (Learn).
pub(crate) fn user_dirs<R>(mut each: impl FnMut(&[u16]) -> Result<Option<R>, NtStatus>) -> Result<Option<R>, NtStatus> {
    let mut at = Some(0);
    while let Some(last) = at {
        at = None;
        let dir = gathered(|room| {
            let next = USER_DIRS.after(last, |dir| text::fit_own(dir, room));
            at = next.map(|(cookie, _)| cookie);
            next.map_or(0, |(_, n)| n)
        })?;
        if at.is_some()
            && let Some(r) = each(&dir)?
        {
            return Ok(Some(r));
        }
    }
    match standard_dirs()?.0 {
        Some(dir) => each(&dir),
        None => Ok(None),
    }
}

/// `LdrLoadDll`: the search flags are resolved here, and a name without a
/// path is tried in the user directories they ask for (D179, D908).
pub(crate) fn load(
    dll_path: GuestPtr<u16>,
    characteristics: GuestPtr<u32>,
    name: GuestPtr<UnicodeString>,
    handle: GuestPtr<HModule>,
) -> NtStatus {
    // An odd DllPath is search flags (LdrLoadDll's own form of them).
    let number = dll_path.addr(); // raw-address: as above
    let given = if number & 1 != 0 { number as u32 & !1 } else { 0 };
    let flags = if given == 0 && number <= 1 { effective(0) } else { given };
    let raw = |dll_path: u64, name: GuestPtr<UnicodeString>| {
        call(Sysno::LdrLoadDll, &[dll_path, characteristics.slot(), name.slot(), handle.slot()])
    };
    // A load by the standard order.
    let standard = |name: GuestPtr<UnicodeString>| match search_path() {
        Ok(Some(dirs)) => raw(ptr::start_of(&dirs).slot(), name),
        Ok(None) => raw(0, name),
        Err(s) => s,
    };
    if flags & (search::USER_DIRS | search::DEFAULT_DIRS) != 0 {
        // What the DLL itself needs is found by the standard order.
        match in_user_dirs(name, |full| {
            let mut full = UnicodeString::terminated(BuffPtr::of(full), full.len() - 1);
            standard(GuestPtr::of(&mut full))
        }) {
            Ok(false) => {}
            Ok(true) => return NtStatus::SUCCESS,
            Err(s) => return s,
        }
    }
    if flags != 0 {
        return raw(u64::from(flags) | 1, name);
    }
    if number != 0 { raw(number, name) } else { standard(name) }
}

/// `load` the bare DLL name `name`, which it gets NUL-terminated, from the user
/// directories: whether one had it. A failure other than not found ends the
/// search.
fn in_user_dirs(name: GuestPtr<UnicodeString>, load: impl Fn(&[u16]) -> NtStatus) -> Result<bool, NtStatus> {
    let name = copied(counted(name.read()))?;
    if name.is_empty() || !rtl::path::is_bare_name(name.iter().copied()) {
        return Ok(false);
    }
    let extension: &str = if name.contains(&u16::from(b'.')) { "" } else { ".dll" };
    let found = user_dirs(|dir| {
        let separator = if dir.ends_with(&[u16::from(b'\\')]) { "" } else { "\\" };
        let units = dir.iter().copied().chain(separator.encode_utf16());
        let units = units.chain(name.iter().copied()).chain(extension.encode_utf16()).chain([0]);
        match load(&text::collected(units)?) {
            NtStatus::DLL_NOT_FOUND => Ok(None),
            s if s.is_error() => Err(s),
            _ => Ok(Some(())),
        }
    })?;
    Ok(found.is_some())
}
