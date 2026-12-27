//! The NT calls of the base API's breadth work (M11 P05, D1300), by family.
//!
//! A call that is one gate call is a plain stub: a raw `syscall` of its
//! number goes to the gate by its `Sysno`. One with logic here is written in
//! [`calls!`], which gives it the private form a raw `syscall` reaches
//! (D1011).

/// Exports with logic in ntdll: each `fn Export raw_Export(arguments) body`
/// is the export and, for a raw `syscall`, a private function with the same
/// body, whose arguments are the registers and stack slots as they come. The
/// module gets `private`, which finds the second by the first's name.
macro_rules! calls {
    ($($(#[$doc:meta])* fn $nt:ident $raw:ident($($arg:ident: $ty:ty),*) $body:block)*) => {
        $(
            $(#[$doc])*
            #[unsafe(no_mangle)]
            #[allow(clippy::too_many_arguments)]
            pub extern "system" fn $nt($($arg: $ty),*) -> u32 {
                #[allow(clippy::too_many_arguments)]
                #[inline(always)]
                fn body($($arg: $ty),*) -> u32 $body
                body($($arg),*)
            }

            #[cfg(not(target_arch = "x86"))]
            #[allow(non_snake_case, clippy::unnecessary_cast, clippy::too_many_arguments)]
            #[inline(never)]
            extern "system" fn $raw($($arg: u64),*) -> u32 {
                #[allow(clippy::too_many_arguments)]
                #[inline(always)]
                fn body($($arg: $ty),*) -> u32 $body
                // Never folded into the export, whose bytes a program may
                // patch.
                core::hint::black_box(());
                body($($arg as $ty),*)
            }
        )*

        #[cfg(not(target_arch = "x86"))]
        pub(super) fn private(name: &[u8]) -> Option<u64> {
            $(
                if name == stringify!($nt).as_bytes() {
                    return Some($raw as *const () as usize as u64);
                }
            )*
            None
        }
    };
}
use calls;

use nt_types::{Handle, NtStatus, Sysno};

use crate::ptr::addr_of;

/// Copy `bytes` to the caller's `at`, which may be anything: a bad address is
/// a status, as from the kernel (D1301).
fn put(at: u64, bytes: &[u8]) -> Result<(), NtStatus> {
    copy(Sysno::NtWriteVirtualMemory, at, bytes.as_ptr() as usize as u64, bytes.len())
}

/// Read `bytes` from the caller's `at`, likewise.
fn take(at: u64, bytes: &mut [u8]) -> Result<(), NtStatus> {
    copy(Sysno::NtReadVirtualMemory, at, bytes.as_mut_ptr() as usize as u64, bytes.len())
}

fn copy(nr: Sysno, theirs: u64, ours: u64, n: usize) -> Result<(), NtStatus> {
    let mut moved = 0u64;
    match crate::stubs::call(nr, &[Handle::CURRENT_PROCESS.0, theirs, ours, n as u64, addr_of(&mut moved)]) {
        0 if theirs != 0 => Ok(()),
        _ => Err(NtStatus::ACCESS_VIOLATION),
    }
}

/// What a call answers.
pub(crate) fn code(r: Result<(), NtStatus>) -> u32 {
    r.map_or_else(|s| s.0, |()| NtStatus::SUCCESS.0)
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
pub fn private(name: &[u8]) -> Option<u64> {
    [atom::private, audit::private, info::private, keys::private, memory::private, names::private, profile::private]
        .iter()
        .find_map(|f| f(name))
}
