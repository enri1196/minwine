//! Files by path: attributes, delete, directories, move, copy, full and
//! temporary paths, search, the current and the system directories.
//!
//! The `*A` forms convert through code page 1252 (D48; the OEM code page
//! of `SetFileApisToOEM` is M8).

use core::mem::size_of;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u16, write_ptr, write_u32};
use nt_types::NtStatus;
use nt_types::abi::{
    Copyfile2ExtendedParameters, Curdir, FileRenameInformation, FileTime, KuserSharedData, RtlUserProcessParameters,
    Win32FileAttributeData,
};
use nt_types::file::{access as acc, attribute, disposition as d, disposition_ex, info_class as ic, options as opt};
use rtl::path::{SEARCH_PATH_ORDER, STANDARD_SEARCH_ORDER, SearchDir};

use crate::base::{
    self, IoStatusBlock, NtPath, OBJ_CASE_INSENSITIVE, ObjectAttributes, TRUE, UnicodeString, Wide, bool_of, err, fail,
};
use crate::copy::{COPY_FILE_FAIL_IF_EXISTS, Reporter, copy_file};
use crate::file;
use crate::imports;
use crate::imports::HeapBlock;
use nt_types::Ptr;

/// `INVALID_FILE_ATTRIBUTES`.
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

/// `NtQueryFullAttributesFile` of a DOS path: FILE_NETWORK_OPEN_INFORMATION.
fn full_attributes(name: u64) -> Result<[u64; 7], u32> {
    let mut p = NtPath::new(name)?;
    let mut oa = ObjectAttributes::new(addr_of(&mut p.us), OBJ_CASE_INSENSITIVE);
    let mut info = [0u64; 7];
    let s = imports::NtQueryFullAttributesFile(addr_of(&mut oa), addr_of(&mut info));
    if s != 0 { Err(s) } else { Ok(info) }
}

/// `DWORD GetFileAttributesW(LPCWSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    match full_attributes(name) {
        Ok(info) => info[6] as u32,
        Err(s) => {
            base::nt_error(s);
            INVALID_FILE_ATTRIBUTES
        }
    }
}

/// `DWORD GetFileAttributesA(LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => GetFileAttributesW(nt_types::narrow(w.ptr())),
        None => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            INVALID_FILE_ATTRIBUTES
        }
    }
}

/// `BOOL GetFileAttributesExW(LPCWSTR lpFileName, GET_FILEEX_INFO_LEVELS fInfoLevelId,
/// LPVOID lpFileInformation)`: `WIN32_FILE_ATTRIBUTE_DATA`.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesExW(name: Ptr, level: u32, info: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let info = nt_types::wide(info);
    if level != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match full_attributes(name) {
        Ok(n) => {
            // Every byte of the 36 is written, as one store.
            GuestPtr::<Win32FileAttributeData>::new(info).write(Win32FileAttributeData {
                file_attributes: n[6] as u32,
                creation_time: FileTime::from_ticks(n[0]),
                last_access_time: FileTime::from_ticks(n[1]),
                last_write_time: FileTime::from_ticks(n[2]),
                file_size_high: (n[5] >> 32) as u32,
                file_size_low: n[5] as u32,
            });
            TRUE
        }
        Err(s) => bool_of(s),
    }
}

/// `BOOL GetFileAttributesExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesExA(name: Ptr, level: u32, info: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let info = nt_types::wide(info);
    match Wide::from_ansi(name) {
        Some(w) => GetFileAttributesExW(nt_types::narrow(w.ptr()), level, nt_types::narrow(info)),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL SetFileAttributesW(LPCWSTR lpFileName, DWORD dwFileAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileAttributesW(name: Ptr, attributes: u32) -> u32 {
    let name = nt_types::wide(name);
    let h = match base::open_dos(name, acc::FILE_WRITE_ATTRIBUTES, opt::FILE_OPEN_FOR_BACKUP_INTENT) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let mut basic = [0u64; 5];
    basic[4] = if attributes == 0 { attribute::NORMAL } else { attributes } as u64;
    let r = bool_of(file::set_info(h, ic::FILE_BASIC_INFORMATION, addr_of(&mut basic), 40));
    base::close(h);
    r
}

/// `BOOL SetFileAttributesA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileAttributesA(name: Ptr, attributes: u32) -> u32 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => SetFileAttributesW(nt_types::narrow(w.ptr()), attributes),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// Open for delete and mark the file: POSIX semantics first, then the
/// classic disposition, as Windows 10's `DeleteFileW` does. The POSIX
/// delete asks for the image section check, so a mapped image still
/// refuses it (`ERROR_ACCESS_DENIED`, D445).
fn delete(name: u64, directory: bool) -> u32 {
    let kind = if directory { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
    let h = match base::open_dos(
        name,
        acc::DELETE | acc::FILE_READ_ATTRIBUTES,
        kind | opt::FILE_OPEN_REPARSE_POINT | opt::FILE_OPEN_FOR_BACKUP_INTENT,
    ) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let s = mark_deleted(h);
    base::close(h);
    bool_of(s)
}

/// Mark the file open as `h` (with `DELETE`) for deletion, as [`delete`]
/// does: the status.
pub(crate) fn mark_deleted(h: u64) -> u32 {
    let mut flags =
        disposition_ex::DELETE | disposition_ex::POSIX_SEMANTICS | disposition_ex::FORCE_IMAGE_SECTION_CHECK;
    let mut s = file::set_info(h, ic::FILE_DISPOSITION_INFORMATION_EX, addr_of(&mut flags), 4);
    if s == NtStatus::NOT_IMPLEMENTED.to_raw() || s == NtStatus::INVALID_PARAMETER.to_raw() {
        let mut yes = 1u8;
        s = file::set_info(h, ic::FILE_DISPOSITION_INFORMATION, addr_of(&mut yes), 1);
    }
    s
}

/// `BOOL DeleteFileW(LPCWSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFileW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    delete(name, false)
}

/// `BOOL DeleteFileA(LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFileA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => DeleteFileW(nt_types::narrow(w.ptr())),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL RemoveDirectoryW(LPCWSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectoryW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    delete(name, true)
}

/// `BOOL RemoveDirectoryA(LPCSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectoryA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => RemoveDirectoryW(nt_types::narrow(w.ptr())),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL CreateDirectoryW(LPCWSTR lpPathName, LPSECURITY_ATTRIBUTES lpSecurityAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryW(name: Ptr, _sa: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let _sa = nt_types::wide(_sa);
    let mut p = match NtPath::new(name) {
        Ok(p) => p,
        Err(s) => return bool_of(s),
    };
    let mut oa = ObjectAttributes::new(addr_of(&mut p.us), OBJ_CASE_INSENSITIVE);
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let s = imports::NtCreateFile(
        addr_of(&mut h),
        acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        0,
        attribute::NORMAL,
        nt_types::file::share::READ | nt_types::file::share::WRITE,
        d::FILE_CREATE,
        opt::FILE_DIRECTORY_FILE | opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_OPEN_FOR_BACKUP_INTENT,
        0,
        0,
    );
    if s != 0 {
        return bool_of(s);
    }
    base::close(h);
    TRUE
}

/// `BOOL CreateDirectoryA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryA(name: Ptr, sa: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    match Wide::from_ansi(name) {
        Some(w) => CreateDirectoryW(nt_types::narrow(w.ptr()), nt_types::narrow(sa)),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL CreateDirectoryExW(LPCWSTR lpTemplateDirectory, LPCWSTR lpNewDirectory,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes)`: the template's attributes
/// are not copied.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryExW(_template: Ptr, name: Ptr, sa: Ptr) -> u32 {
    let _template = nt_types::wide(_template);
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    CreateDirectoryW(nt_types::narrow(name), nt_types::narrow(sa))
}

/// `BOOL CreateDirectoryExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryExA(_template: Ptr, name: Ptr, sa: Ptr) -> u32 {
    let _template = nt_types::wide(_template);
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    CreateDirectoryA(nt_types::narrow(name), nt_types::narrow(sa))
}

/// `MOVEFILE_*`.
const MOVEFILE_REPLACE_EXISTING: u32 = 1;
const MOVEFILE_COPY_ALLOWED: u32 = 2;
const MOVEFILE_DELAY_UNTIL_REBOOT: u32 = 4;

/// Rename the file open as `h` (with `DELETE`) to the DOS path `to`,
/// replacing a file there when `replace`: `FileRenameInformation`'s status
/// (`STATUS_NO_MEMORY` when the request cannot be built).
fn rename_open(h: u64, to: u64, replace: bool) -> u32 {
    name_open(h, to, replace, ic::FILE_RENAME_INFORMATION)
}

/// Give the file open as `h` the DOS path `to` through `class`,
/// `FileRenameInformation` or `FileLinkInformation` (one layout).
fn name_open(h: u64, to: u64, replace: bool, class: u32) -> u32 {
    let target = match NtPath::new(to) {
        Ok(p) => p,
        Err(s) => return s,
    };
    let n = target.us.length as u64;
    let head = size_of::<FileRenameInformation>() as u64;
    let Some(info) = HeapBlock::new(head + n) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    // `ReplaceIfExists` is the union's low byte; the other 19 bytes are
    // zero but the length.
    GuestPtr::<FileRenameInformation>::new(info.addr()).write(FileRenameInformation {
        flags: replace as u32,
        file_name_length: n as u32,
        ..Default::default()
    });
    ptr::copy(info.addr() + head, target.us.buffer.addr(), n);
    file::set_info(h, class, info.addr(), (head + n) as u32)
}

/// `BOOL CreateHardLinkW(LPCWSTR lpFileName, LPCWSTR lpExistingFileName,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes)` (D839): the existing file,
/// opened for its attributes without following a symlink, gets the new
/// name through `FileLinkInformation`, never replacing one. An existing
/// name is `ERROR_ALREADY_EXISTS`, a directory `ERROR_ACCESS_DENIED`,
/// another drive `ERROR_NOT_SAME_DEVICE`. The security attributes are not
/// kept: a link shares its file's.
#[unsafe(no_mangle)]
pub extern "system" fn CreateHardLinkW(new: Ptr, existing: Ptr, _security: Ptr) -> u32 {
    let new = nt_types::wide(new);
    let existing = nt_types::wide(existing);
    let _security = nt_types::wide(_security);
    if new == 0 || existing == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let h = match base::open_dos(existing, acc::FILE_WRITE_ATTRIBUTES, opt::FILE_OPEN_REPARSE_POINT) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let s = name_open(h, new, false, ic::FILE_LINK_INFORMATION);
    base::close(h);
    bool_of(s)
}

/// `BOOL CreateHardLinkA(LPCSTR lpFileName, LPCSTR lpExistingFileName,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes)`: both names through the
/// ANSI code page (D314), then [`CreateHardLinkW`].
#[unsafe(no_mangle)]
pub extern "system" fn CreateHardLinkA(new: Ptr, existing: Ptr, security: Ptr) -> u32 {
    let new = nt_types::wide(new);
    let existing = nt_types::wide(existing);
    let security = nt_types::wide(security);
    if new == 0 || existing == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match (Wide::from_ansi(new), Wide::from_ansi(existing)) {
        (Some(n), Some(e)) => {
            CreateHardLinkW(nt_types::narrow(n.ptr()), nt_types::narrow(e.ptr()), nt_types::narrow(security))
        }
        _ => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL MoveFileWithProgressW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName,
/// LPPROGRESS_ROUTINE lpProgressRoutine, LPVOID lpData, DWORD dwFlags)`: a
/// rename never calls the routine; the copy across volumes does (D302).
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileWithProgressW(from: Ptr, to: Ptr, progress: Ptr, data: Ptr, flags: u32) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    let progress = nt_types::wide(progress);
    let data = nt_types::wide(data);
    if flags & MOVEFILE_DELAY_UNTIL_REBOOT != 0 || to == 0 {
        // There is no reboot to wait for.
        return fail(err::ACCESS_DENIED);
    }
    let h = match base::open_dos(from, acc::DELETE, opt::FILE_OPEN_FOR_BACKUP_INTENT | opt::FILE_OPEN_REPARSE_POINT) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let s = rename_open(h, to, flags & MOVEFILE_REPLACE_EXISTING != 0);
    base::close(h);
    if s == NtStatus::NOT_SAME_DEVICE.to_raw() && flags & MOVEFILE_COPY_ALLOWED != 0 {
        let copy_flags = (flags & MOVEFILE_REPLACE_EXISTING == 0) as u32 * COPY_FILE_FAIL_IF_EXISTS;
        if let Err(e) = copy_file(from, to, copy_flags, Reporter::Ex { routine: progress, data }, 0) {
            return fail(e);
        }
        return DeleteFileW(nt_types::narrow(from));
    }
    if s == NtStatus::OBJECT_NAME_COLLISION.to_raw() {
        return fail(err::ALREADY_EXISTS);
    }
    bool_of(s)
}

/// `REPLACEFILE_IGNORE_MERGE_ERRORS`.
const REPLACEFILE_IGNORE_MERGE_ERRORS: u32 = 2;
/// `ERROR_UNABLE_TO_REMOVE_REPLACED`, `ERROR_UNABLE_TO_MOVE_REPLACEMENT`
/// and `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`.
const UNABLE_TO_REMOVE_REPLACED: u32 = 1175;
const UNABLE_TO_MOVE_REPLACEMENT: u32 = 1176;
const UNABLE_TO_MOVE_REPLACEMENT_2: u32 = 1177;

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
    replaced: Ptr,
    replacement: Ptr,
    backup: Ptr,
    flags: u32,
    exclude: Ptr,
    reserved: Ptr,
) -> u32 {
    let replaced = nt_types::wide(replaced);
    let replacement = nt_types::wide(replacement);
    let backup = nt_types::wide(backup);
    let exclude = nt_types::wide(exclude);
    let reserved = nt_types::wide(reserved);
    if replaced == 0 || replacement == 0 || exclude != 0 || reserved != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    // The replaced file: GENERIC_READ, DELETE and SYNCHRONIZE (Learn).
    let old = match base::open_dos(replaced, acc::GENERIC_READ | acc::DELETE, opt::FILE_NON_DIRECTORY_FILE) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let basic = file::query::<5>(old, ic::FILE_BASIC_INFORMATION);
    base::close(old);
    // The replacement: GENERIC_READ, GENERIC_WRITE, DELETE, WRITE_DAC and
    // SYNCHRONIZE, else the same without GENERIC_WRITE (Learn).
    let full = acc::GENERIC_READ | acc::DELETE | acc::WRITE_DAC;
    let new = match base::open_dos(replacement, full | acc::GENERIC_WRITE, opt::FILE_NON_DIRECTORY_FILE)
        .or_else(|_| base::open_dos(replacement, full, opt::FILE_NON_DIRECTORY_FILE))
    {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    // FILE_BASIC_INFORMATION: the creation time and the attributes; a 0
    // time leaves the replacement's own.
    let merged = match basic {
        Ok(b) => {
            let mut set = [b[0], 0, 0, 0, b[4]];
            file::set_info(new, ic::FILE_BASIC_INFORMATION, addr_of(&mut set), 40)
        }
        Err(s) => s,
    };
    if !NtStatus(merged).is_success() && flags & REPLACEFILE_IGNORE_MERGE_ERRORS == 0 {
        base::close(new);
        return bool_of(merged);
    }
    if backup == 0 {
        let s = rename_open(new, replaced, true);
        base::close(new);
        return if NtStatus(s).is_success() { TRUE } else { fail(UNABLE_TO_MOVE_REPLACEMENT) };
    }
    let moved = match base::open_dos(replaced, acc::DELETE, opt::FILE_NON_DIRECTORY_FILE) {
        Ok(old) => {
            let s = rename_open(old, backup, true);
            base::close(old);
            NtStatus(s).is_success()
        }
        Err(_) => false,
    };
    if !moved {
        base::close(new);
        return fail(UNABLE_TO_REMOVE_REPLACED);
    }
    let s = rename_open(new, replaced, false);
    base::close(new);
    if NtStatus(s).is_success() { TRUE } else { fail(UNABLE_TO_MOVE_REPLACEMENT_2) }
}

/// `BOOL MoveFileExW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileExW(from: Ptr, to: Ptr, flags: u32) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    MoveFileWithProgressW(nt_types::narrow(from), nt_types::narrow(to), 0, 0, flags)
}

/// `BOOL MoveFileW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileW(from: Ptr, to: Ptr) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    MoveFileWithProgressW(nt_types::narrow(from), nt_types::narrow(to), 0, 0, MOVEFILE_COPY_ALLOWED)
}

fn with_two(a: u64, b: u64, f: impl FnOnce(u64, u64) -> u32) -> u32 {
    match (Wide::from_ansi(a), Wide::from_ansi(b)) {
        (Some(x), Some(y)) => f(x.ptr(), y.ptr()),
        _ => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL MoveFileWithProgressA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileWithProgressA(from: Ptr, to: Ptr, progress: Ptr, data: Ptr, flags: u32) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    let progress = nt_types::wide(progress);
    let data = nt_types::wide(data);
    with_two(from, to, |a, b| {
        MoveFileWithProgressW(
            nt_types::narrow(a),
            nt_types::narrow(b),
            nt_types::narrow(progress),
            nt_types::narrow(data),
            flags,
        )
    })
}

/// `BOOL MoveFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileExA(from: Ptr, to: Ptr, flags: u32) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    with_two(from, to, |a, b| MoveFileExW(nt_types::narrow(a), nt_types::narrow(b), flags))
}

/// `BOOL MoveFileA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileA(from: Ptr, to: Ptr) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    with_two(from, to, |a, b| MoveFileW(nt_types::narrow(a), nt_types::narrow(b)))
}

/// `BOOL CopyFileExW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName,
/// LPPROGRESS_ROUTINE lpProgressRoutine, LPVOID lpData, LPBOOL pbCancel, DWORD dwCopyFlags)`:
/// 1 MiB chunks, the progress routine between them, cancel and cleanup as
/// Windows (D302).
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileExW(from: Ptr, to: Ptr, progress: Ptr, data: Ptr, cancel: Ptr, flags: u32) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    let progress = nt_types::wide(progress);
    let data = nt_types::wide(data);
    let cancel = nt_types::wide(cancel);
    match copy_file(from, to, flags, Reporter::Ex { routine: progress, data }, cancel) {
        Ok(()) => TRUE,
        Err(e) => fail(e),
    }
}

/// `BOOL CopyFileW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName, BOOL bFailIfExists)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileW(from: Ptr, to: Ptr, fail_if_exists: u32) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    CopyFileExW(
        nt_types::narrow(from),
        nt_types::narrow(to),
        0,
        0,
        0,
        (fail_if_exists != 0) as u32 * COPY_FILE_FAIL_IF_EXISTS,
    )
}

/// `BOOL CopyFileA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileA(from: Ptr, to: Ptr, fail_if_exists: u32) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    with_two(from, to, |a, b| CopyFileW(nt_types::narrow(a), nt_types::narrow(b), fail_if_exists))
}

/// `BOOL CopyFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileExA(from: Ptr, to: Ptr, progress: Ptr, data: Ptr, cancel: Ptr, flags: u32) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    let progress = nt_types::wide(progress);
    let data = nt_types::wide(data);
    let cancel = nt_types::wide(cancel);
    with_two(from, to, |a, b| {
        CopyFileExW(
            nt_types::narrow(a),
            nt_types::narrow(b),
            nt_types::narrow(progress),
            nt_types::narrow(data),
            nt_types::narrow(cancel),
            flags,
        )
    })
}

/// `HRESULT CopyFile2(PCWSTR pwszExistingFileName, PCWSTR pwszNewFileName,
/// COPYFILE2_EXTENDED_PARAMETERS *pExtendedParameters)`: the copy of
/// `CopyFileExW` with `CopyFile2`'s messages (D302).
#[unsafe(no_mangle)]
pub extern "system" fn CopyFile2(from: Ptr, to: Ptr, ex: Ptr) -> u32 {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    let ex = nt_types::wide(ex);
    // `dwSize` first: the rest is read only when it is 32.
    let ex = GuestPtr::<Copyfile2ExtendedParameters>::new(ex);
    let (flags, cancel, rep) = if ex.is_null() {
        (0, 0, Reporter::None)
    } else {
        if field!(ex, Copyfile2ExtendedParameters.size).read() as usize != size_of::<Copyfile2ExtendedParameters>() {
            return 0x8007_0057; // E_INVALIDARG, no message (r1)
        }
        let p = ex.read();
        (
            p.copy_flags,
            p.cancel,
            Reporter::Two { routine: nt_types::wide(p.progress_routine), context: nt_types::wide(p.callback_context) },
        )
    };
    match copy_file(from, to, flags, rep, nt_types::wide(cancel)) {
        Ok(()) => 0,
        Err(e) => {
            base::set_error(e);
            // HRESULT_FROM_WIN32
            0x8007_0000 | (e & 0xFFFF)
        }
    }
}

// ------------------------------------------------------------ paths

/// `DWORD GetFullPathNameW(LPCWSTR lpFileName, DWORD nBufferLength, LPWSTR lpBuffer,
/// LPWSTR *lpFilePart)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFullPathNameW(name: Ptr, size: u32, buffer: Ptr, file_part: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let buffer = nt_types::wide(buffer);
    let file_part = nt_types::wide(file_part);
    let bytes = imports::RtlGetFullPathName_U(name, size.saturating_mul(2), buffer, file_part);
    if bytes == 0 {
        base::set_error(err::INVALID_NAME);
    }
    bytes / 2
}

/// `DWORD GetFullPathNameA(...)`: the file part points into the ANSI buffer.
#[unsafe(no_mangle)]
pub extern "system" fn GetFullPathNameA(name: Ptr, size: u32, buffer: Ptr, file_part: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let buffer = nt_types::wide(buffer);
    let file_part = nt_types::wide(file_part);
    let Some(w) = Wide::from_ansi(name) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let Some(out) = HeapBlock::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut fp = 0u64;
    let n = GetFullPathNameW(
        nt_types::narrow(w.ptr()),
        32800,
        nt_types::narrow(out.addr()),
        nt_types::narrow(addr_of(&mut fp)),
    );
    if n == 0 || n >= 32800 {
        return n;
    }
    let r = base::to_ansi(out.addr(), n as usize, buffer, size as usize) as u32;
    if file_part != 0 {
        write_ptr(file_part, if fp != 0 && r == n { buffer + (fp - out.addr()) / 2 } else { 0 });
    }
    r
}

/// `DWORD GetLongPathNameW(LPCWSTR lpszShortPath, LPWSTR lpszLongPath, DWORD cchBuffer)`:
/// there are no 8.3 names, so an existing path is already long.
#[unsafe(no_mangle)]
pub extern "system" fn GetLongPathNameW(short: Ptr, long: Ptr, size: u32) -> u32 {
    let short = nt_types::wide(short);
    let long = nt_types::wide(long);
    if short == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    if GetFileAttributesW(nt_types::narrow(short)) == INVALID_FILE_ATTRIBUTES {
        return 0;
    }
    base::copy_wide(short, ptr::wcslen(short), long, size as usize) as u32
}

/// `DWORD GetShortPathNameW(LPCWSTR lpszLongPath, LPWSTR lpszShortPath, DWORD cchBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetShortPathNameW(long: Ptr, short: Ptr, size: u32) -> u32 {
    let long = nt_types::wide(long);
    let short = nt_types::wide(short);
    GetLongPathNameW(nt_types::narrow(long), nt_types::narrow(short), size)
}

fn path_a(input: u64, out: u64, size: u32, f: extern "system" fn(Ptr, Ptr, u32) -> u32) -> u32 {
    let Some(w) = Wide::from_ansi(input) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let Some(o) = HeapBlock::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = f(nt_types::narrow(w.ptr()), nt_types::narrow(o.addr()), 32800);
    if n == 0 || n >= 32800 {
        return n;
    }
    base::to_ansi(o.addr(), n as usize, out, size as usize) as u32
}

/// `DWORD GetLongPathNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLongPathNameA(short: Ptr, long: Ptr, size: u32) -> u32 {
    let short = nt_types::wide(short);
    let long = nt_types::wide(long);
    path_a(short, long, size, GetLongPathNameW)
}

/// `DWORD GetShortPathNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetShortPathNameA(long: Ptr, short: Ptr, size: u32) -> u32 {
    let long = nt_types::wide(long);
    let short = nt_types::wide(short);
    path_a(long, short, size, GetShortPathNameW)
}

/// The value of an environment variable, into a heap buffer.
/// A variable named by one of our constants (shorter than 64 units).
fn env_var(name: &str) -> Option<(HeapBlock, usize)> {
    let mut n = [0u16; 64];
    for (i, c) in name.encode_utf16().enumerate() {
        n[i] = c;
    }
    let b = HeapBlock::new(2 * 32768)?;
    let len = crate::env::GetEnvironmentVariableW(nt_types::narrow(addr_of(&mut n)), nt_types::narrow(b.addr()), 32768);
    (len > 0 && len < 32768).then_some((b, len as usize))
}

/// `DWORD GetTempPathW(DWORD nBufferLength, LPWSTR lpBuffer)`: `TMP`,
/// `TEMP`, `USERPROFILE`, then the Windows directory, as a full path with
/// a trailing `\`.
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPathW(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    let found = ["TMP", "TEMP", "USERPROFILE"].iter().find_map(|v| env_var(v));
    let Some(full) = HeapBlock::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = match found {
        Some((b, _)) => GetFullPathNameW(nt_types::narrow(b.addr()), 32799, nt_types::narrow(full.addr()), 0),
        None => GetWindowsDirectoryW(nt_types::narrow(full.addr()), 32799),
    } as usize;
    if n == 0 || n >= 32799 {
        return 0;
    }
    let mut n = n;
    if GuestPtr::<u16>::new(full.addr()).add(n - 1).read() != b'\\' as u16 {
        GuestPtr::<u16>::new(full.addr()).add(n).write(b'\\' as u16);
        n += 1;
    }
    base::copy_wide(full.addr(), n, buffer, size as usize) as u32
}

/// `DWORD GetTempPathA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPathA(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    let Some(w) = HeapBlock::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = GetTempPathW(32800, nt_types::narrow(w.addr()));
    if n == 0 || n >= 32800 {
        return n;
    }
    base::to_ansi(w.addr(), n as usize, buffer, size as usize) as u32
}

/// `DWORD GetTempPath2W(DWORD BufferLength, LPWSTR Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPath2W(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    GetTempPathW(size, nt_types::narrow(buffer))
}

/// `DWORD GetTempPath2A(DWORD BufferLength, LPSTR Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPath2A(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    GetTempPathA(size, nt_types::narrow(buffer))
}

static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);

/// `UINT GetTempFileNameW(LPCWSTR lpPathName, LPCWSTR lpPrefixString, UINT uUnique,
/// LPWSTR lpTempFileName)`: `<path>\<prefix><hex>.tmp` (up to three prefix
/// characters, the low 16 bits of the number in upper-case hex without
/// leading zeros, a lower-case extension, as Windows writes them; the
/// documentation's `.TMP` is not what it does); with `uUnique` 0 the file
/// is created.
#[unsafe(no_mangle)]
pub extern "system" fn GetTempFileNameW(path: Ptr, prefix: Ptr, unique: u32, out: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let prefix = nt_types::wide(prefix);
    let out = nt_types::wide(out);
    let plen = ptr::wcslen(path);
    if plen > 260 - 14 {
        base::set_error(err::BUFFER_OVERFLOW);
        return 0;
    }
    let write_name = |u: u32| {
        let mut at = out;
        ptr::copy(at, path, 2 * plen as u64);
        at += 2 * plen as u64;
        if plen > 0 && GuestPtr::<u16>::new(path).add(plen - 1).read() != b'\\' as u16 {
            ptr::write_u16(at, b'\\' as u16);
            at += 2;
        }
        let pre = if prefix == 0 { 0 } else { ptr::wcslen(prefix).min(3) };
        ptr::copy(at, prefix, 2 * pre as u64);
        at += 2 * pre as u64;
        for shift in [12u32, 8, 4, 0] {
            if u >> shift != 0 || shift == 0 {
                ptr::write_u16(at, b"0123456789ABCDEF"[((u >> shift) & 0xF) as usize] as u16);
                at += 2;
            }
        }
        for c in ".tmp".encode_utf16() {
            ptr::write_u16(at, c);
            at += 2;
        }
        ptr::write_u16(at, 0);
    };
    if unique != 0 {
        write_name(unique & 0xFFFF);
        return unique & 0xFFFF;
    }
    let start = (imports::NtGetTickCount() ^ TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)) & 0xFFFF;
    for i in 0..0x1_0000u32 {
        let u = ((start + i) & 0xFFFF).max(1);
        write_name(u);
        let h = file::CreateFileW(nt_types::narrow(out), acc::GENERIC_WRITE, 0, 0, 1, attribute::NORMAL, 0);
        if h != base::INVALID_HANDLE_VALUE {
            base::close(h);
            return u;
        }
        let e = ptr::last_error();
        if e != err::FILE_EXISTS && e != err::ALREADY_EXISTS {
            return 0;
        }
    }
    0
}

/// `UINT GetTempFileNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempFileNameA(path: Ptr, prefix: Ptr, unique: u32, out: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let prefix = nt_types::wide(prefix);
    let out = nt_types::wide(out);
    let (Some(p), Some(x), Some(o)) = (Wide::from_ansi(path), Wide::from_ansi(prefix), HeapBlock::new(2 * 270)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let r = GetTempFileNameW(nt_types::narrow(p.ptr()), nt_types::narrow(x.ptr()), unique, nt_types::narrow(o.addr()));
    if r != 0 {
        base::to_ansi(o.addr(), ptr::wcslen(o.addr()), out, 260);
    }
    r
}

/// `DWORD GetCurrentDirectoryW(DWORD nBufferLength, LPWSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentDirectoryW(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    imports::RtlGetCurrentDirectory_U(size.saturating_mul(2), buffer) / 2
}

/// `DWORD GetCurrentDirectoryA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentDirectoryA(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    let Some(w) = HeapBlock::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = GetCurrentDirectoryW(32800, nt_types::narrow(w.addr()));
    if n == 0 || n >= 32800 {
        return n;
    }
    base::to_ansi(w.addr(), n as usize, buffer, size as usize) as u32
}

/// `BOOL SetCurrentDirectoryW(LPCWSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentDirectoryW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let mut us = base::unicode_string(name);
    bool_of(imports::RtlSetCurrentDirectory_U(addr_of(&mut us)))
}

/// `BOOL SetCurrentDirectoryA(LPCSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentDirectoryA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => SetCurrentDirectoryW(nt_types::narrow(w.ptr())),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// The Windows directory from `KUSER_SHARED_DATA.NtSystemRoot`.
fn system_root() -> (u64, usize) {
    let kusd = GuestPtr::<KuserSharedData>::new(nt_types::layout::KUSER_SHARED_DATA);
    let at = field!(kusd, KuserSharedData.nt_system_root).addr();
    (at, ptr::wcslen(at))
}

/// `UINT GetWindowsDirectoryW(LPWSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowsDirectoryW(buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    let (at, n) = system_root();
    base::copy_wide(at, n, buffer, size as usize) as u32
}

/// `UINT GetSystemWindowsDirectoryW(LPWSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWindowsDirectoryW(buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    GetWindowsDirectoryW(nt_types::narrow(buffer), size)
}

/// `UINT GetSystemDirectoryW(LPWSTR lpBuffer, UINT uSize)`: `<root>\System32`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDirectoryW(buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    under_root(buffer, size, "\\System32")
}

/// `<root><tail>` into `buffer` of `size` characters, as
/// `GetSystemDirectoryW` gives it.
fn under_root(buffer: u64, size: u32, tail: &str) -> u32 {
    let (at, n) = system_root();
    let mut t = [0u16; 16];
    let mut len = 0;
    for c in tail.encode_utf16() {
        t[len] = c;
        len += 1;
    }
    let tail = &t[..len];
    let total = n + tail.len();
    if total + 1 > size as usize {
        return (total + 1) as u32;
    }
    ptr::copy(buffer, at, 2 * n as u64);
    for (i, &c) in tail.iter().enumerate() {
        GuestPtr::<u16>::new(buffer).add(n + i).write(c);
    }
    GuestPtr::<u16>::new(buffer).add(total).write(0);
    total as u32
}

fn dir_a(buffer: u64, size: u32, f: extern "system" fn(Ptr, u32) -> u32) -> u32 {
    let Some(w) = HeapBlock::new(2 * 300) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = f(nt_types::narrow(w.addr()), 300);
    if n == 0 || n >= 300 {
        return n;
    }
    base::to_ansi(w.addr(), n as usize, buffer, size as usize) as u32
}

/// `UINT GetWindowsDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowsDirectoryA(buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    dir_a(buffer, size, GetWindowsDirectoryW)
}

/// `UINT GetSystemWindowsDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWindowsDirectoryA(buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    dir_a(buffer, size, GetWindowsDirectoryW)
}

/// `UINT GetSystemWow64DirectoryW(LPWSTR lpBuffer, UINT uSize)`:
/// `<root>\SysWOW64` (D1128), from 64-bit and 32-bit code alike.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWow64DirectoryW(buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    under_root(buffer, size, "\\SysWOW64")
}

/// `UINT GetSystemWow64DirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWow64DirectoryA(buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    dir_a(buffer, size, GetSystemWow64DirectoryW)
}

/// `ERROR_BAD_ARGUMENTS`: a machine with no WoW64 folder (D1128).
const BAD_ARGUMENTS: u32 = 160;
/// `IMAGE_FILE_MACHINE_I386`.
const MACHINE_I386: u16 = 0x014C;

/// `UINT GetSystemWow64Directory2W(LPWSTR lpBuffer, UINT uSize, WORD
/// ImageFileMachineType)`: only i386 has one here.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWow64Directory2W(buffer: Ptr, size: u32, machine: u16) -> u32 {
    if machine != MACHINE_I386 {
        return fail(BAD_ARGUMENTS);
    }
    GetSystemWow64DirectoryW(buffer, size)
}

/// `UINT GetSystemWow64Directory2A(LPSTR lpBuffer, UINT uSize, WORD
/// ImageFileMachineType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWow64Directory2A(buffer: Ptr, size: u32, machine: u16) -> u32 {
    if machine != MACHINE_I386 {
        return fail(BAD_ARGUMENTS);
    }
    GetSystemWow64DirectoryA(buffer, size)
}

/// `UINT GetSystemDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDirectoryA(buffer: Ptr, size: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    dir_a(buffer, size, GetSystemDirectoryW)
}

/// `DWORD SearchPathW(LPCWSTR lpPath, LPCWSTR lpFileName, LPCWSTR lpExtension,
/// DWORD nBufferLength, LPWSTR lpBuffer, LPWSTR *lpFilePart)`: with no path,
/// the exe's directory, the current directory, System32, the Windows
/// directory, then `PATH`; in the safe mode of [`SetSearchPathMode`] the
/// current directory comes after the Windows directory.
#[unsafe(no_mangle)]
pub extern "system" fn SearchPathW(path: Ptr, name: Ptr, ext: Ptr, size: u32, buffer: Ptr, file_part: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let name = nt_types::wide(name);
    let ext = nt_types::wide(ext);
    let buffer = nt_types::wide(buffer);
    let file_part = nt_types::wide(file_part);
    let safe = SEARCH_MODE.load(Ordering::Relaxed) & BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE != 0;
    let order = if safe { &STANDARD_SEARCH_ORDER } else { &SEARCH_PATH_ORDER };
    search(path, name, ext, size, buffer, file_part, order)
}

/// The program `CreateProcess` runs for `name`, searched with `ext`: the
/// order is its own (Learn), whatever [`SetSearchPathMode`] says.
pub(crate) fn search_program(name: u64, ext: u64, size: u32, buffer: u64) -> u32 {
    search(0, name, ext, size, buffer, 0, &SEARCH_PATH_ORDER)
}

/// `BASE_SEARCH_PATH_*` (`winbase.h`).
const BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE: u32 = 0x1;
const BASE_SEARCH_PATH_DISABLE_SAFE_SEARCHMODE: u32 = 0x1_0000;
const BASE_SEARCH_PATH_PERMANENT: u32 = 0x8000;

/// The process's `SetSearchPathMode` flags; 0 until it is called: not safe,
/// as `SafeProcessSearchMode` is by default (Learn).
static SEARCH_MODE: AtomicU32 = AtomicU32::new(0);

/// `BOOL SetSearchPathMode(DWORD Flags)` (Learn): the safe or the unsafe
/// mode of `SearchPath`, the safe one permanent if asked. Any other
/// combination is `ERROR_INVALID_PARAMETER`; once permanent, every further
/// call is `ERROR_ACCESS_DENIED` (Learn: for an attempt "to change this
/// setting"; that the same permanent mode set again is refused too is
/// inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetSearchPathMode(flags: u32) -> u32 {
    const PERMANENT: u32 = BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE | BASE_SEARCH_PATH_PERMANENT;
    if !matches!(flags, BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE | BASE_SEARCH_PATH_DISABLE_SAFE_SEARCHMODE | PERMANENT)
    {
        return fail(err::INVALID_PARAMETER);
    }
    let set = SEARCH_MODE.try_update(Ordering::Relaxed, Ordering::Relaxed, |now| {
        (now & BASE_SEARCH_PATH_PERMANENT == 0).then_some(flags)
    });
    if set.is_ok() { TRUE } else { fail(err::ACCESS_DENIED) }
}

/// The full path of the file the bare name `name` names, found in the
/// standard search order (D902: the application directory, System32, the
/// Windows directory, the current directory, then `PATH`), into `buffer`
/// (`size` units): its length, or 0 with `ERROR_FILE_NOT_FOUND` when no
/// directory has it.
pub(crate) fn search_standard(name: u64, size: u32, buffer: u64) -> u32 {
    search(0, name, 0, size, buffer, 0, &STANDARD_SEARCH_ORDER)
}

/// The directory of the process's executable into `out` (`cap` units, no
/// NUL): its length, or 0 when it does not fit.
fn app_dir(out: u64, cap: u32) -> u32 {
    let path = field!(base::params(), RtlUserProcessParameters.image_path_name);
    let img = field!(path, UnicodeString.buffer).read().addr();
    let l = ptr::wcslen(img);
    let cut = (0..l).rev().find(|&i| GuestPtr::<u16>::new(img).add(i).read() == b'\\' as u16).unwrap_or(0);
    if cut >= cap as usize {
        return 0;
    }
    ptr::copy(out, img, 2 * cut as u64);
    cut as u32
}

/// [`SearchPathW`] with `order` as its directories when it has no path.
pub(crate) fn search(
    path: u64,
    name: u64,
    ext: u64,
    size: u32,
    buffer: u64,
    file_part: u64,
    order: &[SearchDir],
) -> u32 {
    if name == 0 || read_u16(name) == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let nlen = ptr::wcslen(name);
    // A name with a path part is looked up as it is.
    let has_path = (0..nlen).any(|i| matches!(GuestPtr::<u16>::new(name).add(i).read(), 0x5C | 0x2F | 0x3A));
    search_with(name, ext, size, buffer, file_part, |try_dir| {
        if has_path {
            return try_dir(name, 0);
        }
        if path != 0 {
            return search_list(path, try_dir);
        }
        search_order(order, try_dir)
    })
}

/// Looks for a file in one directory: its path (`dlen` units), or an empty
/// one for the name as it is. The result length when the file is there.
pub(crate) type TryDir<'a> = &'a dyn Fn(u64, usize) -> Option<u32>;

/// Try the directories of `order`.
pub(crate) fn search_order(order: &[SearchDir], try_dir: TryDir<'_>) -> Option<u32> {
    let Some(dirs) = HeapBlock::new(2 * 1024) else { return Some(fail(err::NOT_ENOUGH_MEMORY)) };
    for &dir in order {
        let n = match dir {
            SearchDir::Application => app_dir(dirs.addr(), 1024),
            SearchDir::Current => GetCurrentDirectoryW(1024, nt_types::narrow(dirs.addr())),
            SearchDir::System => GetSystemDirectoryW(nt_types::narrow(dirs.addr()), 1024),
            SearchDir::Windows => GetWindowsDirectoryW(nt_types::narrow(dirs.addr()), 1024),
            SearchDir::Path => {
                let found = env_var("PATH").and_then(|(b, _)| search_list(b.addr(), try_dir));
                if found.is_some() {
                    return found;
                }
                0
            }
        };
        if n > 0
            && n < 1024
            && let Some(r) = try_dir(dirs.addr(), n as usize)
        {
            return Some(r);
        }
    }
    None
}

/// The full path of `name` (with `ext` when it has no extension) into
/// `buffer`, in the first directory `each` tries that has it.
pub(crate) fn search_with(
    name: u64,
    ext: u64,
    size: u32,
    buffer: u64,
    file_part: u64,
    each: impl FnOnce(TryDir<'_>) -> Option<u32>,
) -> u32 {
    let nlen = ptr::wcslen(name);
    let has_ext = (0..nlen)
        .rev()
        .map(|i| GuestPtr::<u16>::new(name).add(i).read())
        .take_while(|&c| c != b'\\' as u16 && c != b'/' as u16)
        .any(|c| c == b'.' as u16);
    let elen = if ext == 0 || has_ext { 0 } else { ptr::wcslen(ext) };
    let Some(cand) = HeapBlock::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    // Try one directory (`dir`, `dlen` units) and return the result length.
    let try_dir = |dir: u64, dlen: usize| -> Option<u32> {
        if dlen + nlen + elen + 2 >= 32800 {
            return None;
        }
        let mut at = cand.addr();
        ptr::copy(at, dir, 2 * dlen as u64);
        at += 2 * dlen as u64;
        if dlen > 0 && GuestPtr::<u16>::new(dir).add(dlen - 1).read() != b'\\' as u16 {
            ptr::write_u16(at, b'\\' as u16);
            at += 2;
        }
        ptr::copy(at, name, 2 * nlen as u64);
        at += 2 * nlen as u64;
        ptr::copy(at, ext, 2 * elen as u64);
        at += 2 * elen as u64;
        ptr::write_u16(at, 0);
        let a = GetFileAttributesW(nt_types::narrow(cand.addr()));
        if a == INVALID_FILE_ATTRIBUTES || a & attribute::DIRECTORY != 0 {
            return None;
        }
        Some(GetFullPathNameW(
            nt_types::narrow(cand.addr()),
            size,
            nt_types::narrow(buffer),
            nt_types::narrow(file_part),
        ))
    };
    match each(&try_dir) {
        Some(n) => n,
        None => {
            base::set_error(err::FILE_NOT_FOUND);
            0
        }
    }
}

/// Try each `;`-separated directory of the list at `list`.
fn search_list(list: u64, try_dir: TryDir<'_>) -> Option<u32> {
    let n = ptr::wcslen(list);
    let mut start = 0;
    for i in 0..=n {
        if i == n || GuestPtr::<u16>::new(list).add(i).read() == b';' as u16 {
            if i > start
                && let Some(r) = try_dir(list + 2 * start as u64, i - start)
            {
                return Some(r);
            }
            start = i + 1;
        }
    }
    None
}

/// `DWORD SearchPathA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn SearchPathA(path: Ptr, name: Ptr, ext: Ptr, size: u32, buffer: Ptr, file_part: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let name = nt_types::wide(name);
    let ext = nt_types::wide(ext);
    let buffer = nt_types::wide(buffer);
    let file_part = nt_types::wide(file_part);
    let (Some(p), Some(n), Some(e), Some(o)) =
        (Wide::from_ansi(path), Wide::from_ansi(name), Wide::from_ansi(ext), HeapBlock::new(2 * 32800))
    else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let mut fp = 0u64;
    let r = SearchPathW(
        nt_types::narrow(p.ptr()),
        nt_types::narrow(n.ptr()),
        nt_types::narrow(e.ptr()),
        32800,
        nt_types::narrow(o.addr()),
        nt_types::narrow(addr_of(&mut fp)),
    );
    if r == 0 || r >= 32800 {
        return r;
    }
    let a = base::to_ansi(o.addr(), r as usize, buffer, size as usize) as u32;
    if file_part != 0 {
        write_ptr(file_part, if fp != 0 && a == r { buffer + (fp - o.addr()) / 2 } else { 0 });
    }
    a
}

/// `DWORD GetCompressedFileSizeW(LPCWSTR lpFileName, LPDWORD lpFileSizeHigh)`: nothing
/// is compressed, so the size, except for a sparse file: its allocation
/// (D302).
#[unsafe(no_mangle)]
pub extern "system" fn GetCompressedFileSizeW(name: Ptr, high: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let high = nt_types::wide(high);
    match full_attributes(name) {
        Ok(n) => {
            // FILE_NETWORK_OPEN_INFORMATION: AllocationSize, EndOfFile,
            // FileAttributes.
            let v = if (n[6] as u32) & attribute::SPARSE_FILE != 0 { n[4] } else { n[5] };
            if high != 0 {
                write_u32(high, (v >> 32) as u32);
            }
            v as u32
        }
        Err(s) => {
            base::nt_error(s);
            u32::MAX
        }
    }
}

/// `DWORD GetCompressedFileSizeA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCompressedFileSizeA(name: Ptr, high: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let high = nt_types::wide(high);
    match Wide::from_ansi(name) {
        Some(w) => GetCompressedFileSizeW(nt_types::narrow(w.ptr()), nt_types::narrow(high)),
        None => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            u32::MAX
        }
    }
}

/// `BOOL NeedCurrentDirectoryForExePathW(LPCWSTR ExeName)`: TRUE unless the
/// name has a path or `NoDefaultCurrentDirectoryInExePath` is set.
#[unsafe(no_mangle)]
pub extern "system" fn NeedCurrentDirectoryForExePathW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    if (0..ptr::wcslen(name)).any(|i| GuestPtr::<u16>::new(name).add(i).read() == b'\\' as u16) {
        return TRUE;
    }
    (env_var("NoDefaultCurrentDirectoryInExePath").is_none()) as u32
}

/// `BOOL NeedCurrentDirectoryForExePathA(LPCSTR ExeName)`
#[unsafe(no_mangle)]
pub extern "system" fn NeedCurrentDirectoryForExePathA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => NeedCurrentDirectoryForExePathW(nt_types::narrow(w.ptr())),
        None => TRUE,
    }
}

/// `BOOL AreFileApisANSI(void)`
#[unsafe(no_mangle)]
pub extern "system" fn AreFileApisANSI() -> u32 {
    base::FILE_APIS_ANSI.load(Ordering::Relaxed) as u32
}

/// `void SetFileApisToANSI(void)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileApisToANSI() {
    base::FILE_APIS_ANSI.store(true, Ordering::Relaxed)
}

/// `void SetFileApisToOEM(void)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileApisToOEM() {
    base::FILE_APIS_ANSI.store(false, Ordering::Relaxed)
}

/// For the volume functions: a handle on the volume of `root` (a drive
/// root such as `C:\`, or any directory), or the current directory.
pub(crate) fn volume_handle(root: u64) -> Result<u64, u32> {
    let opts = opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    if root != 0 && read_u16(root) != 0 {
        return base::open_dos(root, acc::FILE_READ_ATTRIBUTES, opts);
    }
    let dir = field!(base::params(), RtlUserProcessParameters.current_directory);
    let cwd = field!(field!(dir, Curdir.dos_path), UnicodeString.buffer).read().addr();
    base::open_dos(cwd, acc::FILE_READ_ATTRIBUTES, opts)
}
