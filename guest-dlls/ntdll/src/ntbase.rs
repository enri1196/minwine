//! The NT calls of the base API's breadth work (M11 P05, D1300), by family.
//!
//! A call that is one gate call is a plain stub: a raw `syscall` of its
//! number goes to the gate by its `Sysno`. One with logic here is written in
//! [`calls!`], which gives it the private form a raw `syscall` reaches
//! (D1011).

/// Exports with logic in ntdll: each `fn Export raw_Export(arguments) body`
/// is the export and, for a raw `syscall`, a private function with the same
/// arguments and body. The
/// module gets `private`, which finds the second by the first's name.
macro_rules! calls {
    ($($(#[$doc:meta])* fn $nt:ident $raw:ident($($arg:ident: $ty:ty),*) $body:block)*) => {
        $(
            $(#[$doc])*
            #[unsafe(no_mangle)]
            #[allow(clippy::too_many_arguments)]
            pub extern "system" fn $nt($($arg: $ty),*) -> NtStatus {
                #[allow(clippy::too_many_arguments)]
                #[inline(always)]
                fn body($($arg: $ty),*) -> NtStatus $body
                body($($arg),*)
            }

            #[cfg(not(target_arch = "x86"))]
            #[allow(non_snake_case, clippy::too_many_arguments)]
            #[inline(never)]
            extern "system" fn $raw($($arg: $ty),*) -> NtStatus {
                #[allow(clippy::too_many_arguments)]
                #[inline(always)]
                fn body($($arg: $ty),*) -> NtStatus $body
                // Never folded into the export, whose bytes a program may
                // patch.
                core::hint::black_box(());
                body($($arg),*)
            }
        )*

        #[cfg(not(target_arch = "x86"))]
        pub(super) fn private(name: &[u8]) -> Option<*const ()> {
            $(
                if name == stringify!($nt).as_bytes() {
                    return Some($raw as *const ());
                }
            )*
            None
        }
    };
}
use calls;

use nt_types::NtStatus;

use crate::ptr::{self, GuestPtr, Pod};

/// `v` to the caller's `at`, which may be anything: a bad address is a status, as from
/// the kernel (D1301).
pub(crate) fn put<T: Pod>(at: GuestPtr<T>, mut v: T) -> Result<(), NtStatus> {
    found(ptr::try_write(at, &mut v))
}

/// The same for bytes.
pub(crate) fn put_bytes(at: GuestPtr<u8>, bytes: &[u8]) -> Result<(), NtStatus> {
    found(ptr::try_copy(at, ptr::start_of(bytes), bytes.len()))
}

/// The `T` at the caller's `at`, likewise.
fn take<T: Pod>(at: GuestPtr<T>) -> Result<T, NtStatus> {
    ptr::try_read(at).ok_or(NtStatus::ACCESS_VIOLATION)
}

/// Can the caller's `at` be written? It keeps its value.
fn probe<T: Pod>(at: GuestPtr<T>) -> Result<(), NtStatus> {
    put(at, take(at)?)
}

fn found(there: bool) -> Result<(), NtStatus> {
    if there { Ok(()) } else { Err(NtStatus::ACCESS_VIOLATION) }
}

/// A status other than success as an error.
pub(crate) fn checked(status: NtStatus) -> Result<(), NtStatus> {
    if status == NtStatus::SUCCESS { Ok(()) } else { Err(status) }
}

/// What a call answers.
pub(crate) fn code(r: Result<(), NtStatus>) -> NtStatus {
    r.map_or_else(|s| s, |()| NtStatus::SUCCESS)
}

/// Structures that nothing here looks into (see `stubs::opaque`).
macro_rules! opaque {
    ($($(#[$doc:meta])* $name:ident)*) => { $(
        $(#[$doc])*
        pub enum $name {}
    )* };
}
opaque! {
    /// `TOKEN_GROUPS`.
    TokenGroups
    /// `TOKEN_SOURCE`.
    TokenSource
    /// `OBJECT_TYPE_LIST`.
    ObjectTypeList
    /// `JOB_SET_ARRAY`.
    JobSetArray
    /// `GROUP_AFFINITY`.
    GroupAffinity
}

pub mod atom;
pub mod audit;
pub mod debugobj;
pub mod files;
pub mod info;
pub mod keys;
pub mod memory;
pub mod names;
pub mod objects;
pub mod profile;
pub mod suspend;
pub mod token;

/// The private implementation of the export `name`, if it has one here.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn private(name: &[u8]) -> Option<*const ()> {
    [atom::private, audit::private, info::private, keys::private, memory::private, names::private, profile::private]
        .iter()
        .find_map(|f| f(name))
}
