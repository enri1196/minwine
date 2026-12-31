//! Files by path: attributes, delete, directories, links, move, copy, full and
//! temporary paths, the current and the system directories (D1444).
//!
//! The `*A` forms convert through the ANSI code page (D314); the OEM code page of
//! `SetFileApisToOEM` is not there (D48).

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use guest_common::field;
use nt_types::abi::{
    Copyfile2ExtendedParameters, FileTime, KuserSharedData, SecurityAttributes, Win32FileAttributeData,
};
use nt_types::file::{access as acc, attribute, disposition, info_class as ic, options as opt, share};
use nt_types::{NtStatus, wide};

use crate::answer::*;
use crate::copy::{self, COPY_FILE_FAIL_IF_EXISTS, Progress, Reporter, copy_file};
use crate::env;
use crate::nt::{self, Basic, NetworkOpen, NtPath, OBJ_CASE_INSENSITIVE, Param, imports as ntdll};
use crate::owned::File;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::*;
use crate::touch;

/// `INVALID_FILE_ATTRIBUTES`.
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
/// `INVALID_FILE_SIZE`.
const INVALID_FILE_SIZE: u32 = u32::MAX;
const BACKSLASH: u16 = b'\\' as u16;

/// What `NtQueryFullAttributesFile` says of the file at `path`.
pub(crate) fn information(path: &mut NtPath) -> R<NetworkOpen> {
    let (mut attributes, mut info) = (path.attributes(OBJ_CASE_INSENSITIVE), NetworkOpen::default());
    check(ntdll::NtQueryFullAttributesFile(GuestPtr::of(&mut attributes), GuestPtr::of(&mut info)))?;
    Ok(info)
}

/// The attributes of the file `name`.
pub(crate) fn attributes<T: Char>(name: GuestPtr<T>) -> R<u32> {
    Ok(information(&mut T::path(name)?)?.attributes)
}

/// The attributes of the file `name`, or of the DOS device: `NUL`, `CON` and `COM1` are
/// there, whether they can be opened or not (runs A28 and C35), and theirs are
/// `FILE_ATTRIBUTE_ARCHIVE` (run B31).
pub(crate) fn attributes_or_device<T: Char>(name: GuestPtr<T>) -> R<u32> {
    let name = Text::optional(name)?;
    attributes(ptr_of(&name)).or_else(|e| {
        let device = e != Win32::PATH_NOT_FOUND && ntdll::RtlIsDosDeviceName_U(ptr_of(&name)) != 0;
        if device { Ok(attribute::ARCHIVE) } else { Err(e) }
    })
}

/// `DWORD GetFileAttributesW(LPCWSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesW(name: GuestPtr<u16>) -> u32 {
    or(attributes_or_device(name), INVALID_FILE_ATTRIBUTES)
}

/// `DWORD GetFileAttributesA(LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesA(name: GuestPtr<u8>) -> u32 {
    or(attributes_or_device(name), INVALID_FILE_ATTRIBUTES)
}

/// The two halves of a file's size.
fn halves(size: u64) -> (u32, u32) {
    ((size >> 32) as u32, size as u32)
}

/// `GetFileAttributesEx`: `GetFileExInfoStandard` is the only level.
fn attribute_data<T: Char>(name: GuestPtr<T>, level: u32, to: GuestPtr<Win32FileAttributeData>) -> R<()> {
    if level != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let info = information(&mut T::path(name)?)?;
    let (file_size_high, file_size_low) = halves(info.end_of_file);
    // Every byte of the 36 is written, as one store.
    to.write(Win32FileAttributeData {
        file_attributes: info.attributes,
        creation_time: FileTime::from_ticks(info.created),
        last_access_time: FileTime::from_ticks(info.accessed),
        last_write_time: FileTime::from_ticks(info.written),
        file_size_high,
        file_size_low,
    });
    Ok(())
}

/// `BOOL GetFileAttributesExW(LPCWSTR lpFileName, GET_FILEEX_INFO_LEVELS fInfoLevelId,
/// LPVOID lpFileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesExW(
    name: GuestPtr<u16>,
    level: u32,
    info: GuestPtr<Win32FileAttributeData>,
) -> u32 {
    boolean(attribute_data(name, level, info))
}

/// `BOOL GetFileAttributesExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesExA(
    name: GuestPtr<u8>,
    level: u32,
    info: GuestPtr<Win32FileAttributeData>,
) -> u32 {
    boolean(attribute_data(name, level, info))
}

fn set_attributes<T: Char>(name: GuestPtr<T>, attributes: u32) -> R<()> {
    let file = T::path(name)?.open(acc::FILE_WRITE_ATTRIBUTES, opt::FILE_OPEN_FOR_BACKUP_INTENT).map_err(of_status)?;
    let attributes = if attributes == 0 { attribute::NORMAL } else { attributes };
    check(file.set(ic::FILE_BASIC_INFORMATION, Basic { attributes, ..Default::default() }))
}

/// `BOOL SetFileAttributesW(LPCWSTR lpFileName, DWORD dwFileAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileAttributesW(name: GuestPtr<u16>, attributes: u32) -> u32 {
    boolean(set_attributes(name, attributes))
}

/// `BOOL SetFileAttributesA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileAttributesA(name: GuestPtr<u8>, attributes: u32) -> u32 {
    boolean(set_attributes(name, attributes))
}

fn delete<T: Char>(name: GuestPtr<T>, directory: bool) -> R<()> {
    check(nt::delete(&mut T::path(name)?, directory))
}

/// `BOOL DeleteFileW(LPCWSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFileW(name: GuestPtr<u16>) -> u32 {
    boolean(delete(name, false))
}

/// `BOOL DeleteFileA(LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFileA(name: GuestPtr<u8>) -> u32 {
    boolean(delete(name, false))
}

/// `BOOL RemoveDirectoryW(LPCWSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectoryW(name: GuestPtr<u16>) -> u32 {
    boolean(delete(name, true))
}

/// `BOOL RemoveDirectoryA(LPCSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectoryA(name: GuestPtr<u8>) -> u32 {
    boolean(delete(name, true))
}

fn create_directory<T: Char>(name: GuestPtr<T>) -> R<()> {
    let create = nt::Create {
        access: acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE,
        attributes: attribute::NORMAL,
        share: share::READ | share::WRITE,
        disposition: disposition::FILE_CREATE,
        options: opt::FILE_DIRECTORY_FILE | opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_OPEN_FOR_BACKUP_INTENT,
    };
    create.file(&mut T::path(name)?.attributes(OBJ_CASE_INSENSITIVE)).map(drop).map_err(of_status)
}

/// Make the directory `name`, where the directory `template` is one that is there. What
/// it has is not copied.
fn create_like<T: Char>(template: GuestPtr<T>, name: GuestPtr<T>) -> R<()> {
    let options = opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    T::path(template)?.open(acc::FILE_READ_ATTRIBUTES, options).map_err(of_status)?;
    create_directory(name)
}

/// `BOOL CreateDirectoryW(LPCWSTR lpPathName, LPSECURITY_ATTRIBUTES lpSecurityAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryW(name: GuestPtr<u16>, _security: GuestPtr<SecurityAttributes>) -> u32 {
    boolean(create_directory(name))
}

/// `BOOL CreateDirectoryA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryA(name: GuestPtr<u8>, _security: GuestPtr<SecurityAttributes>) -> u32 {
    boolean(create_directory(name))
}

/// `BOOL CreateDirectoryExW(LPCWSTR lpTemplateDirectory, LPCWSTR lpNewDirectory,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes)`: the template's attributes
/// are not copied.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryExW(
    template: GuestPtr<u16>,
    name: GuestPtr<u16>,
    _security: GuestPtr<SecurityAttributes>,
) -> u32 {
    boolean(create_like(template, name))
}

/// `BOOL CreateDirectoryExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryExA(
    template: GuestPtr<u8>,
    name: GuestPtr<u8>,
    _security: GuestPtr<SecurityAttributes>,
) -> u32 {
    boolean(create_like(template, name))
}

/// `MOVEFILE_*`.
const MOVEFILE_REPLACE_EXISTING: u32 = 1;
const MOVEFILE_COPY_ALLOWED: u32 = 2;
const MOVEFILE_DELAY_UNTIL_REBOOT: u32 = 4;

/// `CreateHardLink` (D839): the existing file, opened for its attributes without
/// following a symlink, gets the new name through `FileLinkInformation`, never
/// replacing one. An existing name is `ERROR_ALREADY_EXISTS`, a directory
/// `ERROR_ACCESS_DENIED`, another drive `ERROR_NOT_SAME_DEVICE`. The security
/// attributes are not kept: a link shares its file's.
fn create_link<T: Char>(new: GuestPtr<T>, existing: GuestPtr<T>) -> R<()> {
    let (new, existing) = (given(new)?, given(existing)?);
    touch!(new, existing);
    let file = T::path(existing)?.open(acc::FILE_WRITE_ATTRIBUTES, opt::FILE_OPEN_REPARSE_POINT).map_err(of_status)?;
    check(nt::name(&file, &T::path(new)?, false, ic::FILE_LINK_INFORMATION))
}

/// `BOOL CreateHardLinkW(LPCWSTR lpFileName, LPCWSTR lpExistingFileName,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateHardLinkW(
    new: GuestPtr<u16>,
    existing: GuestPtr<u16>,
    _security: GuestPtr<SecurityAttributes>,
) -> u32 {
    boolean(create_link(new, existing))
}

/// `BOOL CreateHardLinkA(LPCSTR lpFileName, LPCSTR lpExistingFileName,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateHardLinkA(
    new: GuestPtr<u8>,
    existing: GuestPtr<u8>,
    _security: GuestPtr<SecurityAttributes>,
) -> u32 {
    boolean(create_link(new, existing))
}

/// `MoveFileWithProgress`: a rename, which never calls the routine, or across
/// volumes a copy, which does (D302). The source is one NT path of our own, and
/// what is deleted there after a copy is the file that was asked for or nothing
/// (D1444).
fn move_file<T: Char>(from: GuestPtr<T>, to: GuestPtr<T>, reporter: Reporter, flags: u32) -> R<()> {
    if flags & MOVEFILE_DELAY_UNTIL_REBOOT != 0 {
        // There is no reboot to wait for.
        return Err(Win32::ACCESS_DENIED);
    }
    touch!(from, to);
    let mut from = T::path(from)?;
    let itself = opt::FILE_OPEN_FOR_BACKUP_INTENT | opt::FILE_OPEN_REPARSE_POINT;
    let file = from.open(acc::DELETE, itself).map_err(of_status)?;
    let mut to = T::path(to)?;
    let status = nt::name(&file, &to, flags & MOVEFILE_REPLACE_EXISTING != 0, ic::FILE_RENAME_INFORMATION);
    if status == NtStatus::OBJECT_NAME_COLLISION {
        return Err(Win32::ALREADY_EXISTS);
    }
    if status != NtStatus::NOT_SAME_DEVICE || flags & MOVEFILE_COPY_ALLOWED == 0 {
        return check(status);
    }
    let id = copy::id(&file).map_err(of_status)?;
    // Others may open it while it is copied without sharing a delete.
    drop(file);
    // It is open until it is deleted, so that no other file gets its id.
    let source = copy::source(&mut from).map_err(of_status)?;
    let flags = if flags & MOVEFILE_REPLACE_EXISTING == 0 { COPY_FILE_FAIL_IF_EXISTS } else { 0 };
    copy::copy(&source, &mut to, flags, reporter, GuestPtr::null())?;
    let file = from.open(acc::DELETE | acc::FILE_READ_ATTRIBUTES, itself).map_err(of_status)?;
    if copy::id(&file) != Ok(id) {
        return Err(Win32::FILE_NOT_FOUND);
    }
    // As a rename, which a file that is only for reading does not refuse (run B26).
    check(nt::mark_moved(&file))
}

/// `BOOL MoveFileWithProgressW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName,
/// LPPROGRESS_ROUTINE lpProgressRoutine, LPVOID lpData, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileWithProgressW(
    from: GuestPtr<u16>,
    to: GuestPtr<u16>,
    routine: FnPtr<Progress>,
    data: Param,
    flags: u32,
) -> u32 {
    boolean(move_file(from, to, Reporter::Ex { routine, data }, flags))
}

/// `REPLACEFILE_IGNORE_MERGE_ERRORS`.
const REPLACEFILE_IGNORE_MERGE_ERRORS: u32 = 2;

/// [`ReplaceFileW`]. Each name is converted once, and the replaced file is held
/// while it gets its backup name: what is moved is the file whose attributes were
/// taken.
fn replace_file(replaced: GuestPtr<u16>, replacement: GuestPtr<u16>, backup: GuestPtr<u16>, flags: u32) -> R<()> {
    touch!(replaced, replacement, backup);
    let mut replaced = u16::path(replaced)?;
    let backup = (!backup.is_null()).then(|| NtPath::new(backup));
    // The replaced file: GENERIC_READ, DELETE and SYNCHRONIZE (Learn).
    let access = acc::GENERIC_READ | acc::DELETE;
    let old = replaced.open(access, opt::FILE_NON_DIRECTORY_FILE).map_err(of_status)?;
    // The replacement: GENERIC_READ, GENERIC_WRITE, DELETE, WRITE_DAC and
    // SYNCHRONIZE, else the same without GENERIC_WRITE (Learn).
    let mut replacement = u16::path(replacement)?;
    let access = access | acc::WRITE_DAC;
    let new = replacement
        .open(access | acc::GENERIC_WRITE, opt::FILE_NON_DIRECTORY_FILE)
        .or_else(|_| replacement.open(access, opt::FILE_NON_DIRECTORY_FILE))
        .map_err(of_status)?;
    // The creation time and the attributes; a 0 time leaves the replacement's own.
    let merged = old.query::<Basic>(ic::FILE_BASIC_INFORMATION).and_then(|b| {
        let set = Basic { created: b.created, attributes: b.attributes, ..Default::default() };
        success(new.set(ic::FILE_BASIC_INFORMATION, set))
    });
    if flags & REPLACEFILE_IGNORE_MERGE_ERRORS == 0 {
        merged.map_err(of_status)?;
    }
    let rename = |file: &File, to: &NtPath, replace, otherwise| {
        success(nt::name(file, to, replace, ic::FILE_RENAME_INFORMATION)).map_err(|_| otherwise)
    };
    let Some(backup) = backup else {
        // An open file is not replaced.
        drop(old);
        return rename(&new, &replaced, true, UNABLE_TO_MOVE_REPLACEMENT);
    };
    rename(&old, &backup.map_err(|_| UNABLE_TO_REMOVE_REPLACED)?, true, UNABLE_TO_REMOVE_REPLACED)?;
    drop(old);
    rename(&new, &replaced, false, UNABLE_TO_MOVE_REPLACEMENT_2)
}

/// `BOOL ReplaceFileW(LPCWSTR lpReplacedFileName, LPCWSTR
/// lpReplacementFileName, LPCWSTR lpBackupFileName, DWORD dwReplaceFlags,
/// LPVOID lpExclude, LPVOID lpReserved)` (D766), Learn's contract:
/// - both files must exist, each opened with the access Learn names; a
///   failed open is that open's error;
/// - the replacement takes the replaced file's attributes (inferred from
///   `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`'s text) and creation time; a
///   failure there stops before anything moves, unless
///   `REPLACEFILE_IGNORE_MERGE_ERRORS`. minwine's attributes are the
///   host's (read-only from the mode, D302) and its creation time is the
///   host's birth time, which `FileBasicInformation` cannot set: the
///   result keeps the replacement's (partial);
/// - with a backup name, the replaced file is renamed to it (replacing a
///   file there, inferred), then the replacement takes the replaced name:
///   `ERROR_UNABLE_TO_REMOVE_REPLACED` when the first step fails,
///   `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2` when the second does;
/// - without one, the replacement is renamed over the replaced file in one
///   step, `ERROR_UNABLE_TO_MOVE_REPLACEMENT` when it fails (both files
///   kept).
///
/// The result keeps the replacement's file id (Learn). minwine's files have
/// no short names, object ids, ACLs, encryption, compression or named
/// streams to carry over. `REPLACEFILE_WRITE_THROUGH` is unsupported on
/// Windows too (Learn) and ignored, as is `REPLACEFILE_IGNORE_ACL_ERRORS`.
/// NULL names and a non-NULL `lpExclude` or `lpReserved` are
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ReplaceFileW(
    replaced: GuestPtr<u16>,
    replacement: GuestPtr<u16>,
    backup: GuestPtr<u16>,
    flags: u32,
    exclude: Param,
    reserved: Param,
) -> u32 {
    if replaced.is_null() || replacement.is_null() || exclude != Param::NONE || reserved != Param::NONE {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    boolean(replace_file(replaced, replacement, backup, flags))
}

/// `BOOL ReplaceFile(...)` (D1304): the exported name without a letter, which
/// Microsoft does not document apart; it is taken to be [`ReplaceFileW`]
/// (inferred: `ReplaceFileA` is another export).
#[unsafe(no_mangle)]
pub extern "system" fn ReplaceFile(
    replaced: GuestPtr<u16>,
    replacement: GuestPtr<u16>,
    backup: GuestPtr<u16>,
    flags: u32,
    exclude: Param,
    reserved: Param,
) -> u32 {
    ReplaceFileW(replaced, replacement, backup, flags, exclude, reserved)
}

/// `BOOL MoveFileExW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileExW(from: GuestPtr<u16>, to: GuestPtr<u16>, flags: u32) -> u32 {
    boolean(move_file(from, to, Reporter::None, flags))
}

/// `BOOL MoveFileW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileW(from: GuestPtr<u16>, to: GuestPtr<u16>) -> u32 {
    boolean(move_file(from, to, Reporter::None, MOVEFILE_COPY_ALLOWED))
}

/// `BOOL MoveFileWithProgressA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileWithProgressA(
    from: GuestPtr<u8>,
    to: GuestPtr<u8>,
    routine: FnPtr<Progress>,
    data: Param,
    flags: u32,
) -> u32 {
    boolean(move_file(from, to, Reporter::Ex { routine, data }, flags))
}

/// `BOOL MoveFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileExA(from: GuestPtr<u8>, to: GuestPtr<u8>, flags: u32) -> u32 {
    boolean(move_file(from, to, Reporter::None, flags))
}

/// `BOOL MoveFileA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileA(from: GuestPtr<u8>, to: GuestPtr<u8>) -> u32 {
    boolean(move_file(from, to, Reporter::None, MOVEFILE_COPY_ALLOWED))
}

/// `BOOL CopyFileExW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName,
/// LPPROGRESS_ROUTINE lpProgressRoutine, LPVOID lpData, LPBOOL pbCancel, DWORD dwCopyFlags)`:
/// 1 MiB chunks, the progress routine between them, cancel and cleanup as
/// Windows (D302).
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileExW(
    from: GuestPtr<u16>,
    to: GuestPtr<u16>,
    routine: FnPtr<Progress>,
    data: Param,
    cancel: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    boolean(copy_file(from, to, flags, Reporter::Ex { routine, data }, cancel))
}

/// The copy flags of `CopyFile`'s `bFailIfExists`.
fn copy_flags(fail_if_exists: u32) -> u32 {
    if fail_if_exists != 0 { COPY_FILE_FAIL_IF_EXISTS } else { 0 }
}

/// `BOOL CopyFileW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName, BOOL bFailIfExists)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileW(from: GuestPtr<u16>, to: GuestPtr<u16>, fail_if_exists: u32) -> u32 {
    boolean(copy_file(from, to, copy_flags(fail_if_exists), Reporter::None, GuestPtr::null()))
}

/// `BOOL CopyFileA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileA(from: GuestPtr<u8>, to: GuestPtr<u8>, fail_if_exists: u32) -> u32 {
    boolean(copy_file(from, to, copy_flags(fail_if_exists), Reporter::None, GuestPtr::null()))
}

/// `BOOL CopyFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileExA(
    from: GuestPtr<u8>,
    to: GuestPtr<u8>,
    routine: FnPtr<Progress>,
    data: Param,
    cancel: GuestPtr<u32>,
    flags: u32,
) -> u32 {
    boolean(copy_file(from, to, flags, Reporter::Ex { routine, data }, cancel))
}

/// `HRESULT CopyFile2(PCWSTR pwszExistingFileName, PCWSTR pwszNewFileName,
/// COPYFILE2_EXTENDED_PARAMETERS *pExtendedParameters)`: the copy of
/// `CopyFileExW` with `CopyFile2`'s messages (D302).
#[unsafe(no_mangle)]
pub extern "system" fn CopyFile2(
    from: GuestPtr<u16>,
    to: GuestPtr<u16>,
    parameters: GuestPtr<Copyfile2ExtendedParameters>,
) -> HResult {
    let (mut flags, mut cancel, mut reporter) = (0, GuestPtr::null(), Reporter::None);
    if !parameters.is_null() {
        // `dwSize` first: the rest is read only when it is the structure's.
        let size = field!(parameters, Copyfile2ExtendedParameters.size).read() as usize;
        if size != size_of::<Copyfile2ExtendedParameters>() {
            return HResult::INVALID_ARG; // no message (r1)
        }
        let p = parameters.read();
        (flags, cancel) = (p.copy_flags, GuestPtr::new(wide(p.cancel)));
        let routine = FnPtr::new(wide(p.progress_routine));
        reporter = Reporter::Two { routine, context: Param::new(p.callback_context) };
    }
    match copy_file(from, to, flags, reporter, cancel) {
        Ok(()) => HResult::OK,
        Err(e) => {
            set_last(e);
            e.into()
        }
    }
}

// ------------------------------------------------------------ paths

/// What `ask` writes to room for UTF-16 units: it says how many it wrote without
/// the NUL, how many it needs with it, or 0 for a failure, whose error is set.
fn grown(ask: impl Fn(GuestSlice<u16>) -> u32) -> R<Units> {
    let mut room = 300;
    loop {
        let mut units = zeroed(room)?;
        let n = ask(GuestSlice::new(ptr::start_of_mut(&mut units), room)) as usize;
        if n == 0 {
            return Err(last());
        }
        if n < room {
            units.truncate(n);
            return Ok(units);
        }
        // Another thread may change the current directory before it is asked again.
        room = n + 1;
    }
}

/// `RtlGetFullPathName_U`: the units written without the NUL, or needed with it.
fn ask_full_path(name: GuestPtr<u16>, room: GuestSlice<u16>, file_part: GuestPtr<GuestPtr<u16>>) -> u32 {
    let bytes = (room.len() as u32).saturating_mul(2);
    let written = ntdll::RtlGetFullPathName_U(name, bytes, room.ptr(), file_part);
    if written == 0 {
        set_last(Win32::INVALID_NAME);
    }
    written / 2
}

/// The full path of `name`, and where its file part begins, if it has one.
pub(crate) fn full_path(name: GuestPtr<u16>) -> R<(Units, Option<usize>)> {
    let start = core::cell::Cell::new(None);
    let path = grown(|room| {
        let mut part = GuestPtr::null();
        let n = ask_full_path(name, room, GuestPtr::of(&mut part));
        start.set((!part.is_null()).then(|| ((part.addr() - room.ptr().addr()) / 2) as usize));
        n
    })?;
    Ok((path, start.get()))
}

/// `path` to `room`, and where its file part, which begins at the unit `start`, is
/// there: NULL when there is none, or no room.
pub(crate) fn answer_path<T: Char>(
    (path, start): (Units, Option<usize>),
    room: GuestSlice<T>,
    file_part: GuestPtr<GuestPtr<T>>,
) -> R<u32> {
    let n = answer(&path, room)?;
    if !file_part.is_null() {
        let start = start.filter(|_| (n as usize) < room.len());
        file_part.write(start.map_or(GuestPtr::null(), |start| room.ptr().add(T::count(&path[..start]))));
    }
    Ok(n)
}

/// `DWORD GetFullPathNameW(LPCWSTR lpFileName, DWORD nBufferLength, LPWSTR lpBuffer,
/// LPWSTR *lpFilePart)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFullPathNameW(
    name: GuestPtr<u16>,
    size: u32,
    buffer: GuestPtr<u16>,
    file_part: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    ask_full_path(name, GuestSlice::new(buffer, size as usize), file_part)
}

/// `DWORD GetFullPathNameA(...)`: the file part points into the ANSI buffer.
#[unsafe(no_mangle)]
pub extern "system" fn GetFullPathNameA(
    name: GuestPtr<u8>,
    size: u32,
    buffer: GuestPtr<u8>,
    file_part: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    let room = GuestSlice::new(buffer, size as usize);
    touch!(name);
    touch_room(room);
    touch_out(file_part);
    or_zero(Text::optional(name).and_then(|name| answer_path(full_path(ptr_of(&name))?, room, file_part)))
}

/// `GetLongPathName` and `GetShortPathName`: there are no 8.3 names, so the path of
/// a file that is there is its long and its short one. The two buffers may be one.
fn same_path<T: Char>(path: GuestPtr<T>, room: GuestSlice<T>) -> R<u32> {
    touch!(given(path)?);
    touch_room(room);
    let path = Text::new(path)?;
    attributes(path.ptr())?;
    answer(path.units(), room)
}

/// `DWORD GetLongPathNameW(LPCWSTR lpszShortPath, LPWSTR lpszLongPath, DWORD cchBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLongPathNameW(short: GuestPtr<u16>, long: GuestPtr<u16>, size: u32) -> u32 {
    or_zero(same_path(short, GuestSlice::new(long, size as usize)))
}

/// `DWORD GetShortPathNameW(LPCWSTR lpszLongPath, LPWSTR lpszShortPath, DWORD cchBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetShortPathNameW(long: GuestPtr<u16>, short: GuestPtr<u16>, size: u32) -> u32 {
    // No place is one without room here (run B30).
    or_zero(same_path(long, room_at(short, size)))
}

/// `DWORD GetLongPathNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLongPathNameA(short: GuestPtr<u8>, long: GuestPtr<u8>, size: u32) -> u32 {
    or_zero(same_path(short, GuestSlice::new(long, size as usize)))
}

/// `DWORD GetShortPathNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetShortPathNameA(long: GuestPtr<u8>, short: GuestPtr<u8>, size: u32) -> u32 {
    or_zero(same_path(long, GuestSlice::new(short, size as usize)))
}

/// `GetTempPath`: `TMP`, `TEMP`, `USERPROFILE`, then the Windows directory, as a
/// full path with a trailing `\`.
fn temp_path<T: Char>(size: u32, buffer: GuestPtr<T>) -> u32 {
    let room = GuestSlice::new(buffer, size as usize);
    touch_room(room);
    let get = || {
        let mut path = match ["TMP", "TEMP", "USERPROFILE"].into_iter().find_map(env::variable) {
            Some(value) => full_path(Text::ended(value).ptr())?.0,
            None => under_root("")?,
        };
        if path.last() != Some(&BACKSLASH) {
            path.push(BACKSLASH);
        }
        answer(&path, room)
    };
    or_zero(get())
}

/// `DWORD GetTempPathW(DWORD nBufferLength, LPWSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPathW(size: u32, buffer: GuestPtr<u16>) -> u32 {
    temp_path(size, buffer)
}

/// `DWORD GetTempPathA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPathA(size: u32, buffer: GuestPtr<u8>) -> u32 {
    temp_path(size, buffer)
}

/// `DWORD GetTempPath2W(DWORD BufferLength, LPWSTR Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPath2W(size: u32, buffer: GuestPtr<u16>) -> u32 {
    temp_path(size, buffer)
}

/// `DWORD GetTempPath2A(DWORD BufferLength, LPSTR Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPath2A(size: u32, buffer: GuestPtr<u8>) -> u32 {
    temp_path(size, buffer)
}

static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);
/// `MAX_PATH`: the characters of `GetTempFileName`'s buffer.
const MAX_PATH: usize = 260;

/// `GetTempFileName`: `<path>\<prefix><hex>.tmp` (up to three prefix characters,
/// the low 16 bits of the number in upper-case hex without leading zeros, a
/// lower-case extension, as Windows writes them; the documentation's `.TMP` is not
/// what it does); with `unique` 0 the file is created. The program's buffer gets
/// the name that was made, and is not read back (D1444).
fn temp_file_name<T: Char>(path: GuestPtr<T>, prefix: GuestPtr<T>, unique: u32, out: GuestPtr<T>) -> R<u32> {
    touch!(path, prefix);
    // Also for NULL: the file would stay (run B30).
    out.probe_write();
    let (path, prefix) = (Text::optional(path)?, Text::optional(prefix)?);
    let path = path.as_ref().map_or(&[][..], Text::units);
    if path.len() > MAX_PATH - 13 {
        return Err(BUFFER_OVERFLOW);
    }
    // The program gets the name also when no file can be made with it.
    let give = |name: &[u16]| answer(name, GuestSlice::new(out, MAX_PATH));
    let mut folder = units_with(path, 2)?;
    if folder.last() != Some(&BACKSLASH) {
        folder.push(BACKSLASH);
    }
    let folder = Text::ended(folder);
    let options = opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    if nt::open(folder.ptr(), acc::FILE_READ_ATTRIBUTES, options).is_err() {
        give(path)?;
        return Err(DIRECTORY);
    }
    let prefix = prefix.as_ref().map_or(&[][..], Text::units);
    let name = |number: u32| {
        let mut name: Units = with_room(MAX_PATH)?;
        name.extend_from_slice(folder.units());
        name.extend_from_slice(&prefix[..prefix.len().min(3)]);
        let digit = |shift: u32| u16::from(b"0123456789ABCDEF"[((number >> shift) & 0xF) as usize]);
        name.extend([12, 8, 4, 0].into_iter().filter(|&shift| shift == 0 || number >> shift != 0).map(digit));
        name.extend(".tmp".encode_utf16());
        // In a multi-byte code page it may be longer than the buffer (run B25).
        if T::count(&name) >= MAX_PATH { Err(Win32::MORE_DATA) } else { Ok(Text::ended(name)) }
    };
    let unique = unique & 0xFFFF;
    if unique != 0 {
        return give(name(unique)?.units()).map(|_| unique);
    }
    let start = ntdll::NtGetTickCount() ^ TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    for i in 0..0x1_0000 {
        let number = (start.wrapping_add(i) & 0xFFFF).max(1);
        let name = name(number)?;
        let create = nt::Create {
            access: acc::GENERIC_WRITE | acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES,
            attributes: attribute::NORMAL,
            share: 0,
            disposition: disposition::FILE_CREATE,
            options: opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_NON_DIRECTORY_FILE,
        };
        match create.file(&mut u16::path(name.ptr())?.attributes(OBJ_CASE_INSENSITIVE)) {
            Ok(_) => return give(name.units()).map(|_| number),
            Err(NtStatus::OBJECT_NAME_COLLISION) => {}
            Err(status) => {
                give(name.units())?;
                return Err(of_status(status));
            }
        }
    }
    Err(FILE_EXISTS)
}

/// `UINT GetTempFileNameW(LPCWSTR lpPathName, LPCWSTR lpPrefixString, UINT uUnique,
/// LPWSTR lpTempFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempFileNameW(
    path: GuestPtr<u16>,
    prefix: GuestPtr<u16>,
    unique: u32,
    out: GuestPtr<u16>,
) -> u32 {
    or_zero(temp_file_name(path, prefix, unique, out))
}

/// `UINT GetTempFileNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempFileNameA(
    path: GuestPtr<u8>,
    prefix: GuestPtr<u8>,
    unique: u32,
    out: GuestPtr<u8>,
) -> u32 {
    or_zero(temp_file_name(path, prefix, unique, out))
}

/// `RtlGetCurrentDirectory_U`: the units written without the NUL, or needed with it.
fn ask_current(room: GuestSlice<u16>) -> u32 {
    ntdll::RtlGetCurrentDirectory_U((room.len() as u32).saturating_mul(2), room.ptr()) / 2
}

/// The current directory.
pub(crate) fn current() -> R<Units> {
    grown(ask_current)
}

/// `DWORD GetCurrentDirectoryW(DWORD nBufferLength, LPWSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentDirectoryW(size: u32, buffer: GuestPtr<u16>) -> u32 {
    ask_current(GuestSlice::new(buffer, size as usize))
}

/// `DWORD GetCurrentDirectoryA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentDirectoryA(size: u32, buffer: GuestPtr<u8>) -> u32 {
    let room = GuestSlice::new(buffer, size as usize);
    touch_room(room);
    or_zero(current().and_then(|path| answer(&path, room)))
}

fn set_current<T: Char>(name: GuestPtr<T>) -> R<()> {
    let name = Text::new(given(name)?)?;
    let mut name = nt::string(name.units()).map_err(of_status)?;
    check(ntdll::RtlSetCurrentDirectory_U(GuestPtr::of(&mut name)))
}

/// `BOOL SetCurrentDirectoryW(LPCWSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentDirectoryW(name: GuestPtr<u16>) -> u32 {
    boolean(set_current(name))
}

/// `BOOL SetCurrentDirectoryA(LPCSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentDirectoryA(name: GuestPtr<u8>) -> u32 {
    boolean(set_current(name))
}

/// `<root><tail>`, the root being the Windows directory of
/// `KUSER_SHARED_DATA.NtSystemRoot`.
pub(crate) fn under_root(tail: &str) -> R<Units> {
    let shared = GuestPtr::<KuserSharedData>::new(nt_types::layout::KUSER_SHARED_DATA);
    let root: GuestPtr<u16> = field!(shared, KuserSharedData.nt_system_root).cast();
    let mut path = copy_in(ptr::wide_str(root), tail.len())?;
    path.extend(tail.encode_utf16());
    Ok(path)
}

/// [`under_root`] to the program's buffer.
fn system_directory<T: Char>(tail: &str, buffer: GuestPtr<T>, size: u32) -> u32 {
    let room = GuestSlice::new(buffer, size as usize);
    touch_room(room);
    or_zero(under_root(tail).and_then(|path| answer(&path, room)))
}

pub(crate) const SYSTEM32: &str = "\\System32";
/// D1128: from 64-bit and 32-bit code alike.
const SYSWOW64: &str = "\\SysWOW64";

/// `UINT GetWindowsDirectoryW(LPWSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowsDirectoryW(buffer: GuestPtr<u16>, size: u32) -> u32 {
    system_directory("", buffer, size)
}

/// `UINT GetWindowsDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowsDirectoryA(buffer: GuestPtr<u8>, size: u32) -> u32 {
    system_directory("", buffer, size)
}

/// `UINT GetSystemWindowsDirectoryW(LPWSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWindowsDirectoryW(buffer: GuestPtr<u16>, size: u32) -> u32 {
    system_directory("", buffer, size)
}

/// `UINT GetSystemWindowsDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWindowsDirectoryA(buffer: GuestPtr<u8>, size: u32) -> u32 {
    system_directory("", buffer, size)
}

/// `UINT GetSystemDirectoryW(LPWSTR lpBuffer, UINT uSize)`: `<root>\System32`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDirectoryW(buffer: GuestPtr<u16>, size: u32) -> u32 {
    system_directory(SYSTEM32, buffer, size)
}

/// `UINT GetSystemDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDirectoryA(buffer: GuestPtr<u8>, size: u32) -> u32 {
    system_directory(SYSTEM32, buffer, size)
}

/// `UINT GetSystemWow64DirectoryW(LPWSTR lpBuffer, UINT uSize)`: `<root>\SysWOW64`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWow64DirectoryW(buffer: GuestPtr<u16>, size: u32) -> u32 {
    system_directory(SYSWOW64, buffer, size)
}

/// `UINT GetSystemWow64DirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWow64DirectoryA(buffer: GuestPtr<u8>, size: u32) -> u32 {
    system_directory(SYSWOW64, buffer, size)
}

/// `GetSystemWow64Directory2`: only i386 has one here; any other machine is
/// `ERROR_BAD_ARGUMENTS` (D1128).
fn directory_of<T: Char>(machine: u16, buffer: GuestPtr<T>, size: u32) -> u32 {
    /// `IMAGE_FILE_MACHINE_I386`.
    const I386: u16 = 0x014C;
    if machine != I386 {
        return or_zero(Err(BAD_ARGUMENTS));
    }
    system_directory(SYSWOW64, buffer, size)
}

/// `UINT GetSystemWow64Directory2W(LPWSTR lpBuffer, UINT uSize, WORD ImageFileMachineType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWow64Directory2W(buffer: GuestPtr<u16>, size: u32, machine: u16) -> u32 {
    directory_of(machine, buffer, size)
}

/// `UINT GetSystemWow64Directory2A(LPSTR lpBuffer, UINT uSize, WORD ImageFileMachineType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWow64Directory2A(buffer: GuestPtr<u8>, size: u32, machine: u16) -> u32 {
    directory_of(machine, buffer, size)
}

/// `GetCompressedFileSize`: nothing is compressed, so the size, except for a sparse
/// file: its allocation (D302). A size whose low half is the failure's value clears
/// the last error, by which the two are told apart (Learn).
fn compressed_size<T: Char>(name: GuestPtr<T>, high: GuestPtr<u32>) -> u32 {
    let size = || {
        let info = information(&mut T::path(name)?)?;
        let sparse = info.attributes & attribute::SPARSE_FILE != 0;
        Ok(halves(if sparse { info.allocated } else { info.end_of_file }))
    };
    let low = size().map(|(upper, low)| {
        if !high.is_null() {
            high.write(upper);
        }
        if low == INVALID_FILE_SIZE {
            set_last(Win32::SUCCESS);
        }
        low
    });
    or(low, INVALID_FILE_SIZE)
}

/// `DWORD GetCompressedFileSizeW(LPCWSTR lpFileName, LPDWORD lpFileSizeHigh)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCompressedFileSizeW(name: GuestPtr<u16>, high: GuestPtr<u32>) -> u32 {
    compressed_size(name, high)
}

/// `DWORD GetCompressedFileSizeA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCompressedFileSizeA(name: GuestPtr<u8>, high: GuestPtr<u32>) -> u32 {
    compressed_size(name, high)
}

/// `NeedCurrentDirectoryForExePath`: TRUE unless `NoDefaultCurrentDirectoryInExePath`
/// is set, and for a name with a path in any case.
fn need_current<T: Char>(name: GuestPtr<T>) -> u32 {
    let has_path = Text::new(name).map_or(true, |name| name.units().contains(&BACKSLASH));
    u32::from(has_path || env::variable("NoDefaultCurrentDirectoryInExePath").is_none())
}

/// `BOOL NeedCurrentDirectoryForExePathW(LPCWSTR ExeName)`
#[unsafe(no_mangle)]
pub extern "system" fn NeedCurrentDirectoryForExePathW(name: GuestPtr<u16>) -> u32 {
    need_current(name)
}

/// `BOOL NeedCurrentDirectoryForExePathA(LPCSTR ExeName)`
#[unsafe(no_mangle)]
pub extern "system" fn NeedCurrentDirectoryForExePathA(name: GuestPtr<u8>) -> u32 {
    need_current(name)
}

/// Are the `*A` file functions ANSI or OEM? Only the program is told: they take the ANSI code
/// page either way.
static FILE_APIS_ANSI: AtomicBool = AtomicBool::new(true);

/// `BOOL AreFileApisANSI(void)`
#[unsafe(no_mangle)]
pub extern "system" fn AreFileApisANSI() -> u32 {
    FILE_APIS_ANSI.load(Ordering::Relaxed) as u32
}

/// `void SetFileApisToANSI(void)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileApisToANSI() {
    FILE_APIS_ANSI.store(true, Ordering::Relaxed)
}

/// `void SetFileApisToOEM(void)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileApisToOEM() {
    FILE_APIS_ANSI.store(false, Ordering::Relaxed)
}

/// For the volume functions: the volume of `root` (a drive root such as `C:\`, or
/// any directory), or of the current directory.
pub(crate) fn volume_handle(root: GuestPtr<u16>) -> N<File> {
    let options = opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    if !root.is_null() {
        if root.read() == 0 {
            return Err(NtStatus::OBJECT_PATH_NOT_FOUND);
        }
        let mut path = NtPath::new(root)?;
        // `\??\X:`, from `\\?\X:`, is the volume itself and no directory (run B26).
        if path.text().len() == 6 && path.text().get(5) == u16::from(b':') {
            return Err(NtStatus::INVALID_DEVICE_REQUEST);
        }
        return path.open(acc::FILE_READ_ATTRIBUTES, options);
    }
    let current = current().map_err(|_| NtStatus::NO_MEMORY)?;
    nt::open(Text::ended(current).ptr(), acc::FILE_READ_ATTRIBUTES, options)
}
