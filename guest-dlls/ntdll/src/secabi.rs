//! The security structures P02's modules read and write (M11, D1273), from
//! `winnt.h` and phnt, in both widths: used through
//! [`GuestPtr`](crate::ptr::GuestPtr) and `field!` (D688 rule 13). Padding
//! the C layout has is spelled as `_pad` fields; their `Pod` impls are in
//! ptr.rs. Each pointer says what it points to (D1429).

use nt_types::{Ptr, abi_struct, pick};

use crate::ptr::GuestPtr;

/// `GUID`.
pub type Guid = [u8; 16];

abi_struct! {
    #[layout(size = 8, x86 = 8, no_padding)]
    /// `SID` up to `SubAuthority`: as many of these as it counts follow.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Sid {
        pub revision: u8 = 0 | 0,
        pub sub_authority_count: u8 = 1 | 1,
        pub identifier_authority: [u8; 6] = 2 | 2,
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding)]
    /// `SID_AND_ATTRIBUTES`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct SidEntry {
        pub sid: GuestPtr<Sid> = 0 | 0,
        pub attributes: u32 = 8 | 4,
        pub _pad: [u8; pick(4, 0)] = 12 | 8,
    }
}

/// `SID_HASH_SIZE`.
pub const HASH_WORDS: usize = 32;

abi_struct! {
    #[layout(size = 272, x86 = 136, no_padding)]
    /// `SID_AND_ATTRIBUTES_HASH`: `Hash` has a pointer-sized word a slot.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct SidHash {
        pub sid_count: u32 = 0 | 0,
        pub _pad: [u8; pick(4, 0)] = 4 | 4,
        pub sid_attr: GuestPtr<SidEntry> = 8 | 4,
        pub hash: [Ptr; HASH_WORDS] = 16 | 8, // raw-address: words of bits
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding)]
    /// `GENERIC_MAPPING`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct GenericMapping {
        pub generic_read: u32 = 0 | 0,
        pub generic_write: u32 = 4 | 4,
        pub generic_execute: u32 = 8 | 8,
        pub generic_all: u32 = 12 | 12,
    }
}

abi_struct! {
    #[layout(size = 12, x86 = 12, no_padding)]
    /// `ACL_SIZE_INFORMATION`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct AclSizeInformation {
        pub ace_count: u32 = 0 | 0,
        pub acl_bytes_in_use: u32 = 4 | 4,
        pub acl_bytes_free: u32 = 8 | 8,
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 12, no_padding)]
    /// `CLAIM_SECURITY_ATTRIBUTES_INFORMATION`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Claims {
        pub version: u16 = 0 | 0,
        pub reserved: u16 = 2 | 2,
        pub attribute_count: u32 = 4 | 4,
        pub attribute: GuestPtr<Claim> = 8 | 8,
    }
}

/// The values of a claim: an array of what its `value_type` says.
pub enum ClaimValues {}

abi_struct! {
    #[layout(size = 32, x86 = 20, no_padding)]
    /// `CLAIM_SECURITY_ATTRIBUTE_V1`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Claim {
        pub name: GuestPtr<u16> = 0 | 0,
        pub value_type: u16 = 8 | 4,
        pub reserved: u16 = 10 | 6,
        pub flags: u32 = 12 | 8,
        pub value_count: u32 = 16 | 12,
        pub _pad: [u8; pick(4, 0)] = 20 | 16,
        pub values: GuestPtr<ClaimValues> = 24 | 16,
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding)]
    /// `CLAIM_SECURITY_ATTRIBUTE_OCTET_STRING_VALUE`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct OctetString {
        pub value: GuestPtr<u8> = 0 | 0,
        pub length: u32 = 8 | 4,
        pub _pad: [u8; pick(4, 0)] = 12 | 8,
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 12, no_padding)]
    /// `RTL_ACE_DATA` (phnt).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct AceEntry {
        pub ace_type: u8 = 0 | 0,
        pub inherit_flags: u8 = 1 | 1,
        pub ace_flags: u8 = 2 | 2,
        pub _pad: u8 = 3 | 3,
        pub access_mask: u32 = 4 | 4,
        /// `PSID *Sid`.
        pub sid: GuestPtr<GuestPtr<Sid>> = 8 | 8,
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding)]
    /// `OBJECT_BOUNDARY_DESCRIPTOR` (phnt).
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct BoundaryHead {
        pub version: u32 = 0 | 0,
        pub items: u32 = 4 | 4,
        pub total_size: u32 = 8 | 8,
        pub flags: u32 = 12 | 12,
    }
}

abi_struct! {
    #[layout(size = 8, x86 = 8, no_padding)]
    /// `LUID`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Luid {
        pub low_part: u32 = 0 | 0,
        pub high_part: i32 = 4 | 4,
    }
}

abi_struct! {
    #[layout(size = 12, x86 = 12, no_padding)]
    /// `LUID_AND_ATTRIBUTES`, for a privilege.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Privilege {
        pub luid: Luid = 0 | 0,
        pub attributes: u32 = 8 | 8,
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding)]
    /// `TOKEN_PRIVILEGES`, with the first of its array.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct TokenPrivileges {
        pub count: u32 = 0 | 0,
        pub first: Privilege = 4 | 4,
    }
}

abi_struct! {
    #[layout(size = 20, x86 = 20, no_padding)]
    /// `PRIVILEGE_SET`, with the first of its array.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct PrivilegeSet {
        pub count: u32 = 0 | 0,
        pub control: u32 = 4 | 4,
        pub first: Privilege = 8 | 8,
    }
}

abi_struct! {
    #[layout(size = 56, x86 = 56, no_padding)]
    /// `TOKEN_STATISTICS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct TokenStatistics {
        pub token_id: Luid = 0 | 0,
        pub authentication_id: Luid = 8 | 8,
        pub expiration_time: u64 = 16 | 16,
        pub token_type: u32 = 24 | 24,
        pub impersonation_level: u32 = 28 | 28,
        pub dynamic_charged: u32 = 32 | 32,
        pub dynamic_available: u32 = 36 | 36,
        pub group_count: u32 = 40 | 40,
        pub privilege_count: u32 = 44 | 44,
        pub modified_id: Luid = 48 | 48,
    }
}
