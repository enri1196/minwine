//! Symbolic links: `CreateSymbolicLinkW` and `CreateSymbolicLinkA` (M11,
//! D833).
//!
//! The link is a new, empty file or directory opened as a reparse point,
//! given `IO_REPARSE_TAG_SYMLINK` data by `FSCTL_SET_REPARSE_POINT`. The
//! NT layer stores it as a marked host symlink (D833); it checks no
//! privilege (D89). The privilege rule is kernelbase's, as below.

use alloc::vec::Vec;
use core::mem::size_of;

use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::NtStatus;
use nt_types::abi::SymlinkReparseHeader;
use nt_types::file::{access as acc, attribute, disposition as d, info_class as ic, options as opt};

use crate::base::{self, IoStatusBlock, NtPath, OBJ_CASE_INSENSITIVE, ObjectAttributes, Wide, err};
use crate::imports::{self, ProcessHeap};
use nt_types::Ptr;

/// `SYMBOLIC_LINK_FLAG_DIRECTORY`, `SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE`.
const FLAG_DIRECTORY: u32 = 0x1;
const FLAG_ALLOW_UNPRIVILEGED_CREATE: u32 = 0x2;
/// `IO_REPARSE_TAG_SYMLINK`, `SYMLINK_FLAG_RELATIVE`.
const TAG_SYMLINK: u32 = 0xA000_000C;
const SYMLINK_FLAG_RELATIVE: u32 = 1;
/// `FSCTL_SET_REPARSE_POINT`.
const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
/// The reparse header (tag, data length, reserved) and the symbolic link
/// part before the names (two offsets, two lengths, the flags).
const HEADER: usize = 8;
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
const HKLM: u64 = 0x8000_0002;
const RRF_RT_REG_DWORD: u32 = 0x10;

const fn wide<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() + 1 == N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

/// Developer mode: `HKLM\...\AppModelUnlock`, `AllowDevelopmentWithoutDevLicense`.
static APP_MODEL_UNLOCK: [u16; 57] = wide("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock");
static ALLOW_DEVELOPMENT: [u16; 34] = wide("AllowDevelopmentWithoutDevLicense");

/// `TOKEN_PRIVILEGES` of one privilege: the count, the LUID, the attributes.
#[repr(C)]
#[derive(Default)]
struct OnePrivilege {
    count: u32,
    luid: [u32; 2],
    attributes: u32,
}

/// Does the process token hold `SeCreateSymbolicLinkPrivilege`? Asked by
/// enabling it: `STATUS_NOT_ALL_ASSIGNED` is "not held". A privilege that
/// was held but disabled is disabled again (D833).
fn privilege_held() -> bool {
    let mut token = 0u64;
    if !NtStatus(imports::NtOpenProcessToken(base::CURRENT_PROCESS, TOKEN_ADJUST_QUERY, addr_of(&mut token)))
        .is_success()
    {
        return false;
    }
    let mut want = OnePrivilege { count: 1, luid: [SE_CREATE_SYMBOLIC_LINK, 0], attributes: SE_PRIVILEGE_ENABLED };
    let mut previous = OnePrivilege::default();
    let mut need = 0u32;
    let size = size_of::<OnePrivilege>() as u32;
    let s = imports::NtAdjustPrivilegesToken(
        token,
        0,
        addr_of(&mut want),
        size,
        addr_of(&mut previous),
        addr_of(&mut need),
    );
    let held = s == NtStatus::SUCCESS.to_raw();
    if held && previous.count == 1 {
        imports::NtAdjustPrivilegesToken(token, 0, addr_of(&mut previous), size, 0, 0);
    }
    base::close(token);
    held
}

/// Is developer mode on (`AllowDevelopmentWithoutDevLicense` a nonzero
/// DWORD)?
fn developer_mode() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let r = crate::registry::RegGetValueW(
        nt_types::narrow(HKLM),
        nt_types::narrow(APP_MODEL_UNLOCK.as_ptr() as u64),
        nt_types::narrow(ALLOW_DEVELOPMENT.as_ptr() as u64),
        RRF_RT_REG_DWORD,
        0,
        nt_types::narrow(addr_of(&mut value)),
        nt_types::narrow(addr_of(&mut size)),
    );
    r == err::SUCCESS && value != 0
}

/// The `REPARSE_DATA_BUFFER` of a symbolic link: the print name first,
/// the substitute name right after it, no NUL between (run 48995863837).
fn reparse_buffer(substitute: (u64, usize), print: (u64, usize), flags: u32) -> Option<Vec<u8, ProcessHeap>> {
    let (sl, pl) = (2 * substitute.1, 2 * print.1);
    let data = SYMLINK_HEADER + sl + pl;
    let total = HEADER + data;
    if data > u16::MAX as usize || sl > u16::MAX as usize || pl > u16::MAX as usize {
        return None;
    }
    let buf = base::zeros::<u8>(total)?;
    let at = buf.as_ptr() as u64;
    let header = GuestPtr::<SymlinkReparseHeader>::new(at);
    header.write(SymlinkReparseHeader {
        tag: TAG_SYMLINK,
        data_length: data as u16,
        substitute_name_offset: pl as u16,
        substitute_name_length: sl as u16,
        print_name_length: pl as u16,
        flags,
        ..Default::default()
    });
    let names = header.add(1).addr();
    ptr::copy(names, print.0, pl as u64);
    ptr::copy(names + pl as u64, substitute.0, sl as u64);
    Some(buf)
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
pub extern "system" fn CreateSymbolicLinkW(link: Ptr, target: Ptr, flags: u32) -> u8 {
    let link = nt_types::wide(link);
    let target = nt_types::wide(target);
    if link == 0 || target == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    if !privilege_held() && !(flags & FLAG_ALLOW_UNPRIVILEGED_CREATE != 0 && developer_mode()) {
        base::set_error(err::PRIVILEGE_NOT_HELD);
        return 0;
    }
    let directory = flags & FLAG_DIRECTORY != 0;
    let mut name = match NtPath::new(link) {
        Ok(p) => p,
        Err(s) => {
            base::nt_error(s);
            return 0;
        }
    };
    // The substitute name: an absolute target's NT path, or the target.
    let target_len = ptr::wcslen(target);
    let absolute = matches!(
        imports::RtlDetermineDosPathNameType_U(target),
        PATH_UNC_ABSOLUTE | PATH_DRIVE_ABSOLUTE | PATH_LOCAL_DEVICE
    ) && target_len > 0;
    let nt_target = if absolute {
        match NtPath::new(target) {
            Ok(p) => Some(p),
            Err(s) => {
                base::nt_error(s);
                return 0;
            }
        }
    } else {
        None
    };
    let (substitute, relative) = match &nt_target {
        Some(p) => ((p.us.buffer.addr(), usize::from(p.us.length) / 2), 0),
        None => ((target, target_len), SYMLINK_FLAG_RELATIVE),
    };
    let Some(mut buffer) = reparse_buffer(substitute, (target, target_len), relative) else {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    };

    let mut oa = ObjectAttributes::new(addr_of(&mut name.us), OBJ_CASE_INSENSITIVE);
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let kind = if directory { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
    let s = imports::NtCreateFile(
        addr_of(&mut h),
        acc::DELETE | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        0,
        attribute::NORMAL,
        0,
        d::FILE_CREATE,
        kind | opt::FILE_OPEN_REPARSE_POINT | opt::FILE_SYNCHRONOUS_IO_NONALERT,
        0,
        0,
    );
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    let s = imports::NtFsControlFile(
        h,
        0,
        0,
        0,
        addr_of(&mut iosb),
        FSCTL_SET_REPARSE_POINT,
        buffer.as_mut_ptr() as u64,
        buffer.len() as u32,
        0,
        0,
    );
    if s != 0 {
        // Not left behind: the new, empty name goes.
        let mut yes = 1u8;
        crate::file::set_info(h, ic::FILE_DISPOSITION_INFORMATION, addr_of(&mut yes), 1);
        base::close(h);
        base::nt_error(s);
        return 0;
    }
    base::close(h);
    base::set_error(err::SUCCESS);
    1
}

/// `BOOLEAN CreateSymbolicLinkA(LPCSTR lpSymlinkFileName, LPCSTR
/// lpTargetFileName, DWORD dwFlags)`: both names through the ANSI code
/// page (D314), then [`CreateSymbolicLinkW`].
#[unsafe(no_mangle)]
pub extern "system" fn CreateSymbolicLinkA(link: Ptr, target: Ptr, flags: u32) -> u8 {
    let link = nt_types::wide(link);
    let target = nt_types::wide(target);
    match (Wide::from_ansi(link), Wide::from_ansi(target)) {
        (Some(l), Some(t)) => CreateSymbolicLinkW(nt_types::narrow(l.ptr()), nt_types::narrow(t.ptr()), flags),
        _ => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            0
        }
    }
}
