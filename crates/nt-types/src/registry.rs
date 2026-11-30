//! The registry calls (M9 Task 19, D305 to D308): key access rights, create
//! options, information classes and notify filters. Values are 10.0.19045's
//! (`winnt.h`, `wdm.h`, phnt); the generic mapping and which rights can be
//! granted were measured (D305). The key and value query classes are
//! 10.0.26100's too: native run r1 of `m9_version_probe` answers
//! `STATUS_INVALID_PARAMETER` from key class 9 and value class 5
//! (`classes-key-query`, `classes-value-query`; D597).

use crate::sync::Mapping;

pub mod access {
    pub const QUERY_VALUE: u32 = 0x0001;
    pub const SET_VALUE: u32 = 0x0002;
    pub const CREATE_SUB_KEY: u32 = 0x0004;
    pub const ENUMERATE_SUB_KEYS: u32 = 0x0008;
    pub const NOTIFY: u32 = 0x0010;
    pub const CREATE_LINK: u32 = 0x0020;
    /// `KEY_WOW64_64KEY` and `KEY_WOW64_32KEY`: a view, not a right.
    pub const WOW64_64KEY: u32 = 0x0100;
    pub const WOW64_32KEY: u32 = 0x0200;
    pub const WOW64_RES: u32 = WOW64_64KEY | WOW64_32KEY;
    pub const DELETE: u32 = 0x0001_0000;
    pub const READ_CONTROL: u32 = 0x0002_0000;
    pub const WRITE_DAC: u32 = 0x0004_0000;
    pub const WRITE_OWNER: u32 = 0x0008_0000;
    pub const ACCESS_SYSTEM_SECURITY: u32 = 0x0100_0000;
    /// `KEY_READ`, `KEY_WRITE`, `KEY_EXECUTE` (Windows' measured mapping,
    /// D305: execute adds `KEY_CREATE_LINK`), `KEY_ALL_ACCESS`.
    pub const READ: u32 = 0x0002_0019;
    pub const WRITE: u32 = 0x0002_0006;
    pub const EXECUTE: u32 = 0x0002_0039;
    pub const ALL: u32 = 0x000F_003F;
}

/// The key type's generic mapping (D305).
pub const MAPPING: Mapping =
    Mapping { read: access::READ, write: access::WRITE, execute: access::EXECUTE, all: access::ALL };

/// `DesiredAccess` of a key call, as Windows grants it to an administrator
/// (D305): the WOW64 view bits removed, generic rights mapped; zero, or any
/// right a key cannot have (`SYNCHRONIZE`, `ACCESS_SYSTEM_SECURITY`,
/// undefined bits), is `STATUS_ACCESS_DENIED`.
pub fn grant(desired: u32) -> Result<u32, crate::NtStatus> {
    let m = MAPPING.map(desired & !access::WOW64_RES);
    if m == 0 || m & !access::ALL != 0 { Err(crate::NtStatus::ACCESS_DENIED) } else { Ok(m) }
}

/// `REG_OPTION_*` of `NtCreateKey` and `NtOpenKeyEx`.
pub mod options {
    pub const VOLATILE: u32 = 0x01;
    pub const CREATE_LINK: u32 = 0x02;
    pub const BACKUP_RESTORE: u32 = 0x04;
    pub const OPEN_LINK: u32 = 0x08;
    pub const DONT_VIRTUALIZE: u32 = 0x10;
    /// Every option `NtCreateKey` takes (D305).
    pub const CREATE_VALID: u32 = 0x1F;
    /// Every option `NtOpenKeyEx` takes (D305).
    pub const OPEN_VALID: u32 = BACKUP_RESTORE | OPEN_LINK | DONT_VIRTUALIZE;
}

/// `NtCreateKey`'s `Disposition`.
pub mod disposition {
    pub const CREATED_NEW_KEY: u32 = 1;
    pub const OPENED_EXISTING_KEY: u32 = 2;
}

/// `KEY_INFORMATION_CLASS`.
pub mod key_class {
    pub const BASIC: u32 = 0;
    pub const NODE: u32 = 1;
    pub const FULL: u32 = 2;
    pub const NAME: u32 = 3;
    pub const CACHED: u32 = 4;
    pub const FLAGS: u32 = 5;
    pub const VIRTUALIZATION: u32 = 6;
    pub const HANDLE_TAGS: u32 = 7;
    pub const TRUST: u32 = 8;
}

/// `KEY_VALUE_INFORMATION_CLASS`.
pub mod value_class {
    pub const BASIC: u32 = 0;
    pub const FULL: u32 = 1;
    pub const PARTIAL: u32 = 2;
    pub const FULL_ALIGN64: u32 = 3;
    pub const PARTIAL_ALIGN64: u32 = 4;
}

/// `KEY_SET_INFORMATION_CLASS`.
pub mod set_class {
    pub const WRITE_TIME: u32 = 0;
    pub const WOW64_FLAGS: u32 = 1;
    pub const CONTROL_FLAGS: u32 = 2;
    pub const SET_VIRTUALIZATION: u32 = 3;
    pub const SET_DEBUG: u32 = 4;
    pub const SET_HANDLE_TAGS: u32 = 5;
}

/// `REG_NOTIFY_CHANGE_*`.
pub mod notify {
    pub const NAME: u32 = 0x1;
    pub const ATTRIBUTES: u32 = 0x2;
    pub const LAST_SET: u32 = 0x4;
    pub const SECURITY: u32 = 0x8;
    pub const VALID: u32 = 0xF;
    /// `REG_NOTIFY_THREAD_AGNOSTIC`: the Win32 call's only.
    pub const THREAD_AGNOSTIC: u32 = 0x1000_0000;
}

/// `REG_*` value types the calls treat specially.
pub mod value_type {
    pub const NONE: u32 = 0;
    pub const SZ: u32 = 1;
    pub const EXPAND_SZ: u32 = 2;
    pub const BINARY: u32 = 3;
    pub const DWORD: u32 = 4;
    pub const LINK: u32 = 6;
    pub const MULTI_SZ: u32 = 7;
    pub const QWORD: u32 = 11;
}

/// `KeyFlagsInformation`'s key flags (D305).
pub mod key_flags {
    pub const VOLATILE: u32 = 1;
    pub const SYM_LINK: u32 = 2;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NtStatus;

    #[test]
    fn the_measured_mapping() {
        // Native run r3 of M9 Task 19, `access-open` lines.
        for (asked, got) in [
            (0x8000_0000u32, 0x2_0019),
            (0x4000_0000, 0x2_0006),
            (0x2000_0000, 0x2_0039),
            (0x1000_0000, 0xF_003F),
            (0x0200_0000, 0xF_003F),
            (0x2_0119, 0x2_0019),
            (0x2_0219, 0x2_0019),
            (0x1, 0x1),
            (0x1_0000, 0x1_0000),
        ] {
            assert_eq!(grant(asked), Ok(got), "{asked:#x}");
        }
        for asked in [0u32, 0x0102_0019, 0x8800_0000, 0x400, 0x2_0019 | 0x10_0000] {
            assert_eq!(grant(asked), Err(NtStatus::ACCESS_DENIED), "{asked:#x}");
        }
    }
}
