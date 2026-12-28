//! Symbolic links: `CreateSymbolicLinkW` and `CreateSymbolicLinkA` (M11,
//! D833).
//!
//! The link is a new, empty file or directory opened as a reparse point,
//! given `IO_REPARSE_TAG_SYMLINK` data by `FSCTL_SET_REPARSE_POINT`. The
//! NT layer stores it as a marked host symlink (D833); it checks no
//! privilege (D89). The privilege rule is kernelbase's, as below.

use nt_types::NtStatus;
use nt_types::abi::SymlinkReparseHeader;
use nt_types::file::{access as acc, attribute, disposition as d, info_class as ic, options as opt};
use nt_types::narrow;

use crate::answer::*;
use crate::handle::Handle;
use crate::io::Control;
use crate::nt::{self, CURRENT_PROCESS, NtPath, OBJ_CASE_INSENSITIVE, TokenPrivileges, imports as ntdll};
use crate::owned::Owned;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::*;
use crate::touch;

/// `SYMBOLIC_LINK_FLAG_DIRECTORY`, `SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE`.
const FLAG_DIRECTORY: u32 = 0x1;
const FLAG_ALLOW_UNPRIVILEGED_CREATE: u32 = 0x2;
/// `IO_REPARSE_TAG_SYMLINK`, `SYMLINK_FLAG_RELATIVE`.
const TAG_SYMLINK: u32 = 0xA000_000C;
const SYMLINK_FLAG_RELATIVE: u32 = 1;
/// `FSCTL_SET_REPARSE_POINT`.
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
/// The symbolic link part of the data before the names (two offsets, two lengths,
/// the flags), which the data's length counts.
const SYMLINK_HEADER: usize = 12;
/// `SE_CREATE_SYMBOLIC_LINK_PRIVILEGE` (LUID 35), `SE_PRIVILEGE_ENABLED`.
const SE_CREATE_SYMBOLIC_LINK: u32 = 35;
const SE_PRIVILEGE_ENABLED: u32 = 0x2;
/// `TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY`.
const TOKEN_ADJUST_QUERY: u32 = 0x20 | 0x8;
/// `RtlPathTypeUncAbsolute`, `RtlPathTypeDriveAbsolute`,
/// `RtlPathTypeLocalDevice`: the targets that become NT paths.
const PATH_UNC_ABSOLUTE: u32 = 1;
const PATH_DRIVE_ABSOLUTE: u32 = 2;
const PATH_LOCAL_DEVICE: u32 = 6;
/// `HKEY_LOCAL_MACHINE`, `RRF_RT_REG_DWORD`.
const HKLM: u32 = 0x8000_0002;
const RRF_RT_REG_DWORD: u32 = 0x10;

/// Developer mode: `HKLM\...\AppModelUnlock`, `AllowDevelopmentWithoutDevLicense`.
static APP_MODEL_UNLOCK: [u16; 57] = nt::units("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock\0");
static ALLOW_DEVELOPMENT: [u16; 34] = nt::units("AllowDevelopmentWithoutDevLicense\0");

/// Does the process token hold `SeCreateSymbolicLinkPrivilege`? Asked by
/// enabling it: `STATUS_NOT_ALL_ASSIGNED` is "not held". A privilege that
/// was held but disabled is disabled again (D833).
fn privilege_held() -> bool {
    let mut token = Handle::NULL;
    if !ntdll::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_ADJUST_QUERY, GuestPtr::of(&mut token)).is_success() {
        return false;
    }
    let token = Owned::new(token);
    let mut want = TokenPrivileges { count: 1, luid: [SE_CREATE_SYMBOLIC_LINK, 0], attributes: SE_PRIVILEGE_ENABLED };
    let (mut previous, mut needed) = (TokenPrivileges::default(), 0);
    let size = size_of::<TokenPrivileges>() as u32;
    let (new, old, needed) = (GuestPtr::of(&mut want), GuestPtr::of(&mut previous), GuestPtr::of(&mut needed));
    let held = ntdll::NtAdjustPrivilegesToken(token.handle(), 0, new, size, old, needed) == NtStatus::SUCCESS;
    if held && old.read().count == 1 {
        ntdll::NtAdjustPrivilegesToken(token.handle(), 0, old, size, GuestPtr::null(), GuestPtr::null());
    }
    held
}

/// Is developer mode on (`AllowDevelopmentWithoutDevLicense` a nonzero
/// DWORD)?
fn developer_mode() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let r = crate::registry::RegGetValueW(
        narrow(HKLM.into()),
        ptr::start_of(&APP_MODEL_UNLOCK).arg(),
        ptr::start_of(&ALLOW_DEVELOPMENT).arg(),
        RRF_RT_REG_DWORD,
        0,
        GuestPtr::of(&mut value).arg(),
        GuestPtr::of(&mut size).arg(),
    );
    r == Win32::SUCCESS.0 && value != 0
}

/// The `REPARSE_DATA_BUFFER` of a symbolic link: the print name first,
/// the substitute name right after it, no NUL between (run 48995863837).
fn reparse_buffer(substitute: GuestSlice<u16>, print: GuestSlice<u16>, relative: bool) -> R<Bytes> {
    let names = print.byte_len() + substitute.byte_len();
    // Its length has 16 bits, and what each name has is less.
    let length = u16::try_from(SYMLINK_HEADER + names).map_err(|_| Win32::INVALID_PARAMETER)?;
    let print_length = print.byte_len() as u16;
    let header = size_of::<SymlinkReparseHeader>();
    let mut buffer = with_room(header + names)?;
    buffer.resize(header, 0);
    ptr::start_of_mut(&mut buffer).cast().write(SymlinkReparseHeader {
        tag: TAG_SYMLINK,
        data_length: length,
        substitute_name_offset: print_length,
        substitute_name_length: substitute.byte_len() as u16,
        print_name_length: print_length,
        flags: if relative { SYMLINK_FLAG_RELATIVE } else { 0 },
        ..Default::default()
    });
    buffer.extend(print.iter().chain(substitute.iter()).flat_map(u16::to_le_bytes));
    Ok(buffer)
}

/// Make the link, as [`CreateSymbolicLinkW`] says.
fn create<T: Char>(link: GuestPtr<T>, target: GuestPtr<T>, flags: u32) -> R<()> {
    named(given(link)?)?;
    given(target)?;
    if !privilege_held() && !(flags & FLAG_ALLOW_UNPRIVILEGED_CREATE != 0 && developer_mode()) {
        return Err(PRIVILEGE_NOT_HELD);
    }
    touch!(link, target);
    // The target is looked at more than once: it is a copy.
    let target = Text::new(target)?;
    let print = GuestSlice::new(target.ptr(), target.units().len());
    let mut path = T::path(link)?;
    // The substitute name: an absolute target's NT path, or the target.
    let absolute = !print.is_empty()
        && matches!(
            ntdll::RtlDetermineDosPathNameType_U(target.ptr()),
            PATH_UNC_ABSOLUTE | PATH_DRIVE_ABSOLUTE | PATH_LOCAL_DEVICE
        );
    let of_nt = if absolute { Some(NtPath::new(target.ptr()).map_err(of_status)?) } else { None };
    let mut buffer = reparse_buffer(of_nt.as_ref().map_or(print, NtPath::text), print, !absolute)?;

    let kind = if flags & FLAG_DIRECTORY != 0 { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
    let new = nt::Create {
        access: acc::DELETE | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE,
        attributes: attribute::NORMAL,
        share: 0,
        disposition: d::FILE_CREATE,
        options: kind | opt::FILE_OPEN_REPARSE_POINT | opt::FILE_SYNCHRONOUS_IO_NONALERT,
    };
    let (file, _) = new.file(&mut path.attributes(OBJ_CASE_INSENSITIVE)).map_err(of_status)?;
    let input = GuestSlice::new(ptr::start_of_mut(&mut buffer), buffer.len());
    let (status, _) = Control { input, ..Control::new(file.handle(), FSCTL_SET_REPARSE_POINT) }.wait();
    if !status.is_success() {
        // Not left behind: the new, empty name goes.
        file.set(ic::FILE_DISPOSITION_INFORMATION, 1u8);
    }
    check(status)
}

/// `BOOLEAN` of a result, the last error 0 for a success.
fn answered(r: R<()>) -> u8 {
    set_last(r.err().unwrap_or(Win32::SUCCESS));
    r.is_ok().into()
}

/// `BOOLEAN CreateSymbolicLinkW(LPCWSTR lpSymlinkFileName, LPCWSTR
/// lpTargetFileName, DWORD dwFlags)` (D833, run 48995863837).
///
/// - NULL names: `ERROR_INVALID_PARAMETER`.
/// - Without `SeCreateSymbolicLinkPrivilege` held, only
///   `SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE` with developer mode on
///   creates; otherwise `ERROR_PRIVILEGE_NOT_HELD`, before the name is
///   looked at. Other flag bits are ignored.
/// - `SYMBOLIC_LINK_FLAG_DIRECTORY` makes a directory link, whatever the
///   target is.
/// - A drive-absolute, UNC or device target is stored as its NT path with
///   flags 0; any other as given, with `SYMLINK_FLAG_RELATIVE`.
/// - An existing name is `ERROR_ALREADY_EXISTS`, a missing parent
///   `ERROR_PATH_NOT_FOUND`, an empty target `ERROR_INVALID_REPARSE_DATA`
///   (the link is not left behind). Success sets the last error to 0.
#[unsafe(no_mangle)]
pub extern "system" fn CreateSymbolicLinkW(link: GuestPtr<u16>, target: GuestPtr<u16>, flags: u32) -> u8 {
    answered(create(link, target, flags))
}

/// `BOOLEAN CreateSymbolicLinkA(LPCSTR lpSymlinkFileName, LPCSTR
/// lpTargetFileName, DWORD dwFlags)`: both names in the ANSI code page (D314).
#[unsafe(no_mangle)]
pub extern "system" fn CreateSymbolicLinkA(link: GuestPtr<u8>, target: GuestPtr<u8>, flags: u32) -> u8 {
    answered(create(link, target, flags))
}
