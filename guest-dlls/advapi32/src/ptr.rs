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
    /// `LUID_AND_ATTRIBUTES`.
    LuidAndAttributes { low: u32, high: u32, attributes: u32 }
    /// `SERVICE_STATUS`.
    ServiceStatus {
        ty: u32, state: u32, accepted: u32, exit_code: u32, specific_exit_code: u32, check_point: u32, wait_hint: u32,
    }
    /// `SERVICE_STATUS_PROCESS`.
    ServiceStatusProcess { status: ServiceStatus, process: u32, flags: u32 }
    /// `SC_ACTION`.
    ScAction { kind: u32, delay: u32 }
    /// `SERVICE_TABLE_ENTRYW` / `A`.
    ServiceTableEntry { name: nt_types::Ptr, main: nt_types::Ptr }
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

/// `PFN_SC_NOTIFY_CALLBACK`: it gets the program's buffer.
pub type NotifyCallback = extern "system" fn(GuestPtr<nt_types::abi::ServiceNotify>);
/// The APC that calls it.
pub type NotifyApc = extern "system" fn(GuestPtr<Notice>);

/// What `NotifyServiceStatusChange`'s APC gets.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Notice {
    /// The request's number, which no other has.
    pub id: u64,
    pub buffer: GuestPtr<nt_types::abi::ServiceNotify>,
    /// The names' `LocalAlloc` block, or NULL.
    pub names: GuestPtr<u16>,
    pub handle: crate::handle::ScHandle,
    pub version: u32,
    pub event: u32,
    pub ty: u32,
}

// SAFETY: a `#[repr(C)]` structure of integers and addresses: every bit pattern
// is a value.
unsafe impl Pod for Notice {}

macro_rules! handles {
    ($($name:ident),* $(,)?) => { $(
        // SAFETY: a `#[repr(transparent)]` pointer-sized integer.
        unsafe impl Pod for crate::handle::$name {}
    )* };
}

handles!(HCryptProv, HCryptHash, HCryptKey, LsaHandle);
