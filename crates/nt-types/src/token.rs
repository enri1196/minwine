//! Tokens (M11, D1300): the values of `winnt.h` and phnt's `ntseapi.h` that
//! the token calls take and give, and the structures the NT layer answers
//! with. Both widths, as the 32-bit thunks (D1132) convert them.

/// `TOKEN_*` rights.
pub mod access {
    pub const ASSIGN_PRIMARY: u32 = 0x0001;
    pub const DUPLICATE: u32 = 0x0002;
    pub const IMPERSONATE: u32 = 0x0004;
    pub const QUERY: u32 = 0x0008;
    pub const QUERY_SOURCE: u32 = 0x0010;
    pub const ADJUST_PRIVILEGES: u32 = 0x0020;
    pub const ADJUST_GROUPS: u32 = 0x0040;
    pub const ADJUST_DEFAULT: u32 = 0x0080;
    pub const ADJUST_SESSIONID: u32 = 0x0100;
    /// `TOKEN_ALL_ACCESS`.
    pub const ALL: u32 = 0x000F_01FF;
    const READ_CONTROL: u32 = 0x0002_0000;
    /// `TOKEN_READ`, `TOKEN_WRITE`, `TOKEN_EXECUTE`.
    pub const READ: u32 = READ_CONTROL | QUERY;
    pub const WRITE: u32 = READ_CONTROL | ADJUST_PRIVILEGES | ADJUST_GROUPS | ADJUST_DEFAULT;
    pub const EXECUTE: u32 = READ_CONTROL;
}

/// `TOKEN_INFORMATION_CLASS`.
pub mod class {
    pub const USER: u32 = 1;
    pub const GROUPS: u32 = 2;
    pub const PRIVILEGES: u32 = 3;
    pub const OWNER: u32 = 4;
    pub const PRIMARY_GROUP: u32 = 5;
    pub const DEFAULT_DACL: u32 = 6;
    pub const SOURCE: u32 = 7;
    pub const TYPE: u32 = 8;
    pub const IMPERSONATION_LEVEL: u32 = 9;
    pub const STATISTICS: u32 = 10;
    pub const RESTRICTED_SIDS: u32 = 11;
    pub const SESSION_ID: u32 = 12;
    pub const GROUPS_AND_PRIVILEGES: u32 = 13;
    pub const SANDBOX_INERT: u32 = 15;
    pub const ORIGIN: u32 = 17;
    pub const ELEVATION_TYPE: u32 = 18;
    pub const LINKED_TOKEN: u32 = 19;
    pub const ELEVATION: u32 = 20;
    pub const HAS_RESTRICTIONS: u32 = 21;
    pub const VIRTUALIZATION_ALLOWED: u32 = 23;
    pub const VIRTUALIZATION_ENABLED: u32 = 24;
    pub const INTEGRITY_LEVEL: u32 = 25;
    pub const UI_ACCESS: u32 = 26;
    pub const MANDATORY_POLICY: u32 = 27;
    pub const LOGON_SID: u32 = 28;
    pub const IS_APP_CONTAINER: u32 = 29;
    pub const CAPABILITIES: u32 = 30;
    pub const APP_CONTAINER_SID: u32 = 31;
    pub const APP_CONTAINER_NUMBER: u32 = 32;
    pub const DEVICE_GROUPS: u32 = 37;
    pub const RESTRICTED_DEVICE_GROUPS: u32 = 38;
    pub const IS_RESTRICTED: u32 = 40;
    pub const PROCESS_TRUST_LEVEL: u32 = 41;
    pub const PRIVATE_NAME_SPACE: u32 = 42;
    pub const IS_LESS_PRIVILEGED_APP_CONTAINER: u32 = 46;
    pub const IS_SANDBOXED: u32 = 47;
    /// One past the last class 10.0.26100 defines.
    pub const MAX: u32 = 49;
}

/// `SE_GROUP_*`: a group's attributes in a token.
pub mod group {
    pub const MANDATORY: u32 = 0x1;
    pub const ENABLED_BY_DEFAULT: u32 = 0x2;
    pub const ENABLED: u32 = 0x4;
    pub const OWNER: u32 = 0x8;
    pub const USE_FOR_DENY_ONLY: u32 = 0x10;
    pub const INTEGRITY: u32 = 0x20;
    pub const INTEGRITY_ENABLED: u32 = 0x40;
    pub const LOGON_ID: u32 = 0xC000_0000;
}

/// `CreateRestrictedToken`'s and `NtFilterToken`'s flags.
pub mod filter {
    pub const DISABLE_MAX_PRIVILEGE: u32 = 0x1;
    pub const SANDBOX_INERT: u32 = 0x2;
    pub const LUA_TOKEN: u32 = 0x4;
    pub const WRITE_RESTRICTED: u32 = 0x8;
    pub const ALL: u32 = 0xF;
}

/// The most groups or privileges a call takes. Windows' own limit for a
/// token's groups is 1024 (Learn).
pub const MAX_GROUPS: u32 = 1024;
/// The most nodes of an `OBJECT_TYPE_LIST` (inferred: Windows has none
/// documented).
pub const MAX_OBJECT_TYPES: u32 = 1024;

crate::abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding, plain)]
    /// `TOKEN_SOURCE` (`winnt.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TokenSource {
        pub name: [u8; 8] = 0 | 0,
        pub id: [u32; 2] = 8 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 56, no_padding, plain)]
    /// `TOKEN_STATISTICS` (`winnt.h`): its LUIDs and its time are pairs of
    /// 32-bit halves here, so the structure is 4-byte aligned, as 32-bit
    /// code may place it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TokenStatistics {
        pub token_id: [u32; 2] = 0 | 0,
        pub authentication_id: [u32; 2] = 8 | 8,
        pub expiration_time: [u32; 2] = 16 | 16,
        pub token_type: u32 = 24 | 24,
        pub impersonation_level: u32 = 28 | 28,
        pub dynamic_charged: u32 = 32 | 32,
        pub dynamic_available: u32 = 36 | 36,
        pub group_count: u32 = 40 | 40,
        pub privilege_count: u32 = 44 | 44,
        pub modified_id: [u32; 2] = 48 | 48,
    }
}

crate::abi_struct! {
    #[layout(size = 56, x86 = 44, no_padding, plain)]
    /// `TOKEN_GROUPS_AND_PRIVILEGES` (`winnt.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TokenGroupsAndPrivileges {
        pub sid_count: u32 = 0 | 0,
        pub sid_length: u32 = 4 | 4,
        pub sids: crate::Ptr = 8 | 8,
        pub restricted_sid_count: u32 = 16 | 12,
        pub restricted_sid_length: u32 = 20 | 16,
        pub restricted_sids: crate::Ptr = 24 | 20,
        pub privilege_count: u32 = 32 | 24,
        pub privilege_length: u32 = 36 | 28,
        pub privileges: crate::Ptr = 40 | 32,
        pub authentication_id: [u32; 2] = 48 | 36,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding, plain)]
    /// `OBJECT_TYPE_LIST` (`winnt.h`): a node of a directory object's tree of
    /// types; `object_type` points to its `GUID`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ObjectTypeList {
        pub level: u16 = 0 | 0,
        pub sbz: u16 = 2 | 2,
        pub _pad: [u8; crate::pick(4, 0)] = 4 | 4,
        pub object_type: crate::Ptr = 8 | 4,
    }
}
