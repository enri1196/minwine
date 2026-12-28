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
use nt_types::abi::{
    BuffPtr, Createfile2ExtendedParameters, IoStatusBlock, ObjectAttributes, SecurityAttributes, UnicodeString,
};
use nt_types::file::{
    OBJ_DONT_REPARSE, access as acc, attribute, disposition as d, info_class as ic, options as opt, share,
};
use nt_types::narrow;

use crate::answer::*;
use crate::file::{self, Extended};
use crate::handle::FileHandle;
use crate::nt::{self, OBJ_CASE_INSENSITIVE, imports as ntdll};
use crate::ptr::GuestPtr;
use crate::text::Char;

/// `FILE_FLAG_DISALLOW_PATH_REDIRECTS`, a flag of `CreateFile3` and
/// `DeleteFile2` only: `CreateFileW` has a security bit there.
const FILE_FLAG_DISALLOW_PATH_REDIRECTS: u32 = 0x0001_0000;
/// `FILE_FLAG_IGNORE_IMPERSONATED_DEVICEMAP`: nothing to ignore, as minwine
/// has one device map.
const FILE_FLAG_IGNORE_IMPERSONATED_DEVICEMAP: u32 = 0x0002_0000;
/// `DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS`, the only `DIRECTORY_FLAGS`.
const DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS: u32 = 1;

/// What the opens here ask for beside what the program does.
const ALWAYS: u32 = acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES;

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
pub extern "system" fn CreateFile3(
    name: GuestPtr<u16>,
    access: u32,
    share: u32,
    creation: u32,
    parameters: GuestPtr<Createfile2ExtendedParameters>,
) -> FileHandle {
    if !parameters.is_null() {
        let size = field!(parameters, Createfile2ExtendedParameters.size).read();
        if (size as usize) < size_of::<Createfile2ExtendedParameters>() {
            return or_invalid(Err(Win32::INVALID_PARAMETER));
        }
    }
    let Extended { attributes, flags, security } = Extended::of(parameters);
    if flags & FILE_FLAG_DISALLOW_PATH_REDIRECTS != 0 {
        return or_invalid(Err(BAD_ARGUMENTS));
    }
    let flags = attributes | flags & !FILE_FLAG_IGNORE_IMPERSONATED_DEVICEMAP;
    file::create_file(name, access, share, security, creation, flags)
}

/// A new directory, as [`CreateDirectory2W`] says.
fn create_directory<T: Char>(
    name: GuestPtr<T>,
    access: u32,
    share: u32,
    flags: u32,
    security: GuestPtr<SecurityAttributes>,
) -> R<FileHandle> {
    if flags & DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS != 0 || access & acc::SYNCHRONIZE == 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let new = nt::Create {
        access: access | ALWAYS,
        attributes: attribute::NORMAL,
        share,
        disposition: d::FILE_CREATE,
        options: opt::FILE_DIRECTORY_FILE | opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_OPEN_FOR_BACKUP_INTENT,
    };
    let lookup = OBJ_CASE_INSENSITIVE | nt::inherit(security);
    let (directory, _) = new.file(&mut T::path(name)?.attributes(lookup)).map_err(of_status)?;
    Ok(directory.into_handle())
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
pub extern "system" fn CreateDirectory2W(
    name: GuestPtr<u16>,
    access: u32,
    share: u32,
    flags: u32,
    security: GuestPtr<SecurityAttributes>,
) -> FileHandle {
    or_invalid(create_directory(name, access, share, flags, security))
}

/// `HANDLE CreateDirectory2A(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectory2A(
    name: GuestPtr<u8>,
    access: u32,
    share: u32,
    flags: u32,
    security: GuestPtr<SecurityAttributes>,
) -> FileHandle {
    or_invalid(create_directory(name, access, share, flags, security))
}

/// Delete the file or the directory `name` itself, never a link's target; `direct`
/// refuses a path that leads through a link.
fn delete<T: Char>(name: GuestPtr<T>, directory: bool, direct: bool) -> R<()> {
    let kind = if directory { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
    let open = nt::Create {
        access: acc::DELETE | ALWAYS,
        attributes: 0,
        share: share::VALID,
        disposition: d::FILE_OPEN,
        options: kind
            | opt::FILE_OPEN_REPARSE_POINT
            | opt::FILE_OPEN_FOR_BACKUP_INTENT
            | opt::FILE_SYNCHRONOUS_IO_NONALERT,
    };
    let lookup = OBJ_CASE_INSENSITIVE | if direct { OBJ_DONT_REPARSE } else { 0 };
    let (file, _) = open.file(&mut T::path(name)?.attributes(lookup)).map_err(of_status)?;
    check(nt::mark_deleted(&file))
}

fn remove_directory<T: Char>(name: GuestPtr<T>, flags: u32) -> R<()> {
    if flags & !DIRECTORY_FLAGS_DISALLOW_PATH_REDIRECTS != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    delete(name, true, flags != 0)
}

/// `BOOL RemoveDirectory2W(LPCWSTR lpPathName, DIRECTORY_FLAGS DirectoryFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectory2W(name: GuestPtr<u16>, flags: u32) -> u32 {
    boolean(remove_directory(name, flags))
}

/// `BOOL RemoveDirectory2A(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectory2A(name: GuestPtr<u8>, flags: u32) -> u32 {
    boolean(remove_directory(name, flags))
}

/// `BOOL DeleteFile2W(LPCWSTR lpFileName, DWORD Flags)`. Undefined flags are
/// not refused before the file is looked up (seen: a missing file with flag
/// 1 is `ERROR_FILE_NOT_FOUND`); that they are ignored is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFile2W(name: GuestPtr<u16>, flags: u32) -> u32 {
    boolean(delete(name, false, flags & FILE_FLAG_DISALLOW_PATH_REDIRECTS != 0))
}

/// `BOOL DeleteFile2A(...)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFile2A(name: GuestPtr<u8>, flags: u32) -> u32 {
    boolean(delete(name, false, flags & FILE_FLAG_DISALLOW_PATH_REDIRECTS != 0))
}

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// `FILE_ID_DESCRIPTOR`: `id` is a file id (8 bytes), an object id or a
    /// 128-bit file id, by `kind`.
    #[derive(Clone, Copy)]
    #[repr(C)]
    pub struct FileIdDescriptor {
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
pub extern "system" fn OpenFileById(
    volume: FileHandle,
    id: GuestPtr<FileIdDescriptor>,
    access: u32,
    share: u32,
    security: GuestPtr<SecurityAttributes>,
    flags: u32,
) -> FileHandle {
    let open = || {
        if (field!(given(id)?, FileIdDescriptor.size).read() as usize) < size_of::<FileIdDescriptor>() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let mut id = id.read();
        // FileIdType; ObjectIdType and ExtendedFileIdType.
        let length = match id.kind {
            0 => 8,
            1 | 2 => 16,
            _ => return Err(Win32::INVALID_PARAMETER),
        };
        let buffer = BuffPtr::new(GuestPtr::of(&mut id.id).addr());
        let mut name = UnicodeString { length, maximum_length: length, buffer };
        let lookup = OBJ_CASE_INSENSITIVE | nt::inherit(security);
        let mut attributes = ObjectAttributes::new(GuestPtr::of(&mut name).addr(), lookup);
        attributes.root_directory = narrow(volume.wide());
        let (options, extra) = file::create_options(flags);
        let open = nt::Create {
            access: access | extra | ALWAYS,
            attributes: 0,
            share,
            disposition: d::FILE_OPEN,
            options: options | opt::FILE_OPEN_BY_FILE_ID,
        };
        open.file(&mut attributes).map(|(file, _)| file.into_handle()).map_err(of_status)
    };
    or_invalid(open())
}

/// `BOOL GetFileInformationByName(PCWSTR FileName, FILE_INFO_BY_NAME_CLASS FileInformationClass,
/// PVOID FileInfoBuffer, ULONG FileInfoBufferSize)`: the four classes of the
/// SDK, from `NtQueryInformationByName`, whose notes hold here (D1301). Seen
/// (D1158): a short buffer is `ERROR_BAD_LENGTH`.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileInformationByName(name: GuestPtr<u16>, class: u32, info: GuestPtr<u8>, size: u32) -> u32 {
    let class = match class {
        0 => ic::FILE_STAT_INFORMATION,
        1 => ic::FILE_STAT_LX_INFORMATION,
        2 => ic::FILE_CASE_SENSITIVE_INFORMATION,
        3 => ic::FILE_STAT_BASIC_INFORMATION,
        _ => return boolean(Err(Win32::INVALID_PARAMETER)),
    };
    boolean(u16::path(name).and_then(|mut path| {
        let (mut attributes, mut iosb) = (path.attributes(OBJ_CASE_INSENSITIVE), IoStatusBlock::default());
        let (name, iosb) = (GuestPtr::of(&mut attributes), GuestPtr::of(&mut iosb));
        check(ntdll::NtQueryInformationByName(name, iosb, info, size, class))
    }))
}
