//! guest-common's pointers, and the types of this DLL that guest memory can
//! hold (D1421).

pub use guest_common::ptr::*;

macro_rules! structures {
    ($( $(#[$doc:meta])* $name:ident { $( $(#[$fdoc:meta])* $field:ident: $ty:ty ),* $(,)? } )*) => { $(
        $(#[$doc])*
        #[allow(dead_code, reason = "read out of the program's memory, or only its address")]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        #[repr(C)]
        pub struct $name {
            $( $(#[$fdoc])* pub $field: $ty, )*
        }

        // SAFETY: a `#[repr(C)]` structure of integers, arrays of them and
        // addresses: every bit pattern is a value.
        unsafe impl Pod for $name {}
    )* };
}

structures! {
    /// `SID`'s fixed part; its sub-authorities follow.
    Sid { revision: u8, count: u8, authority: [u8; 6] }
    /// `ACL`; its entries follow.
    Acl { revision: u8, sbz1: u8, size: u16, count: u16, sbz2: u16 }
    /// `GENERIC_MAPPING`.
    GenericMapping { read: u32, write: u32, execute: u32, all: u32 }
    /// `PRIVILEGE_SET`'s fixed part; its privileges follow.
    PrivilegeSet { count: u32, control: u32 }
    /// `OBJECT_TYPE_LIST`.
    ObjectTypeEntry { level: u16, sbz: u16, object_type: nt_types::Ptr }
}

/// `CRYPT_DATA_BLOB`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct DataBlob {
    pub len: u32,
    pub data: GuestPtr<u8>,
}

const _: () = assert!(size_of::<DataBlob>() == 2 * size_of::<usize>());

// SAFETY: a `#[repr(C)]` integer and address: every bit pattern is a value.
unsafe impl Pod for DataBlob {}

macro_rules! handles {
    ($($name:ident),* $(,)?) => { $(
        // SAFETY: a `#[repr(transparent)]` pointer-sized integer.
        unsafe impl Pod for crate::handle::$name {}
    )* };
}

handles!(HCryptProv, HCryptHash, HCryptKey);
