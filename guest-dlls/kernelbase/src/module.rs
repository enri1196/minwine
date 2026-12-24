//! Modules: handles, `LoadLibrary`, `GetProcAddress`, file names and the
//! DLL directory functions, over the loader's `Ldr*` calls (D55).
//!
//! `LoadLibrary` never synthesizes a missing DLL and `GetProcAddress`
//! never returns a fail-closed thunk (plan M4): a program probing for an
//! optional API gets NULL and falls back.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::ptr::{self, GuestPtr, addr_of, read_u16, write_ptr, write_u16};
use guest_common::sync::SpinLock;
use nt_types::abi::{AnsiString, BuffPtr, LdrDataTableEntry, Peb, UnicodeString};

use crate::base::{self, FALSE, TRUE, Wide, bool_of, err, fail};
use crate::datafile;
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

fn exe_base() -> u64 {
    nt_types::wide(guest_common::field!(ptr::peb(), Peb.image_base_address).read())
}

/// `HMODULE GetModuleHandleW(LPCWSTR lpModuleName)`: NULL is the exe.
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleHandleW(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        return exe_base();
    }
    let mut us = base::unicode_string(name);
    let mut h = 0u64;
    let s = imports::LdrGetDllHandle(0, 0, addr_of(&mut us), addr_of(&mut h));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    h
}

/// `HMODULE GetModuleHandleA(LPCSTR lpModuleName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleHandleA(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => GetModuleHandleW(nt_types::narrow(w.ptr())),
        None => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            0
        }
    }
}

/// `GET_MODULE_HANDLE_EX_FLAG_*`.
const GMH_PIN: u32 = 1;
const GMH_UNCHANGED_REFCOUNT: u32 = 2;
const GMH_FROM_ADDRESS: u32 = 4;

/// `BOOL GetModuleHandleExW(DWORD dwFlags, LPCWSTR lpModuleName, HMODULE *phModule)`
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleHandleExW(flags: u32, name: Ptr, out: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    if out == 0 || flags & !7 != 0 || flags & GMH_PIN != 0 && flags & GMH_UNCHANGED_REFCOUNT != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    write_ptr(out, 0);
    let h = if flags & GMH_FROM_ADDRESS != 0 {
        let mut b = 0u64;
        imports::RtlPcToFileHeader(name, addr_of(&mut b));
        if b == 0 {
            return fail(err::MOD_NOT_FOUND);
        }
        b
    } else if name == 0 {
        exe_base()
    } else {
        let h = GetModuleHandleW(nt_types::narrow(name));
        if h == 0 {
            return FALSE;
        }
        h
    };
    if flags & GMH_UNCHANGED_REFCOUNT == 0 {
        let s = imports::LdrAddRefDll((flags & GMH_PIN != 0) as u32, h);
        if s != 0 {
            return bool_of(s);
        }
    }
    write_ptr(out, h);
    TRUE
}

/// `BOOL GetModuleHandleExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleHandleExA(flags: u32, name: Ptr, out: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    if flags & GMH_FROM_ADDRESS != 0 {
        return GetModuleHandleExW(flags, nt_types::narrow(name), nt_types::narrow(out));
    }
    match Wide::from_ansi(name) {
        Some(w) => GetModuleHandleExW(flags, nt_types::narrow(w.ptr()), nt_types::narrow(out)),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `LOAD_LIBRARY_*` flags.
const DONT_RESOLVE_DLL_REFERENCES: u32 = 0x1;
const AS_DATAFILE: u32 = 0x2;
const AS_IMAGE_RESOURCE: u32 = 0x20;
const AS_DATAFILE_EXCLUSIVE: u32 = 0x40;
const SEARCH_FLAGS: u32 = 0x100 | 0x200 | 0x400 | 0x800 | 0x1000;
/// `LOAD_WITH_ALTERED_SEARCH_PATH`.
const ALTERED_SEARCH_PATH: u32 = 0x8;
/// `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR`.
const SEARCH_DLL_LOAD_DIR: u32 = 0x100;

/// `SetDefaultDllDirectories`'s flags (0: the standard order).
static DEFAULT_DIRS: AtomicU32 = AtomicU32::new(0);

/// `LOAD_LIBRARY_SEARCH_USER_DIRS`: directories added by `AddDllDirectory`
/// or `SetDllDirectory`.
const SEARCH_USER_DIRS: u32 = 0x400;
/// `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`: "a combination of
/// LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, and
/// LOAD_LIBRARY_SEARCH_USER_DIRS" (LoadLibraryExW; D908).
const SEARCH_DEFAULT_DIRS: u32 = 0x1000;
/// `STATUS_BUFFER_TOO_SMALL`.
const STATUS_BUFFER_TOO_SMALL: u32 = 0xC000_0023;
/// `STATUS_DLL_NOT_FOUND`.
const STATUS_DLL_NOT_FOUND: u32 = 0xC000_0135;
/// `STATUS_NO_MEMORY`.
const STATUS_NO_MEMORY: u32 = 0xC000_0017;
/// Slots for directories added by `AddDllDirectory` (D179). A slot owns a
/// NUL-terminated UTF-16 copy, or is free. A cookie is the slot number plus
/// one.
pub(crate) const USER_DIR_SLOTS: usize = 8;
static USER_DIRS: SpinLock<[Option<HeapBlock>; USER_DIR_SLOTS]> = SpinLock::new([const { None }; USER_DIR_SLOTS]);

/// The directory of slot `slot` copied to `out` (which has room for a path):
/// its length. The copy is made under the lock: once it is let go,
/// `RemoveDllDirectory` may free the slot's.
pub(crate) fn user_dir(slot: usize, out: u64) -> Option<usize> {
    USER_DIRS.with(|dirs| {
        let dir = GuestPtr::<u16>::new(dirs[slot].as_ref()?.addr());
        let out = GuestPtr::<u16>::new(out);
        let dn = ptr::wcslen(dir.addr());
        for i in 0..dn {
            out.add(i).write(dir.add(i).read());
        }
        Some(dn)
    })
}

/// Tries the user directories for a bare name when the search asks for them
/// (`LOAD_LIBRARY_SEARCH_USER_DIRS`, or `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`
/// which includes it): those of `AddDllDirectory`, then the DLL directory
/// of `SetDllDirectory` ("directories added using the AddDllDirectory or
/// the SetDllDirectory function are searched"; their order "is
/// unspecified", D908). `Ok(Some(h))` loaded the module, `Ok(None)` means
/// no user directory holds it, and `Err(status)` is a failure other than
/// not-found. Trying user directories before the loader's own search is a
/// choice the documentation does not state (D179).
fn load_from_user_dirs(name: u64, search: u32, dont_resolve: bool) -> Result<Option<u64>, u32> {
    if search & (SEARCH_USER_DIRS | SEARCH_DEFAULT_DIRS) == 0 {
        return Ok(None);
    }
    let n = ptr::wcslen(name);
    let at = |i: usize| GuestPtr::<u16>::new(name).add(i).read();
    if (0..n).any(|i| matches!(at(i), 0x5C | 0x2F | 0x3A)) {
        return Ok(None);
    }
    let has_extension = (0..n).any(|i| at(i) == b'.' as u16);
    let Some(buf) = HeapBlock::new(2 * 32800) else {
        return Err(STATUS_NO_MEMORY);
    };
    let mut chars = if dont_resolve { 2u32 } else { 0 };
    let chars_ptr = if chars != 0 { addr_of(&mut chars) } else { 0 };
    // `buf` holds a directory of `dn` units: add the separator and the
    // name, then load it.
    let try_dir = |dn: usize| -> Result<Option<u64>, u32> {
        let out = GuestPtr::<u16>::new(buf.addr());
        let mut len = dn;
        if dn == 0 || out.add(dn - 1).read() != b'\\' as u16 {
            out.add(dn).write(b'\\' as u16);
            len += 1;
        }
        let mut put = |c: u16| {
            out.add(len).write(c);
            len += 1;
        };
        for i in 0..n {
            put(at(i));
        }
        if !has_extension {
            for c in ".dll".encode_utf16() {
                put(c);
            }
        }
        put(0);
        let mut us = base::unicode_string(buf.addr());
        let mut h = 0u64;
        match imports::LdrLoadDll(0, chars_ptr, addr_of(&mut us), addr_of(&mut h)) {
            0 => Ok(Some(h)),
            STATUS_DLL_NOT_FOUND => Ok(None),
            s => Err(s),
        }
    };
    for slot in 0..USER_DIR_SLOTS {
        // The loader is never called under the directories' lock.
        let Some(dn) = user_dir(slot, buf.addr()) else { continue };
        if let Some(h) = try_dir(dn)? {
            return Ok(Some(h));
        }
    }
    // The DLL directory, made absolute as ntdll's search makes it.
    let Some(dir) = HeapBlock::new(2 * 32768) else {
        return Err(STATUS_NO_MEMORY);
    };
    let mut us = UnicodeString { length: 0, maximum_length: 0xFFFE, buffer: BuffPtr::new(dir.addr()) };
    if imports::LdrGetDllDirectory(addr_of(&mut us)) != 0 || us.length == 0 {
        return Ok(None);
    }
    let dn = imports::RtlGetFullPathName_U(dir.addr(), 2 * 32800, buf.addr(), 0) as usize / 2;
    if dn == 0 || dn + n + 6 >= 32800 {
        return Ok(None);
    }
    try_dir(dn)
}

/// `HMODULE LoadLibraryExW(LPCWSTR lpLibFileName, HANDLE hFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64 {
    let name = nt_types::wide(name);
    let file = nt_types::wide_s(file);
    if name == 0 || file != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    // LOAD_WITH_ALTERED_SEARCH_PATH "cannot be combined with any
    // LOAD_LIBRARY_SEARCH flag"; with LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR "the
    // lpFileName parameter must specify a fully qualified path" (D445): a
    // UNC, drive-absolute or device path.
    if flags & ALTERED_SEARCH_PATH != 0 && flags & SEARCH_FLAGS != 0
        || flags & SEARCH_DLL_LOAD_DIR != 0 && !matches!(imports::RtlDetermineDosPathNameType_U(name), 1 | 2 | 6)
    {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    // A file mapped for its resources alone (D1119).
    if flags & (AS_DATAFILE | AS_IMAGE_RESOURCE | AS_DATAFILE_EXCLUSIVE) != 0 {
        let kind = datafile::Kind {
            data: flags & (AS_DATAFILE | AS_DATAFILE_EXCLUSIVE) != 0,
            exclusive: flags & AS_DATAFILE_EXCLUSIVE != 0,
            image: flags & AS_IMAGE_RESOURCE != 0,
        };
        let search = match flags & SEARCH_FLAGS {
            0 => DEFAULT_DIRS.load(Ordering::Relaxed),
            f => f,
        };
        return match datafile::load(name, kind, search) {
            Ok(h) => h,
            Err(e) => {
                base::set_error(e);
                0
            }
        };
    }
    let n = ptr::wcslen(name);
    let has_sep = (0..n).any(|i| matches!(GuestPtr::<u16>::new(name).add(i).read(), 0x5C | 0x2F));
    // A relative path with a directory part is made absolute here, as
    // Windows does; the loader only takes names and absolute paths. A
    // drive-absolute path is normalised the same way, so that `/` and
    // repeated separators (Streamline's `dir\/sl.common.dll`) reach the
    // loader as one `\` (D1016).
    let full = if has_sep && matches!(imports::RtlDetermineDosPathNameType_U(name), 2 | 5) {
        let Some(b) = HeapBlock::new(2 * 32800) else {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            return 0;
        };
        if imports::RtlGetFullPathName_U(name, 2 * 32800, b.addr(), 0) == 0 {
            base::set_error(err::MOD_NOT_FOUND);
            return 0;
        }
        Some(b)
    } else {
        None
    };
    let mut us = base::unicode_string(full.as_ref().map_or(name, |b| b.addr()));
    // LOAD_WITH_ALTERED_SEARCH_PATH with a path: the loader gets the flag,
    // and the DLL's directory takes the application directory's place for
    // its dependencies (D957). Without a path it is the standard order.
    let search = match flags & SEARCH_FLAGS {
        0 if flags & ALTERED_SEARCH_PATH != 0 && has_sep => ALTERED_SEARCH_PATH,
        0 => DEFAULT_DIRS.load(Ordering::Relaxed),
        f => f,
    };
    let path = if search != 0 { search as u64 | 1 } else { 0 };
    match load_from_user_dirs(name, search, flags & DONT_RESOLVE_DLL_REFERENCES != 0) {
        Ok(Some(h)) => return h,
        Ok(None) => {}
        Err(s) => {
            base::nt_error(s);
            return 0;
        }
    }
    let mut chars = if flags & DONT_RESOLVE_DLL_REFERENCES != 0 { 2u32 } else { 0 };
    let chars_ptr = if chars != 0 { addr_of(&mut chars) } else { 0 };
    let mut h = 0u64;
    let s = imports::LdrLoadDll(path, chars_ptr, addr_of(&mut us), addr_of(&mut h));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    h
}

/// `HMODULE LoadLibraryExA(LPCSTR lpLibFileName, HANDLE hFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryExA(name: Ptr, file: SPtr, flags: u32) -> u64 {
    let name = nt_types::wide(name);
    let file = nt_types::wide_s(file);
    match Wide::from_ansi(name) {
        Some(w) => LoadLibraryExW(nt_types::narrow(w.ptr()), nt_types::narrow(file), flags),
        None => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            0
        }
    }
}

/// `HMODULE LoadLibraryW(LPCWSTR lpLibFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryW(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    LoadLibraryExW(nt_types::narrow(name), 0, 0)
}

/// `HMODULE LoadLibraryA(LPCSTR lpLibFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryA(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    LoadLibraryExA(nt_types::narrow(name), 0, 0)
}

/// `HMODULE LoadPackagedLibrary(LPCWSTR lpwLibFileName, DWORD Reserved)`: no
/// package.
#[unsafe(no_mangle)]
pub extern "system" fn LoadPackagedLibrary(_name: Ptr, _reserved: u32) -> u64 {
    let _name = nt_types::wide(_name);
    base::set_error(err::APPMODEL_NO_PACKAGE);
    0
}

// The package identity calls (D832): a minwine process is never packaged.
// Native run 48995863837 (`package-*`): each returns
// `APPMODEL_ERROR_NO_PACKAGE` (15700), or `APPMODEL_ERROR_NO_APPLICATION`
// (15703) for the user model id, leaves the length and the buffer as they
// were and does not touch the last error; a NULL length pointer returns
// `ERROR_INVALID_PARAMETER` (observed for `GetCurrentPackageId`, inferred
// for the others).

/// `APPMODEL_ERROR_NO_APPLICATION`.
const APPMODEL_NO_APPLICATION: u32 = 15703;

/// The answer of a package query with length pointer `length`.
fn no_package(length: u64, error: u32) -> u32 {
    if length == 0 { err::INVALID_PARAMETER } else { error }
}

/// `LONG GetCurrentPackageId(UINT32 *bufferLength, BYTE *buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentPackageId(length: Ptr, _buffer: Ptr) -> u32 {
    let length = nt_types::wide(length);
    let _buffer = nt_types::wide(_buffer);
    no_package(length, err::APPMODEL_NO_PACKAGE)
}

/// `LONG GetCurrentPackageFullName(UINT32 *packageFullNameLength, PWSTR
/// packageFullName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentPackageFullName(length: Ptr, _name: Ptr) -> u32 {
    let length = nt_types::wide(length);
    let _name = nt_types::wide(_name);
    no_package(length, err::APPMODEL_NO_PACKAGE)
}

/// `LONG GetCurrentPackageFamilyName(UINT32 *packageFamilyNameLength, PWSTR
/// packageFamilyName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentPackageFamilyName(length: Ptr, _name: Ptr) -> u32 {
    let length = nt_types::wide(length);
    let _name = nt_types::wide(_name);
    no_package(length, err::APPMODEL_NO_PACKAGE)
}

/// `LONG GetCurrentApplicationUserModelId(UINT32
/// *applicationUserModelIdLength, PWSTR applicationUserModelId)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentApplicationUserModelId(length: Ptr, _id: Ptr) -> u32 {
    let length = nt_types::wide(length);
    let _id = nt_types::wide(_id);
    no_package(length, APPMODEL_NO_APPLICATION)
}

/// `LONG GetPackageFamilyName(HANDLE hProcess, UINT32
/// *packageFamilyNameLength, PWSTR packageFamilyName)`: no process minwine
/// runs is packaged. A handle that names no process is
/// `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetPackageFamilyName(process: SPtr, length: Ptr, _name: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let length = nt_types::wide(length);
    let _name = nt_types::wide(_name);
    let saved = guest_common::ptr::last_error();
    if process != u64::MAX && crate::create::GetProcessId(nt_types::narrow(process)) == 0 {
        let e = guest_common::ptr::last_error();
        base::set_error(saved);
        return e;
    }
    no_package(length, err::APPMODEL_NO_PACKAGE)
}

/// `BOOL FreeLibrary(HMODULE hLibModule)`: a data file's or an image
/// resource's handle is unmapped (D1119).
#[unsafe(no_mangle)]
pub extern "system" fn FreeLibrary(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    if h == 0 {
        return fail(err::INVALID_HANDLE);
    }
    bool_of(if h & datafile::TAGS != 0 { datafile::free(h) } else { imports::LdrUnloadDll(h) })
}

/// `void FreeLibraryAndExitThread(HMODULE hLibModule, DWORD dwExitCode)`
#[unsafe(no_mangle)]
pub extern "system" fn FreeLibraryAndExitThread(h: Ptr, code: u32) -> ! {
    let h = nt_types::wide(h);
    FreeLibrary(nt_types::narrow(h));
    crate::thread::exit_thread(code)
}

/// `FARPROC GetProcAddress(HMODULE hModule, LPCSTR lpProcName)`: by name, or
/// by ordinal when the high bits are 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcAddress(module: Ptr, name: Ptr) -> u64 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    let module = if module == 0 { exe_base() } else { module };
    let mut addr = 0u64;
    let s = if name >> 16 == 0 {
        imports::LdrGetProcedureAddress(module, 0, name as u32, addr_of(&mut addr))
    } else {
        // An ANSI_STRING.
        let n = ptr::strlen(name).min(0xFFFE) as u16;
        let mut a = AnsiString { length: n, maximum_length: n + 1, buffer: BuffPtr::new(name) };
        imports::LdrGetProcedureAddress(module, addr_of(&mut a), 0, addr_of(&mut addr))
    };
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    addr
}

/// The LDR entry of the module at `base` (NULL: the exe).
fn entry_of(module: u64) -> Option<GuestPtr<LdrDataTableEntry>> {
    let base = if module == 0 { exe_base() } else { module };
    let mut e = 0u64;
    if imports::LdrFindEntryForAddress(base, addr_of(&mut e)) != 0 {
        return None;
    }
    let e = GuestPtr::<LdrDataTableEntry>::new(e);
    (guest_common::field!(e, LdrDataTableEntry.dll_base).read() == nt_types::narrow(base)).then_some(e)
}

/// `DWORD GetModuleFileNameW(HMODULE hModule, LPWSTR lpFilename, DWORD nSize)`: a cut
/// name returns `nSize` with `ERROR_INSUFFICIENT_BUFFER`.
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleFileNameW(module: Ptr, out: Ptr, size: u32) -> u32 {
    let module = nt_types::wide(module);
    let out = nt_types::wide(out);
    let Some(e) = entry_of(module) else {
        base::set_error(err::MOD_NOT_FOUND);
        return 0;
    };
    let name = guest_common::field!(e, LdrDataTableEntry.full_dll_name).read();
    let (len, buf) = (u32::from(name.length) / 2, name.buffer.addr());
    if size == 0 {
        base::set_error(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    if len < size {
        ptr::copy(out, buf, 2 * len as u64);
        GuestPtr::<u16>::new(out).add(len as usize).write(0);
        base::set_error(err::SUCCESS);
        return len;
    }
    ptr::copy(out, buf, 2 * (size as u64 - 1));
    GuestPtr::<u16>::new(out).add(size as usize - 1).write(0);
    base::set_error(err::INSUFFICIENT_BUFFER);
    size
}

/// `DWORD GetModuleFileNameA(HMODULE hModule, LPSTR lpFilename, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleFileNameA(module: Ptr, out: Ptr, size: u32) -> u32 {
    let module = nt_types::wide(module);
    let out = nt_types::wide(out);
    let Some(w) = HeapBlock::new(2 * 1024) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = GetModuleFileNameW(nt_types::narrow(module), nt_types::narrow(w.addr()), 1024);
    if n == 0 {
        return 0;
    }
    if size == 0 {
        base::set_error(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    if n < size {
        base::to_ansi(w.addr(), n as usize, out, size as usize);
        return n;
    }
    base::to_ansi(w.addr(), size as usize - 1, out, size as usize);
    base::set_error(err::INSUFFICIENT_BUFFER);
    size
}

/// `BOOL DisableThreadLibraryCalls(HMODULE hLibModule)`
#[unsafe(no_mangle)]
pub extern "system" fn DisableThreadLibraryCalls(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    bool_of(imports::LdrDisableThreadCalloutsForDll(h))
}

/// `BOOL SetDefaultDllDirectories(DWORD DirectoryFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDefaultDllDirectories(flags: u32) -> u32 {
    if flags == 0 || flags & !(0x200 | 0x400 | 0x800 | 0x1000) != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    DEFAULT_DIRS.store(flags, Ordering::Relaxed);
    TRUE
}

/// `DLL_DIRECTORY_COOKIE AddDllDirectory(PCWSTR NewDirectory)`. A path that is
/// not absolute is `ERROR_INVALID_PARAMETER`, as on Windows. An absolute path
/// is copied into one of eight slots; a full table fails with
/// `ERROR_NOT_ENOUGH_MEMORY`, which the documentation does not name (D179).
#[unsafe(no_mangle)]
pub extern "system" fn AddDllDirectory(dir: Ptr) -> u64 {
    let dir = nt_types::wide(dir);
    // RtlPathTypeUncAbsolute, DriveAbsolute, Rooted, LocalDevice.
    let absolute = dir != 0 && matches!(imports::RtlDetermineDosPathNameType_U(dir), 1 | 2 | 4 | 6);
    if !absolute {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let n = ptr::wcslen(dir);
    let Some(copy) = HeapBlock::new(2 * (n as u64 + 1)) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    for i in 0..=n {
        GuestPtr::<u16>::new(copy.addr()).add(i).write(GuestPtr::<u16>::new(dir).add(i).read());
    }
    // The slot's until RemoveDllDirectory; dropped when every slot is
    // taken.
    let added = USER_DIRS.with(|dirs| {
        let slot = dirs.iter().position(Option::is_none)?;
        dirs[slot] = Some(copy);
        Some(slot)
    });
    match added {
        Some(slot) => slot as u64 + 1,
        None => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            0
        }
    }
}

/// `BOOL RemoveDllDirectory(DLL_DIRECTORY_COOKIE Cookie)`. A cookie that is not
/// a live slot is `ERROR_INVALID_PARAMETER` (D179).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDllDirectory(cookie: Ptr) -> u32 {
    let cookie = nt_types::wide(cookie);
    let slot = match usize::try_from(cookie).ok().and_then(|c| c.checked_sub(1)) {
        Some(s) if s < USER_DIR_SLOTS => s,
        _ => return fail(err::INVALID_PARAMETER),
    };
    // The slot's copy of the directory, freed once the lock is let go.
    let Some(copy) = USER_DIRS.with(|dirs| dirs[slot].take()) else {
        return fail(err::INVALID_PARAMETER);
    };
    drop(copy);
    TRUE
}

/// `BOOL SetDllDirectoryW(LPCWSTR lpPathName)` (D908, D912): ntdll's
/// `LdrSetDllDirectory` keeps the directory, which every later load without
/// `LOAD_LIBRARY_SEARCH_*` flags searches after the application directory,
/// the current directory then left out. NULL restores the default order
/// (the current directory in it); "" sets no directory and leaves the
/// current directory out (native run 49848658812). The string is kept as
/// given; it is made absolute at each load.
#[unsafe(no_mangle)]
pub extern "system" fn SetDllDirectoryW(path: Ptr) -> u32 {
    let path = nt_types::wide(path);
    if path == 0 {
        return bool_of(imports::LdrSetDllDirectory(0));
    }
    if read_u16(path) == 0 {
        let mut empty = UnicodeString { length: 0, maximum_length: 2, buffer: BuffPtr::new(path) };
        return bool_of(imports::LdrSetDllDirectory(addr_of(&mut empty)));
    }
    // A UNICODE_STRING's limit (RtlInitUnicodeStringEx's NAME_TOO_LONG).
    if ptr::wcslen(path) > 0x7FFE {
        return fail(err::FILENAME_EXCED_RANGE);
    }
    let mut us = base::unicode_string(path);
    bool_of(imports::LdrSetDllDirectory(addr_of(&mut us)))
}

/// `BOOL SetDllDirectoryA(LPCSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDllDirectoryA(path: Ptr) -> u32 {
    let path = nt_types::wide(path);
    if path == 0 {
        return SetDllDirectoryW(0);
    }
    match Wide::from_ansi(path) {
        Some(w) => SetDllDirectoryW(nt_types::narrow(w.ptr())),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// The DLL directory into the UTF-16 buffer `buffer` of `size` units
/// (`LdrGetDllDirectory`): `Ok(length)` without the NUL, or `Err(needed)`
/// with it when it does not fit, an empty string then stored when the
/// buffer has room for one unit; `Err(0)` for another failure, the error
/// set.
pub(crate) fn dll_directory(size: u32, buffer: u64) -> Result<u32, u32> {
    let max = if buffer == 0 { 0 } else { (u64::from(size) * 2).min(0xFFFE) as u16 };
    let mut us = UnicodeString { length: 0, maximum_length: max, buffer: BuffPtr::new(buffer) };
    match imports::LdrGetDllDirectory(addr_of(&mut us)) {
        0 => Ok(u32::from(us.length) / 2),
        STATUS_BUFFER_TOO_SMALL => {
            if size > 0 && buffer != 0 {
                write_u16(buffer, 0);
            }
            Err(u32::from(us.length) / 2 + 1)
        }
        s => {
            base::nt_error(s);
            Err(0)
        }
    }
}

/// `DWORD GetDllDirectoryW(DWORD nBufferLength, LPWSTR lpBuffer)`: the
/// length copied without the NUL, or the size needed with it when the
/// buffer is too small (documented). Native run 49848658812: the last
/// error is 0 on every one of these returns, and with none set a NULL
/// buffer answers 1 (D912). An empty string is stored when the buffer is
/// too small but has room for one unit (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetDllDirectoryW(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    match dll_directory(size, buffer) {
        Err(0) => 0,
        Ok(n) | Err(n) => {
            base::set_error(err::SUCCESS);
            n
        }
    }
}

/// `DWORD GetDllDirectoryA(DWORD nBufferLength, LPSTR lpBuffer)`: as
/// [`GetDllDirectoryW`], in bytes of the ANSI code page, but the last error
/// is left as it was (native run 49848658812, D912).
#[unsafe(no_mangle)]
pub extern "system" fn GetDllDirectoryA(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    let Some(w) = HeapBlock::new(2 * 32768) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = match dll_directory(32768, w.addr()) {
        Ok(n) => n,
        Err(n) => return n,
    };
    // None set: an empty string, or the one unit it needs (as the W call).
    if n == 0 {
        if size > 0 && buffer != 0 {
            ptr::write_u8(buffer, 0);
            return 0;
        }
        return 1;
    }
    let r = base::to_ansi(w.addr(), n as usize, buffer, size as usize) as u32;
    if r > size && size > 0 && buffer != 0 {
        ptr::write_u8(buffer, 0);
    }
    r
}

// ------------------------------------------------------------ delay loads

/// `PVOID ResolveDelayLoadedAPI(PVOID ParentModuleBase,
/// PCIMAGE_DELAYLOAD_DESCRIPTOR DelayloadDescriptor,
/// PDELAYLOAD_FAILURE_DLL_CALLBACK FailureDllHook,
/// PDELAYLOAD_FAILURE_SYSTEM_ROUTINE FailureSystemHook,
/// PIMAGE_THUNK_DATA ThunkAddress, ULONG Flags)`: ntdll's
/// `LdrResolveDelayLoadedAPI` (M9 Task 41, D667 item 4; kernel32's export
/// forwards there). The last error is left alone (native run r1: `e=0`).
#[unsafe(no_mangle)]
pub extern "system" fn ResolveDelayLoadedAPI(
    base: Ptr,
    descriptor: Ptr,
    dll_hook: Ptr,
    sys_hook: Ptr,
    thunk: Ptr,
    flags: u32,
) -> u64 {
    let base = nt_types::wide(base);
    let descriptor = nt_types::wide(descriptor);
    let dll_hook = nt_types::wide(dll_hook);
    let sys_hook = nt_types::wide(sys_hook);
    let thunk = nt_types::wide(thunk);
    imports::LdrResolveDelayLoadedAPI(base, descriptor, dll_hook, sys_hook, thunk, flags)
}

/// `NTSTATUS ResolveDelayLoadsFromDll(PVOID ParentBase, LPCSTR TargetDllName,
/// ULONG Flags)`: ntdll's `LdrResolveDelayLoadsFromDll` (D667 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn ResolveDelayLoadsFromDll(base: Ptr, name: Ptr, flags: u32) -> u32 {
    let base = nt_types::wide(base);
    let name = nt_types::wide(name);
    imports::LdrResolveDelayLoadsFromDll(base, name, flags)
}
