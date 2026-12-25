//! The NT calls of the base API's breadth work (M11 P05, D1169), by family.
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
            pub extern "system" fn $nt($($arg: $ty),*) -> u32 {
                #[inline(always)]
                fn body($($arg: $ty),*) -> u32 $body
                body($($arg),*)
            }

            #[cfg(not(target_arch = "x86"))]
            #[allow(non_snake_case, clippy::unnecessary_cast)]
            #[inline(never)]
            extern "system" fn $raw($($arg: u64),*) -> u32 {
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

pub mod names;
pub mod token;

/// The private implementation of the export `name`, if it has one here.
#[cfg(not(target_arch = "x86"))]
pub fn private(name: &[u8]) -> Option<u64> {
    [names::private].iter().find_map(|f| f(name))
}
