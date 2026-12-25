//! Files by path or id, the later forms (D1120): `CreateFile3`,
//! `CreateDirectory2`, `RemoveDirectory2`, `DeleteFile2`, `OpenFileById`
//! and `GetFileInformationByName`.
//!
//! Documented (Learn, the Windows 11 24H2 SDK headers): the prototypes, the
//! structures, and that a path which may not be redirected fails when it
//! leads through a symbolic link or another reparse point. Seen on Windows
//! (run 51620172278, D1158): the errors, but for what the notes on each
//! function name as inferred.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::NtStatus;
use nt_types::abi::Createfile2ExtendedParameters;
use nt_types::file::{
    OBJ_DONT_REPARSE, access as acc, attribute, disposition as d, fs_class, info_class as ic, options as opt, share,
};
use nt_types::{Ptr, SPtr};

use crate::base::{
    self, BuffPtr, FALSE, INVALID_HANDLE_VALUE, IoStatusBlock, NtPath, OBJ_CASE_INSENSITIVE, ObjectAttributes, TRUE,
    UnicodeString, Wide, bool_of, err, fail,
};
use crate::{file, fileops, imports};

/// `FILE_FLAG_DISALLOW_PATH_REDIRECTS`, a flag of `CreateFile3` and
/// `DeleteFile2` only: `CreateFileW` has a security bit there.
const FILE_FLAG_DISALLOW_PATH_REDIRECTS: u32 = 0x0001_0000;
/// `FILE_FLAG_IGNORE_IMPERSONATED_DEVICEMAP`: nothing to ignore, as minwine
/// has one device map.
const FILE_FLAG_IGNORE_IMPERSONATED_DEVICEMAP: u32 = 0x0002_0000;
/// `DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS`, the only `DIRECTORY_FLAGS`.
const DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS: u32 = 1;

/// `INVALID_HANDLE_VALUE`, with the last error set.
fn no_handle(e: u32) -> u64 {
    base::set_error(e);
    INVALID_HANDLE_VALUE
}

/// `NtCreateFile` of `oa`'s object: the handle, or the status.
fn nt_create(
    oa: &mut ObjectAttributes,
    access: u32,
    share: u32,
    disposition: u32,
    options: u32,
    attributes: u32,
) -> Result<u64, u32> {
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let s = imports::NtCreateFile(
        addr_of(&mut h),
        access | acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES,
        addr_of(oa),
        addr_of(&mut iosb),
        0,
        attributes,
        share,
        disposition,
        options,
        0,
        0,
    );
    if s != 0 { Err(s) } else { Ok(h) }
}

/// The DOS path `name` opened itself (a link is not followed at its end)
/// with synchronous I/O and all sharing.
fn open_itself(name: u64, access: u32, options: u32, attributes: u32) -> Result<u64, u32> {
    let mut p = NtPath::new(name)?;
    let mut oa = ObjectAttributes::new(addr_of(&mut p.us), OBJ_CASE_INSENSITIVE | attributes);
    let options =
        options | opt::FILE_OPEN_REPARSE_POINT | opt::FILE_OPEN_FOR_BACKUP_INTENT | opt::FILE_SYNCHRONOUS_IO_NONALERT;
    nt_create(&mut oa, access, share::VALID, d::FILE_OPEN, options, 0)
}

/// The object attribute of a `DISALLOW_PATH_REDIRECTS` flag.
fn redirects(disallowed: bool) -> u32 {
    if disallowed { OBJ_DONT_REPARSE } else { 0 }
}

/// `ERROR_BAD_ARGUMENTS`.
const ERROR_BAD_ARGUMENTS: u32 = 160;

/// `HANDLE CreateFile3(LPCWSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode,
/// DWORD dwCreationDisposition, LPCREATEFILE3_EXTENDED_PARAMETERS pCreateExParams)`:
/// `CreateFile2` with the two path flags. The structure has
/// `CREATEFILE2_EXTENDED_PARAMETERS`' layout. Seen (D1158): a `dwSize` of 7
/// is `ERROR_INVALID_PARAMETER`. `FILE_FLAG_DISALLOW_PATH_REDIRECTS` is
/// `ERROR_BAD_ARGUMENTS` through a link and, against Learn, without one too
/// (native run 51756426351, `create3-disallowed-no-link`, D1261), where
/// `DeleteFile2` takes the flag. Observed for relative paths of files that
/// are there; that every call with the flag fails so is inferred. A size above
/// the structure's is accepted (observed in 32-bit code).
#[unsafe(no_mangle)]
pub extern "system" fn CreateFile3(name: Ptr, access: u32, share: u32, creation: u32, ex: Ptr) -> u64 {
    let ex = nt_types::wide(ex);
    let ex = GuestPtr::<Createfile2ExtendedParameters>::new(ex);
    let (attributes, flags, sa) = if ex.is_null() {
        (0, 0, 0)
    } else {
        let size = field!(ex, Createfile2ExtendedParameters.size).read();
        if (size as usize) < size_of::<Createfile2ExtendedParameters>() {
            return no_handle(err::INVALID_PARAMETER);
        }
        (
            field!(ex, Createfile2ExtendedParameters.file_attributes).read(),
            field!(ex, Createfile2ExtendedParameters.file_flags).read(),
            field!(ex, Createfile2ExtendedParameters.security_attributes).read(),
        )
    };
    let path = FILE_FLAG_DISALLOW_PATH_REDIRECTS | FILE_FLAG_IGNORE_IMPERSONATED_DEVICEMAP;
    if flags & FILE_FLAG_DISALLOW_PATH_REDIRECTS != 0 {
        return no_handle(ERROR_BAD_ARGUMENTS);
    }
    file::CreateFileW(name, access, share, sa, creation, attributes | flags & !path, 0)
}

/// `HANDLE CreateDirectory2W(LPCWSTR lpPathName, DWORD dwDesiredAccess, DWORD dwShareMode,
/// DIRECTORY_FLAGS DirectoryFlags, LPSECURITY_ATTRIBUTES lpSecurityAttributes)`:
/// the new directory's handle, or `INVALID_HANDLE_VALUE` (Learn's example
/// checks for that one; its return section speaks of zero). The handle is
/// for synchronous I/O, so `access` must name `SYNCHRONIZE` itself: with
/// `GENERIC_READ` alone the run got `ERROR_INVALID_PARAMETER` for a new and
/// an existing directory alike (the reason is inferred; Learn's example
/// passes `FILE_LIST_DIRECTORY | SYNCHRONIZE`). In native run 51756426351
/// (`directory2-sync-*`, D1261) `DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS`,
/// against Learn, is that error too, through a link and without one, and an
/// undefined flag is not looked at.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectory2W(name: Ptr, access: u32, share: u32, flags: u32, sa: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    if flags & DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS != 0 || access & acc::SYNCHRONIZE == 0 {
        return no_handle(err::INVALID_PARAMETER);
    }
    let options = opt::FILE_DIRECTORY_FILE | opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    let made = NtPath::new(name).and_then(|mut p| {
        let lookup = OBJ_CASE_INSENSITIVE | base::inherit(sa);
        let mut oa = ObjectAttributes::new(addr_of(&mut p.us), lookup);
        nt_create(&mut oa, access, share, d::FILE_CREATE, options, attribute::NORMAL)
    });
    match made {
        Ok(h) => h,
        Err(s) => {
            base::nt_error(s);
            INVALID_HANDLE_VALUE
        }
    }
}

/// `HANDLE CreateDirectory2A(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectory2A(name: Ptr, access: u32, share: u32, flags: u32, sa: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    match Wide::from_ansi(name) {
        Some(w) => CreateDirectory2W(nt_types::narrow(w.ptr()), access, share, flags, nt_types::narrow(sa)),
        None => no_handle(err::NOT_ENOUGH_MEMORY),
    }
}

/// Delete the file or the directory `name`, never a link's target.
fn delete(name: u64, directory: bool, disallow: bool) -> u32 {
    let kind = if directory { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
    let h = match open_itself(name, acc::DELETE, kind, redirects(disallow)) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let s = fileops::mark_deleted(h);
    base::close(h);
    bool_of(s)
}

/// `BOOL RemoveDirectory2W(LPCWSTR lpPathName, DIRECTORY_FLAGS DirectoryFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectory2W(name: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    if flags & !DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    delete(name, true, flags != 0)
}

/// `BOOL RemoveDirectory2A(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectory2A(name: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => RemoveDirectory2W(nt_types::narrow(w.ptr()), flags),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL DeleteFile2W(LPCWSTR lpFileName, DWORD Flags)`. Undefined flags are
/// not refused before the file is looked up (seen: a missing file with flag
/// 1 is `ERROR_FILE_NOT_FOUND`); that they are ignored is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFile2W(name: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    delete(name, false, flags & FILE_FLAG_DISALLOW_PATH_REDIRECTS != 0)
}

/// `BOOL DeleteFile2A(...)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFile2A(name: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    match Wide::from_ansi(name) {
        Some(w) => DeleteFile2W(nt_types::narrow(w.ptr()), flags),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// `FILE_ID_DESCRIPTOR`: `id` is a file id (8 bytes), an object id or a
    /// 128-bit file id, by `kind`.
    #[repr(C)]
    struct FileIdDescriptor {
        size: u32 = 0,
        kind: u32 = 4,
        id: [u8; 16] = 8,
    }
}

/// `HANDLE OpenFileById(HANDLE hVolumeHint, LPFILE_ID_DESCRIPTOR lpFileId, DWORD dwDesiredAccess,
/// DWORD dwShareMode, LPSECURITY_ATTRIBUTES lpSecurityAttributes, DWORD dwFlagsAndAttributes)`.
/// Only an id this process was given is found (D1120). A `dwSize` of 5 is
/// `ERROR_INVALID_PARAMETER` (seen, D1158); one above the structure's is
/// accepted (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OpenFileById(volume: SPtr, id: Ptr, access: u32, share: u32, sa: Ptr, flags: u32) -> u64 {
    let volume = nt_types::wide_s(volume);
    let id = nt_types::wide(id);
    let sa = nt_types::wide(sa);
    let id = GuestPtr::<FileIdDescriptor>::new(id);
    if id.is_null() || (field!(id, FileIdDescriptor.size).read() as usize) < size_of::<FileIdDescriptor>() {
        return no_handle(err::INVALID_PARAMETER);
    }
    // FileIdType; ObjectIdType and ExtendedFileIdType.
    let length = match field!(id, FileIdDescriptor.kind).read() {
        0 => 8,
        1 | 2 => 16,
        _ => return no_handle(err::INVALID_PARAMETER),
    };
    let mut name =
        UnicodeString { length, maximum_length: length, buffer: BuffPtr::new(field!(id, FileIdDescriptor.id).addr()) };
    let mut oa = ObjectAttributes::new(addr_of(&mut name), OBJ_CASE_INSENSITIVE | base::inherit(sa));
    oa.root_directory = nt_types::narrow(volume);
    let (options, extra) = file::create_options(flags);
    let options = options | opt::FILE_OPEN_BY_FILE_ID;
    match nt_create(&mut oa, access | extra, share, d::FILE_OPEN, options, 0) {
        Ok(h) => h,
        Err(s) => {
            base::nt_error(s);
            INVALID_HANDLE_VALUE
        }
    }
}

/// `BOOL GetFileInformationByName(PCWSTR FileName, FILE_INFO_BY_NAME_CLASS FileInformationClass,
/// PVOID FileInfoBuffer, ULONG FileInfoBufferSize)`: the four classes of the
/// SDK. The file itself is described, not what a link leads to. Seen
/// (D1158): a short buffer is `ERROR_BAD_LENGTH`, `EffectiveAccess` is every
/// right, and `FileCaseSensitiveByNameInfo` is `ERROR_ACCESS_DENIED` for a
/// directory and a file alike. Inferred: the `Lx*` members are 0 (no WSL
/// metadata), and a missing file's error comes before that refusal.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileInformationByName(name: Ptr, class: u32, info: Ptr, size: u32) -> u32 {
    let name = nt_types::wide(name);
    let info = nt_types::wide(info);
    // FileStatByNameInfo, FileStatLxByNameInfo, FileCaseSensitiveByNameInfo
    // and FileStatBasicByNameInfo.
    let need = match class {
        0 => 72,
        1 => 96,
        2 => 4,
        3 => 104,
        _ => return fail(err::INVALID_PARAMETER),
    };
    if size < need {
        return bool_of(NtStatus::INFO_LENGTH_MISMATCH.to_raw());
    }
    let h = match open_itself(name, 0, 0, 0) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let stat = if class == 2 { Err(NtStatus::ACCESS_DENIED.to_raw()) } else { stat(h, class) };
    base::close(h);
    match stat {
        Ok(mut stat) => {
            ptr::copy(info, addr_of(&mut stat), need as u64);
            TRUE
        }
        Err(s) => {
            bool_of(s);
            FALSE
        }
    }
}

/// The information of `class` about the file open as `h`, as the bytes of
/// `FILE_STAT_INFORMATION` and the like: `FileId`, the creation, access,
/// write and change times, `AllocationSize`, `EndOfFile`, `FileAttributes`,
/// `ReparseTag`, `NumberOfLinks`, then what each class has of its own.
fn stat(h: u64, class: u32) -> Result<[u64; 13], u32> {
    let query = |nt: u32, out: u64, len: u32| {
        let mut iosb = IoStatusBlock::default();
        let s = imports::NtQueryInformationFile(h, addr_of(&mut iosb), out, len, nt);
        // FileAllInformation's name is cut.
        if s != 0 && s != NtStatus::BUFFER_OVERFLOW.to_raw() { Err(s) } else { Ok(()) }
    };
    let pair = |low: u32, high: u32| low as u64 | (high as u64) << 32;
    // FILE_ALL_INFORMATION: the four times, the attributes, the allocation,
    // the size, the links and the file id, 8 bytes apart.
    let mut all = [0u64; 16];
    query(ic::FILE_ALL_INFORMATION, addr_of(&mut all), 128)?;
    let mut tag = [0u32; 2];
    query(ic::FILE_ATTRIBUTE_TAG_INFORMATION, addr_of(&mut tag), 8)?;
    let mut out = [0u64; 13];
    out[0] = all[8];
    out[1..5].copy_from_slice(&all[..4]);
    out[5..7].copy_from_slice(&all[5..7]);
    out[7] = pair(tag[0], tag[1]);
    let links = all[7] as u32;
    if class != 3 {
        out[8] = pair(links, acc::FILE_ALL_ACCESS);
        return Ok(out);
    }
    let mut device = [0u32; 2];
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryVolumeInformationFile(h, addr_of(&mut iosb), addr_of(&mut device), 8, fs_class::DEVICE);
    if s != 0 {
        return Err(s);
    }
    out[8] = pair(links, device[0]);
    out[9] = device[1] as u64;
    // FILE_ID_INFORMATION: the volume's serial number, the 128-bit id.
    let mut id = [0u64; 3];
    query(ic::FILE_ID_INFORMATION, addr_of(&mut id), 24)?;
    out[10..].copy_from_slice(&id);
    Ok(out)
}
