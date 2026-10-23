//! `NTSTATUS` values.
//!
//! Only codes the project actually returns are listed. Values are checked
//! against `ntstatus.h`; add new ones with their exact Windows value.

/// An NT status code.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct NtStatus(pub u32);

impl NtStatus {
    pub const SUCCESS: Self = Self(0x0000_0000);
    pub const PENDING: Self = Self(0x0000_0103);
    pub const SOME_NOT_MAPPED: Self = Self(0x0000_0107);
    pub const DATATYPE_MISALIGNMENT: Self = Self(0x8000_0002);
    pub const BUFFER_OVERFLOW: Self = Self(0x8000_0005);
    pub const UNSUCCESSFUL: Self = Self(0xC000_0001);
    pub const NOT_IMPLEMENTED: Self = Self(0xC000_0002);
    pub const INVALID_INFO_CLASS: Self = Self(0xC000_0003);
    pub const INFO_LENGTH_MISMATCH: Self = Self(0xC000_0004);
    pub const ACCESS_VIOLATION: Self = Self(0xC000_0005);
    pub const INVALID_HANDLE: Self = Self(0xC000_0008);
    pub const INVALID_PARAMETER: Self = Self(0xC000_000D);
    pub const INVALID_DEVICE_REQUEST: Self = Self(0xC000_0010);
    pub const END_OF_FILE: Self = Self(0xC000_0011);
    pub const NO_MEMORY: Self = Self(0xC000_0017);
    pub const CONFLICTING_ADDRESSES: Self = Self(0xC000_0018);
    pub const NOT_MAPPED_VIEW: Self = Self(0xC000_0019);
    pub const UNABLE_TO_FREE_VM: Self = Self(0xC000_001A);
    pub const UNABLE_TO_DELETE_SECTION: Self = Self(0xC000_001B);
    pub const ILLEGAL_INSTRUCTION: Self = Self(0xC000_001D);
    pub const ACCESS_DENIED: Self = Self(0xC000_0022);
    pub const BUFFER_TOO_SMALL: Self = Self(0xC000_0023);
    pub const OBJECT_TYPE_MISMATCH: Self = Self(0xC000_0024);
    pub const NOT_COMMITTED: Self = Self(0xC000_002D);
    pub const INVALID_PARAMETER_MIX: Self = Self(0xC000_0030);
    pub const OBJECT_NAME_INVALID: Self = Self(0xC000_0033);
    pub const OBJECT_NAME_NOT_FOUND: Self = Self(0xC000_0034);
    pub const OBJECT_NAME_COLLISION: Self = Self(0xC000_0035);
    pub const OBJECT_PATH_NOT_FOUND: Self = Self(0xC000_003A);
    pub const OBJECT_PATH_SYNTAX_BAD: Self = Self(0xC000_003B);
    pub const INVALID_PAGE_PROTECTION: Self = Self(0xC000_0045);
    pub const PRIVILEGE_NOT_HELD: Self = Self(0xC000_0061);
    pub const PROCEDURE_NOT_FOUND: Self = Self(0xC000_007A);
    pub const INVALID_IMAGE_FORMAT: Self = Self(0xC000_007B);
    pub const DISK_FULL: Self = Self(0xC000_007F);
    pub const INTEGER_DIVIDE_BY_ZERO: Self = Self(0xC000_0094);
    pub const INSUFFICIENT_RESOURCES: Self = Self(0xC000_009A);
    pub const FREE_VM_NOT_AT_BASE: Self = Self(0xC000_009F);
    pub const MEMORY_NOT_ALLOCATED: Self = Self(0xC000_00A0);
    pub const FILE_IS_A_DIRECTORY: Self = Self(0xC000_00BA);
    pub const NOT_SUPPORTED: Self = Self(0xC000_00BB);
    pub const INTERNAL_ERROR: Self = Self(0xC000_00E5);
    pub const NOT_A_DIRECTORY: Self = Self(0xC000_0103);
    pub const NAME_TOO_LONG: Self = Self(0xC000_0106);
    pub const DLL_NOT_FOUND: Self = Self(0xC000_0135);
    pub const ORDINAL_NOT_FOUND: Self = Self(0xC000_0138);
    pub const PIPE_BROKEN: Self = Self(0xC000_014B);

    /// `NT_SUCCESS(status)`: success and informational codes.
    pub const fn is_success(self) -> bool {
        (self.0 as i32) >= 0
    }

    /// The value as the guest receives it in `EAX`/`RAX`.
    pub const fn to_raw(self) -> u32 {
        self.0
    }

    const fn name(self) -> Option<&'static str> {
        Some(match self.0 {
            0x0000_0000 => "STATUS_SUCCESS",
            0x0000_0103 => "STATUS_PENDING",
            0x0000_0107 => "STATUS_SOME_NOT_MAPPED",
            0x8000_0002 => "STATUS_DATATYPE_MISALIGNMENT",
            0x8000_0005 => "STATUS_BUFFER_OVERFLOW",
            0xC000_0001 => "STATUS_UNSUCCESSFUL",
            0xC000_0002 => "STATUS_NOT_IMPLEMENTED",
            0xC000_0003 => "STATUS_INVALID_INFO_CLASS",
            0xC000_0004 => "STATUS_INFO_LENGTH_MISMATCH",
            0xC000_0005 => "STATUS_ACCESS_VIOLATION",
            0xC000_0008 => "STATUS_INVALID_HANDLE",
            0xC000_000D => "STATUS_INVALID_PARAMETER",
            0xC000_0010 => "STATUS_INVALID_DEVICE_REQUEST",
            0xC000_0011 => "STATUS_END_OF_FILE",
            0xC000_0017 => "STATUS_NO_MEMORY",
            0xC000_0018 => "STATUS_CONFLICTING_ADDRESSES",
            0xC000_0019 => "STATUS_NOT_MAPPED_VIEW",
            0xC000_001A => "STATUS_UNABLE_TO_FREE_VM",
            0xC000_001B => "STATUS_UNABLE_TO_DELETE_SECTION",
            0xC000_001D => "STATUS_ILLEGAL_INSTRUCTION",
            0xC000_0022 => "STATUS_ACCESS_DENIED",
            0xC000_0023 => "STATUS_BUFFER_TOO_SMALL",
            0xC000_0024 => "STATUS_OBJECT_TYPE_MISMATCH",
            0xC000_002D => "STATUS_NOT_COMMITTED",
            0xC000_0030 => "STATUS_INVALID_PARAMETER_MIX",
            0xC000_0033 => "STATUS_OBJECT_NAME_INVALID",
            0xC000_0034 => "STATUS_OBJECT_NAME_NOT_FOUND",
            0xC000_0035 => "STATUS_OBJECT_NAME_COLLISION",
            0xC000_003A => "STATUS_OBJECT_PATH_NOT_FOUND",
            0xC000_003B => "STATUS_OBJECT_PATH_SYNTAX_BAD",
            0xC000_0045 => "STATUS_INVALID_PAGE_PROTECTION",
            0xC000_0061 => "STATUS_PRIVILEGE_NOT_HELD",
            0xC000_007A => "STATUS_PROCEDURE_NOT_FOUND",
            0xC000_007B => "STATUS_INVALID_IMAGE_FORMAT",
            0xC000_007F => "STATUS_DISK_FULL",
            0xC000_0094 => "STATUS_INTEGER_DIVIDE_BY_ZERO",
            0xC000_009A => "STATUS_INSUFFICIENT_RESOURCES",
            0xC000_009F => "STATUS_FREE_VM_NOT_AT_BASE",
            0xC000_00A0 => "STATUS_MEMORY_NOT_ALLOCATED",
            0xC000_00BA => "STATUS_FILE_IS_A_DIRECTORY",
            0xC000_00BB => "STATUS_NOT_SUPPORTED",
            0xC000_00E5 => "STATUS_INTERNAL_ERROR",
            0xC000_0103 => "STATUS_NOT_A_DIRECTORY",
            0xC000_0106 => "STATUS_NAME_TOO_LONG",
            0xC000_0135 => "STATUS_DLL_NOT_FOUND",
            0xC000_0138 => "STATUS_ORDINAL_NOT_FOUND",
            0xC000_014B => "STATUS_PIPE_BROKEN",
            _ => return None,
        })
    }
}

impl core::fmt::Debug for NtStatus {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.name() {
            Some(n) => write!(f, "{n} ({:#010x})", self.0),
            None => write!(f, "NTSTATUS({:#010x})", self.0),
        }
    }
}

impl core::fmt::Display for NtStatus {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_classification() {
        assert!(NtStatus::SUCCESS.is_success());
        assert!(NtStatus::PENDING.is_success());
        assert!(!NtStatus::ACCESS_VIOLATION.is_success());
        assert!(!NtStatus::NOT_IMPLEMENTED.is_success());
    }
}
