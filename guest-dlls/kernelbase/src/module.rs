//! Modules: handles, `LoadLibrary`, `GetProcAddress`, file names and the
//! DLL directory functions, over the loader's `Ldr*` calls (D55).
//!
//! `LoadLibrary` never synthesizes a missing DLL and `GetProcAddress`
//! never returns a fail-closed thunk (plan M4): a program probing for an
//! optional API gets NULL and falls back.
//!
//! None of the functions that only ask takes the loader's lock: a `DllMain` may wait for
//! a thread that calls them (part `F-lock` of `m11_kernelbase_modules.c`).

use guest_common::field;
use nt_types::abi::{AnsiString, BuffPtr, Peb, UnicodeString};
use nt_types::{NtStatus, wide};

use crate::answer::*;
use crate::create::basic;
use crate::datafile;
use crate::fileops::{attributes, full_path};
use crate::handle::{HModule, Handle};
use crate::nt::{self, imports as ntdll};
use crate::psapi::{self, Name};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::*;

/// The program's own module.
pub(crate) fn exe() -> HModule {
    HModule::from_wide(wide(field!(ptr::peb(), Peb.image_base_address).read()))
}

/// No function takes a module's name of 32,766 units or more (run B28).
fn not_too_long(name: &Text) -> R<()> {
    if name.units().len() < 32_766 { Ok(()) } else { Err(FILENAME_EXCED_RANGE) }
}

/// A module's name: one in ANSI that is too long only as a UTF-16 string is
/// `ERROR_INVALID_PARAMETER` (run B29).
fn name_at<T: Char>(name: GuestPtr<T>) -> R<Text> {
    let ansi = size_of::<T>() == 1;
    if ansi && (32_767..65_535).contains(&T::length(name)) {
        return Err(Win32::INVALID_PARAMETER);
    }
    Text::new(name)
}

/// The loaded module `name`.
fn by_name(name: &Text) -> R<HModule> {
    not_too_long(name)?;
    let mut name = nt::string(name.units()).map_err(of_status)?;
    let mut module = HModule::NULL;
    let (name, at) = (GuestPtr::of(&mut name), GuestPtr::of(&mut module));
    check(ntdll::LdrGetDllHandle(GuestPtr::null(), GuestPtr::null(), name, at))?;
    Ok(module)
}

/// The module that `find` finds, with one reference more. The one it found may go, and
/// another come to its place, before the reference is counted: so it is found once more.
fn referenced(find: impl Fn() -> R<HModule>) -> R<HModule> {
    loop {
        let module = find()?;
        let counted = check(ntdll::LdrAddRefDll(0, module));
        let same = find().is_ok_and(|again| again == module);
        match counted {
            Ok(()) if same => return Ok(module),
            Ok(()) => _ = ntdll::LdrUnloadDll(module),
            Err(e) if same => return Err(e),
            Err(_) => {}
        }
    }
}

/// The loaded module `name`, with one reference more.
pub(crate) fn referenced_by_name(name: &Text) -> R<HModule> {
    referenced(|| by_name(name))
}

fn handle<T: Char>(name: GuestPtr<T>) -> R<HModule> {
    if name.is_null() { Ok(exe()) } else { by_name(&name_at(name)?) }
}

/// `HMODULE GetModuleHandleW(LPCWSTR lpModuleName)`: NULL is the exe.
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleHandleW(name: GuestPtr<u16>) -> HModule {
    or(handle(name), HModule::NULL)
}

/// `HMODULE GetModuleHandleA(LPCSTR lpModuleName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleHandleA(name: GuestPtr<u8>) -> HModule {
    or(handle(name), HModule::NULL)
}

/// `GET_MODULE_HANDLE_EX_FLAG_*`.
const GMH_PIN: u32 = 1;
const GMH_UNCHANGED_REFCOUNT: u32 = 2;
const GMH_FROM_ADDRESS: u32 = 4;

/// The module whose image has `address`.
fn of_address(address: GuestPtr<u8>) -> R<HModule> {
    let mut base = HModule::NULL;
    ntdll::RtlPcToFileHeader(address, GuestPtr::of(&mut base));
    if base.is_null() { Err(MOD_NOT_FOUND) } else { Ok(base) }
}

/// No module is stored for what is refused, and the address 0 is refused (run B28).
fn handle_ex<T: Char>(flags: u32, name: GuestPtr<T>, out: GuestPtr<HModule>) -> R<()> {
    let known = GMH_PIN | GMH_UNCHANGED_REFCOUNT | GMH_FROM_ADDRESS;
    given(out)?.write(HModule::NULL);
    let from_address = flags & GMH_FROM_ADDRESS != 0;
    if flags & !known != 0
        || flags & GMH_PIN != 0 && flags & GMH_UNCHANGED_REFCOUNT != 0
        || from_address && name.is_null()
    {
        return Err(Win32::INVALID_PARAMETER);
    }
    let text = if from_address { None } else { Text::optional(name)? };
    let find = || match &text {
        _ if from_address => of_address(name.cast()),
        Some(name) => by_name(name),
        None => Ok(exe()),
    };
    let module = if flags & GMH_UNCHANGED_REFCOUNT != 0 { find()? } else { referenced(find)? };
    if flags & GMH_PIN != 0 {
        check(ntdll::LdrAddRefDll(GMH_PIN, module))?;
    }
    out.write(module);
    Ok(())
}

/// `BOOL GetModuleHandleExW(DWORD dwFlags, LPCWSTR lpModuleName, HMODULE *phModule)`
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleHandleExW(flags: u32, name: GuestPtr<u16>, out: GuestPtr<HModule>) -> u32 {
    boolean(handle_ex(flags, name, out))
}

/// `BOOL GetModuleHandleExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleHandleExA(flags: u32, name: GuestPtr<u8>, out: GuestPtr<HModule>) -> u32 {
    boolean(handle_ex(flags, name, out))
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

/// What `RtlDetermineDosPathNameType_U` says of a path.
mod path_type {
    pub const UNC: u32 = 1;
    pub const DRIVE_ABSOLUTE: u32 = 2;
    pub const RELATIVE: u32 = 5;
    pub const DEVICE: u32 = 6;
}

/// `DllPath` of `LdrLoadDll`: 0, or `LOAD_LIBRARY_SEARCH_*` flags with bit 0 set.
#[repr(transparent)]
pub struct DllPath(usize);

/// `*DllCharacteristics` of `LdrLoadDll` that leaves the imports alone.
const NO_IMPORTS: u32 = 2;

/// How much of `units` stays without what `goes` says at its end.
fn without_end(units: &[u16], goes: impl Fn(u16) -> bool) -> &[u16] {
    &units[..units.iter().rposition(|&c| !goes(c)).map_or(0, |last| last + 1)]
}

const SPACE: u16 = b' ' as u16;
const DOT: u16 = b'.' as u16;

/// `name` without the spaces behind it; one of nothing else is an error (run B29).
fn spaces_trimmed(name: Text) -> R<Text> {
    let kept = without_end(name.units(), |c| c == SPACE);
    match kept.len() {
        0 => Err(Win32::INVALID_PARAMETER),
        n if n == name.units().len() => Ok(name),
        _ => Ok(Text::ended(units_with(kept, 1)?)),
    }
}

/// `name` without the spaces and dots behind it, as Windows loads a module (run B29); a
/// data file's dots stay. One dot stays also here where it says that the name has no
/// extension.
fn dots_trimmed(name: Text) -> R<Text> {
    let units = name.units();
    let kept = without_end(units, |c| c == SPACE || c == DOT);
    if kept.len() == units.len() {
        return Ok(name);
    }
    if kept.is_empty() {
        // The names of directories (run B30).
        return Err(if units.contains(&SPACE) { Win32::ACCESS_DENIED } else { Win32::INVALID_HANDLE });
    }
    let file = kept.rsplit(|&c| c == u16::from(b'\\') || c == u16::from(b'/')).next();
    let extension = file.is_some_and(|file| file.contains(&DOT));
    let dot = !extension && units[kept.len()..].contains(&DOT);
    let mut trimmed = units_with(kept, 2)?;
    if dot {
        trimmed.push(DOT);
    }
    Ok(Text::ended(trimmed))
}

fn load<T: Char>(name: GuestPtr<T>, file: Handle, flags: u32) -> R<HModule> {
    if name.is_null() || !file.is_null() || name.read() == T::default() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let name = spaces_trimmed(name_at(name)?)?;
    let kind = ntdll::RtlDetermineDosPathNameType_U(name.ptr());
    // LOAD_WITH_ALTERED_SEARCH_PATH "cannot be combined with any
    // LOAD_LIBRARY_SEARCH flag"; with LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR "the
    // lpFileName parameter must specify a fully qualified path" (D445): a
    // UNC, drive-absolute or device path.
    let full = matches!(kind, path_type::UNC | path_type::DRIVE_ABSOLUTE | path_type::DEVICE);
    if flags & ALTERED_SEARCH_PATH != 0 && flags & SEARCH_FLAGS != 0
        || flags & AS_DATAFILE != 0 && flags & AS_DATAFILE_EXCLUSIVE != 0
        || flags & SEARCH_DLL_LOAD_DIR != 0 && !full
    {
        return Err(Win32::INVALID_PARAMETER);
    }
    not_too_long(&name)?;
    // A file mapped for its resources alone (D1119).
    if flags & (AS_DATAFILE | AS_IMAGE_RESOURCE | AS_DATAFILE_EXCLUSIVE) != 0 {
        let kind = datafile::Kind {
            data: flags & (AS_DATAFILE | AS_DATAFILE_EXCLUSIVE) != 0,
            exclusive: flags & AS_DATAFILE_EXCLUSIVE != 0,
            image: flags & AS_IMAGE_RESOURCE != 0,
        };
        return datafile::load(&name, kind, flags & SEARCH_FLAGS);
    }
    let name = dots_trimmed(name)?;
    let has_directory = name.units().iter().any(|&c| c == u16::from(b'\\') || c == u16::from(b'/'));
    // A relative path with a directory part is made absolute here, as
    // Windows does; the loader only takes names and absolute paths. A
    // drive-absolute path is normalised the same way, so that `/` and
    // repeated separators (Streamline's `dir\/sl.common.dll`) reach the
    // loader as one `\` (D1016).
    let name = if has_directory && matches!(kind, path_type::DRIVE_ABSOLUTE | path_type::RELATIVE) {
        let whole = full_path(name.ptr());
        Text::ended(whole.map_err(|_| MOD_NOT_FOUND)?.0)
    } else {
        name
    };
    let mut name = nt::string(name.units()).map_err(of_status)?;
    // LOAD_WITH_ALTERED_SEARCH_PATH with a path: the loader gets the flag,
    // and the DLL's directory takes the application directory's place for
    // its dependencies (D957). Without a path it is the standard order. The
    // user directories and the default flags are ntdll's (D1277).
    let search = match flags & SEARCH_FLAGS {
        0 if flags & ALTERED_SEARCH_PATH != 0 && has_directory => ALTERED_SEARCH_PATH,
        f => f,
    };
    let path = DllPath(if search != 0 { search as usize | 1 } else { 0 });
    let mut characteristics = NO_IMPORTS;
    let characteristics = match flags & DONT_RESOLVE_DLL_REFERENCES {
        0 => GuestPtr::null(),
        _ => GuestPtr::of(&mut characteristics),
    };
    let mut module = HModule::NULL;
    check(ntdll::LdrLoadDll(path, characteristics, GuestPtr::of(&mut name), GuestPtr::of(&mut module)))?;
    Ok(module)
}

/// `HMODULE LoadLibraryExW(LPCWSTR lpLibFileName, HANDLE hFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryExW(name: GuestPtr<u16>, file: Handle, flags: u32) -> HModule {
    or(load(name, file, flags), HModule::NULL)
}

/// `HMODULE LoadLibraryExA(LPCSTR lpLibFileName, HANDLE hFile, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryExA(name: GuestPtr<u8>, file: Handle, flags: u32) -> HModule {
    or(load(name, file, flags), HModule::NULL)
}

/// `HMODULE LoadLibraryW(LPCWSTR lpLibFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryW(name: GuestPtr<u16>) -> HModule {
    LoadLibraryExW(name, Handle::NULL, 0)
}

/// `HMODULE LoadLibraryA(LPCSTR lpLibFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn LoadLibraryA(name: GuestPtr<u8>) -> HModule {
    LoadLibraryExA(name, Handle::NULL, 0)
}

/// `HMODULE LoadPackagedLibrary(LPCWSTR lpwLibFileName, DWORD Reserved)`: no
/// package.
#[unsafe(no_mangle)]
pub extern "system" fn LoadPackagedLibrary(_name: GuestPtr<u16>, _reserved: u32) -> HModule {
    or(Err(APPMODEL_NO_PACKAGE), HModule::NULL)
}

// The package identity calls (D832): a minwine process is never packaged.
// Native run 48995863837 (`package-*`): each returns
// `APPMODEL_ERROR_NO_PACKAGE` (15700), or `APPMODEL_ERROR_NO_APPLICATION`
// (15703) for the user model id, leaves the length and the buffer as they
// were and does not touch the last error; a NULL length pointer returns
// `ERROR_INVALID_PARAMETER` (observed for `GetCurrentPackageId`, inferred
// for the others).

/// `APPMODEL_ERROR_NO_PACKAGE`.
const APPMODEL_NO_PACKAGE: Win32 = Win32(15700);
/// `APPMODEL_ERROR_NO_APPLICATION`.
const APPMODEL_NO_APPLICATION: Win32 = Win32(15703);

/// The answer of a package query with length pointer `length`.
fn no_package(length: GuestPtr<u32>, error: Win32) -> Win32 {
    if length.is_null() { Win32::INVALID_PARAMETER } else { error }
}

/// `LONG GetCurrentPackageId(UINT32 *bufferLength, BYTE *buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentPackageId(length: GuestPtr<u32>, _buffer: GuestPtr<u8>) -> Win32 {
    no_package(length, APPMODEL_NO_PACKAGE)
}

/// `LONG GetCurrentPackageFullName(UINT32 *packageFullNameLength, PWSTR
/// packageFullName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentPackageFullName(length: GuestPtr<u32>, _name: GuestPtr<u16>) -> Win32 {
    no_package(length, APPMODEL_NO_PACKAGE)
}

/// `LONG GetCurrentPackageFamilyName(UINT32 *packageFamilyNameLength, PWSTR
/// packageFamilyName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentPackageFamilyName(length: GuestPtr<u32>, _name: GuestPtr<u16>) -> Win32 {
    no_package(length, APPMODEL_NO_PACKAGE)
}

/// `LONG GetCurrentApplicationUserModelId(UINT32
/// *applicationUserModelIdLength, PWSTR applicationUserModelId)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentApplicationUserModelId(length: GuestPtr<u32>, _id: GuestPtr<u16>) -> Win32 {
    no_package(length, APPMODEL_NO_APPLICATION)
}

/// `LONG GetPackageFamilyName(HANDLE hProcess, UINT32
/// *packageFamilyNameLength, PWSTR packageFamilyName)`: no process minwine
/// runs is packaged. A handle that names no process is
/// `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetPackageFamilyName(process: Handle, length: GuestPtr<u32>, _name: GuestPtr<u16>) -> Win32 {
    basic(process).map_or_else(|e| e, |_| no_package(length, APPMODEL_NO_PACKAGE))
}

/// `BOOL FreeLibrary(HMODULE hLibModule)`: a data file's or an image
/// resource's handle is unmapped (D1119).
#[unsafe(no_mangle)]
pub extern "system" fn FreeLibrary(module: HModule) -> u32 {
    boolean(if module.is_null() {
        // Run 52165447545.
        Err(MOD_NOT_FOUND)
    } else if datafile::is_tagged(module) {
        datafile::free(module)
    } else {
        check(ntdll::LdrUnloadDll(module))
    })
}

/// `void FreeLibraryAndExitThread(HMODULE hLibModule, DWORD dwExitCode)`
#[unsafe(no_mangle)]
pub extern "system" fn FreeLibraryAndExitThread(module: HModule, code: u32) -> ! {
    FreeLibrary(module);
    crate::thread::exit_thread(code)
}

/// `FARPROC GetProcAddress(HMODULE hModule, LPCSTR lpProcName)`: by name, or
/// by ordinal when the high bits are 0. The ordinal 0 is `ERROR_INVALID_PARAMETER` (run B28).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcAddress(module: HModule, name: GuestPtr<u8>) -> GuestPtr<u8> {
    if name.is_null() {
        return or(Err(Win32::INVALID_PARAMETER), GuestPtr::null());
    }
    let module = if module.is_null() { exe() } else { module };
    let mut address = GuestPtr::null();
    let at = GuestPtr::of(&mut address);
    let status = if name.addr() >> 16 == 0 {
        ntdll::LdrGetProcedureAddress(module, GuestPtr::null(), name.addr() as u32, at)
    } else {
        // An ANSI_STRING.
        let n = ptr::strlen(name.addr()).min(0xFFFE) as u16;
        let mut name = AnsiString { length: n, maximum_length: n + 1, buffer: BuffPtr::new(name.addr()) };
        ntdll::LdrGetProcedureAddress(module, GuestPtr::of(&mut name), 0, at)
    };
    or(check(status).map(|()| address), GuestPtr::null())
}

/// The file name of `module` (NULL: the exe) to `room`; one that is cut ends in a NUL,
/// and the last error says so.
fn file_name<T: Char>(module: HModule, room: GuestSlice<T>) -> R<u32> {
    psapi::Module::is_there(module).map_err(|_| MOD_NOT_FOUND)?;
    // Before the name is copied: a place that is bad takes nothing with it.
    touch_room(room);
    let name = match psapi::Module::find(module, Name::Full) {
        Ok(module) => module.name,
        Err(Win32::INVALID_HANDLE) => return Err(MOD_NOT_FOUND),
        Err(e) => return Err(e),
    };
    let most = room.len().checked_sub(1).ok_or(Win32::INSUFFICIENT_BUFFER)?;
    let part = T::start_of(name.units(), most);
    let whole = part.len() == name.units().len();
    T::put(part, room.ptr())?;
    let n = T::count(part);
    room.set(n, T::default());
    set_last(if whole { Win32::SUCCESS } else { Win32::INSUFFICIENT_BUFFER });
    Ok(if whole { n } else { room.len() } as u32)
}

/// `DWORD GetModuleFileNameW(HMODULE hModule, LPWSTR lpFilename, DWORD nSize)`: a cut
/// name returns `nSize` with `ERROR_INSUFFICIENT_BUFFER`.
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleFileNameW(module: HModule, out: GuestPtr<u16>, size: u32) -> u32 {
    or_zero(file_name(module, GuestSlice::new(out, size as usize)))
}

/// `DWORD GetModuleFileNameA(HMODULE hModule, LPSTR lpFilename, DWORD nSize)`: no
/// character is cut in two (run B28).
#[unsafe(no_mangle)]
pub extern "system" fn GetModuleFileNameA(module: HModule, out: GuestPtr<u8>, size: u32) -> u32 {
    or_zero(file_name(module, GuestSlice::new(out, size as usize)))
}

/// `BOOL DisableThreadLibraryCalls(HMODULE hLibModule)`
#[unsafe(no_mangle)]
pub extern "system" fn DisableThreadLibraryCalls(module: HModule) -> u32 {
    boolean(check(ntdll::LdrDisableThreadCalloutsForDll(module)))
}

/// `BOOL SetDefaultDllDirectories(DWORD DirectoryFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDefaultDllDirectories(flags: u32) -> u32 {
    boolean(check(ntdll::LdrSetDefaultDllDirectories(flags)))
}

guest_common::handle_types! {
    /// `DLL_DIRECTORY_COOKIE`.
    DllDirectory;
}

/// The text at `name` as a counted string: `ERROR_INVALID_PARAMETER` when it is too long
/// for one (run B28).
fn counted(name: GuestPtr<u16>) -> R<UnicodeString> {
    let n = ptr::wide_str(name).len();
    if n > 0x7FFE { Err(Win32::INVALID_PARAMETER) } else { Ok(UnicodeString::terminated(BuffPtr::new(name.addr()), n)) }
}

/// `DLL_DIRECTORY_COOKIE AddDllDirectory(PCWSTR NewDirectory)`. A path that is
/// not absolute is `ERROR_INVALID_PARAMETER`, as on Windows (D179); one of 260 characters
/// or more `ERROR_FILENAME_EXCED_RANGE`, and what is not there has its own error (run B29).
#[unsafe(no_mangle)]
pub extern "system" fn AddDllDirectory(directory: GuestPtr<u16>) -> DllDirectory {
    let add = |directory| {
        let name = Text::new(given(directory)?)?;
        let kind = ntdll::RtlDetermineDosPathNameType_U(name.ptr());
        if !matches!(kind, path_type::UNC | path_type::DRIVE_ABSOLUTE | path_type::DEVICE) {
            return Err(Win32::INVALID_PARAMETER);
        }
        if name.units().len() >= 260 {
            return Err(FILENAME_EXCED_RANGE);
        }
        attributes(name.ptr())?;
        let mut name = counted(name.ptr())?;
        let mut cookie = DllDirectory::NULL;
        check(ntdll::LdrAddDllDirectory(GuestPtr::of(&mut name), GuestPtr::of(&mut cookie)))?;
        Ok(cookie)
    };
    or(add(directory), DllDirectory::NULL)
}

/// `BOOL RemoveDllDirectory(DLL_DIRECTORY_COOKIE Cookie)`. A cookie that is not
/// in use is `ERROR_INVALID_PARAMETER` (D179).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDllDirectory(cookie: DllDirectory) -> u32 {
    boolean(check(ntdll::LdrRemoveDllDirectory(cookie)))
}

fn set_directory(path: GuestPtr<u16>) -> R<()> {
    if path.is_null() {
        return check(ntdll::LdrSetDllDirectory(GuestPtr::null()));
    }
    let mut path = counted(path)?;
    check(ntdll::LdrSetDllDirectory(GuestPtr::of(&mut path)))
}

/// `BOOL SetDllDirectoryW(LPCWSTR lpPathName)` (D908, D912): ntdll's
/// `LdrSetDllDirectory` keeps the directory, which every later load without
/// `LOAD_LIBRARY_SEARCH_*` flags searches after the application directory,
/// the current directory then left out. NULL restores the default order
/// (the current directory in it); "" sets no directory and leaves the
/// current directory out (native run 49848658812). The string is kept as
/// given; it is made absolute at each load.
#[unsafe(no_mangle)]
pub extern "system" fn SetDllDirectoryW(path: GuestPtr<u16>) -> u32 {
    boolean(set_directory(path))
}

/// `BOOL SetDllDirectoryA(LPCSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDllDirectoryA(path: GuestPtr<u8>) -> u32 {
    boolean(Text::optional(path).and_then(|path| set_directory(ptr_of(&path))))
}

/// The DLL directory into the UTF-16 buffer `buffer` of `size` units
/// (`LdrGetDllDirectory`): `Ok(length)` without the NUL, or `Err(needed)`
/// with it when it does not fit, an empty string then stored when the
/// buffer has room for one unit; `Err(0)` for another failure, the error
/// set.
fn dll_directory(room: GuestSlice<u16>) -> Result<u32, u32> {
    let most = (2 * room.len()).min(0xFFFE) as u16;
    let mut directory = UnicodeString { length: 0, maximum_length: most, buffer: BuffPtr::new(room.ptr().addr()) };
    match ntdll::LdrGetDllDirectory(GuestPtr::of(&mut directory)) {
        NtStatus::SUCCESS => Ok(u32::from(directory.length) / 2),
        NtStatus::BUFFER_TOO_SMALL => {
            if !room.is_empty() {
                room.set(0, 0);
            }
            Err(u32::from(directory.length) / 2 + 1)
        }
        status => {
            set_last(of_status(status));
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
pub extern "system" fn GetDllDirectoryW(size: u32, buffer: GuestPtr<u16>) -> u32 {
    match dll_directory(room_at(buffer, size)) {
        Err(0) => 0,
        Ok(n) | Err(n) => {
            set_last(Win32::SUCCESS);
            n
        }
    }
}

fn directory_a(room: GuestSlice<u8>) -> R<u32> {
    touch_room(room);
    let mut units = zeroed(32768)?;
    let n = match dll_directory(GuestSlice::new(ptr::start_of_mut(&mut units), units.len())) {
        Ok(n) => n as usize,
        Err(n) => return Ok(n),
    };
    let needed = answer(&units[..n], room)?;
    if needed as usize > room.len() && !room.is_empty() {
        room.set(0, 0);
    }
    Ok(needed)
}

/// `DWORD GetDllDirectoryA(DWORD nBufferLength, LPSTR lpBuffer)`: as
/// [`GetDllDirectoryW`], in bytes of the ANSI code page, but the last error
/// is left as it was (native run 49848658812, D912).
#[unsafe(no_mangle)]
pub extern "system" fn GetDllDirectoryA(size: u32, buffer: GuestPtr<u8>) -> u32 {
    or_zero(directory_a(room_at(buffer, size)))
}

// ------------------------------------------------------------ delay loads

/// `IMAGE_DELAYLOAD_DESCRIPTOR`, which ntdll reads.
pub enum DelayLoad {}
/// `DELAYLOAD_INFO`.
pub enum DelayLoadInfo {}
/// `PDELAYLOAD_FAILURE_DLL_CALLBACK(NotificationReason, DelayloadInfo)`.
pub type FailureDll = extern "system" fn(u32, GuestPtr<DelayLoadInfo>) -> GuestPtr<u8>;
/// `PDELAYLOAD_FAILURE_SYSTEM_ROUTINE(DllName, ProcName)`.
pub type FailureSystem = extern "system" fn(GuestPtr<u8>, GuestPtr<u8>) -> GuestPtr<u8>;

/// `PVOID ResolveDelayLoadedAPI(PVOID ParentModuleBase,
/// PCIMAGE_DELAYLOAD_DESCRIPTOR DelayloadDescriptor,
/// PDELAYLOAD_FAILURE_DLL_CALLBACK FailureDllHook,
/// PDELAYLOAD_FAILURE_SYSTEM_ROUTINE FailureSystemHook,
/// PIMAGE_THUNK_DATA ThunkAddress, ULONG Flags)`: ntdll's
/// `LdrResolveDelayLoadedAPI` (M9 Task 41, D667 item 4; kernel32's export
/// forwards there). The last error is left alone (native run r1: `e=0`).
#[unsafe(no_mangle)]
pub extern "system" fn ResolveDelayLoadedAPI(
    parent: HModule,
    descriptor: GuestPtr<DelayLoad>,
    dll_hook: FnPtr<FailureDll>,
    system_hook: FnPtr<FailureSystem>,
    thunk: GuestPtr<GuestPtr<u8>>,
    flags: u32,
) -> GuestPtr<u8> {
    ntdll::LdrResolveDelayLoadedAPI(parent, descriptor, dll_hook, system_hook, thunk, flags)
}

/// `NTSTATUS ResolveDelayLoadsFromDll(PVOID ParentBase, LPCSTR TargetDllName,
/// ULONG Flags)`: ntdll's `LdrResolveDelayLoadsFromDll` (D667 item 4).
#[unsafe(no_mangle)]
pub extern "system" fn ResolveDelayLoadsFromDll(parent: HModule, name: GuestPtr<u8>, flags: u32) -> NtStatus {
    ntdll::LdrResolveDelayLoadsFromDll(parent, name, flags)
}
