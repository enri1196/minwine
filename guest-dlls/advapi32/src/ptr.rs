//! guest-common's pointers, and the types of this DLL that guest memory can
//! hold (D1421).

use guest_common::heap::{Block, Family};
pub use guest_common::ptr::*;
use guest_common::win32::Win32;

/// Where a field of one of nt_types' structures points.
pub fn field_at<T>(p: nt_types::Ptr) -> GuestPtr<T> {
    GuestPtr::new(nt_types::wide(p)) // raw-address: the same
}

/// The start of a block that this DLL owns.
pub fn block_at<F: Family, T>(b: &Block<F>) -> GuestPtr<T> {
    GuestPtr::new(b.addr()) // raw-address: guest-common's blocks have no type
}

/// A block that is the program's from now on.
pub fn block_given<F: Family, T>(b: Block<F>) -> GuestPtr<T> {
    GuestPtr::new(b.into_raw()) // raw-address: the same
}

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
    /// `CERT_CREDENTIAL_INFO`.
    CertCredential { size: u32, hash: [u8; 20] }
    /// `SC_ACTION`.
    ScAction { kind: u32, delay: u32 }
    /// `SERVICE_TABLE_ENTRYW` / `A`.
    ServiceTableEntry { name: nt_types::Ptr, main: nt_types::Ptr }
    /// `OBJECT_TYPE_LIST`.
    ObjectTypeEntry { level: u16, sbz: u16, object_type: nt_types::Ptr }
    /// The start of `EVENT_TRACE_HEADER` and `EVENT_INSTANCE_HEADER`.
    TraceEventHeader { size: u16 }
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

/// `HW_PROFILE_INFOW` and `HW_PROFILE_INFOA`.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct HwProfile<T> {
    pub dock: u32,
    pub guid: [T; 39],
    pub name: [T; 80],
}

impl<T> HwProfile<T> {
    /// `HW_PROFILE_GUIDLEN` and `MAX_PROFILE_LEN`, NULs included.
    pub const GUID: usize = 39;
    pub const NAME: usize = 80;
}

const _: () = assert!(size_of::<HwProfile<u16>>() == 244 && size_of::<HwProfile<u8>>() == 124);

// SAFETY: a `#[repr(C)]` structure of integers and arrays of them: every bit
// pattern is a value.
unsafe impl Pod for HwProfile<u16> {}
// SAFETY: the same.
unsafe impl Pod for HwProfile<u8> {}

/// `EVENT_INSTANCE_INFO`.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct EventInstanceInfo {
    pub class: crate::handle::ClassHandle,
    pub id: u32,
}

// SAFETY: a `#[repr(C)]` handle and integer: every bit pattern is a value.
unsafe impl Pod for EventInstanceInfo {}

/// `TRACE_GUID_REGISTRATION`.
#[derive(Clone, Copy)]
#[repr(C)]
#[allow(dead_code, reason = "ntdll's to read")]
pub struct TraceGuidRegistration {
    pub guid: GuestPtr<nt_types::abi::Guid>,
    pub class: crate::handle::ClassHandle,
}

/// `PEVENT_CALLBACK`.
pub type EventCallback = extern "system" fn(GuestPtr<u8>);
/// `WMIDPREQUEST`: the request's code, the program's context, the buffer's size
/// and the buffer.
pub type TraceRequest = extern "system" fn(u32, nt_types::Ptr, GuestPtr<u32>, GuestPtr<u8>) -> Win32;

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
        // SAFETY: a `#[repr(transparent)]` integer.
        unsafe impl Pod for crate::handle::$name {}
    )* };
}

handles!(HCryptProv, HCryptHash, HCryptKey, LsaHandle, ClassHandle, SessionId, TraceHandle);
