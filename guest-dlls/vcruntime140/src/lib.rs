//! Our vcruntime140.dll (plan M8b Tasks 12 and 14, D103, D164, D165, D168):
//! the part of the Visual C++ runtime that programs built with `/MD`
//! import directly.
//!
//! - `memcpy`, `memmove`, `memset` and `memcmp` are guest-common's single
//!   assembly copy (D11, D103), exported by `exports.def` aliases; no
//!   second Rust copy exists that compiler lowering could call back into.
//! - `memchr` is in [`memory`].
//! - `__C_specific_handler`, `strchr` and `strstr` are export forwarders
//!   to ntdll's and ucrtbase's.
//! - C++ exceptions: `_CxxThrowException` and `__CxxFrameHandler3`
//!   ([`throw`]), `__current_exception` and `__current_exception_context`
//!   ([`state`]), over the glue in [`eh`] (shared with vcruntime140_1) and
//!   the engine in `crt::cxxeh`; the assembly is in `ptr`.
//! - [`std`]: `__std_terminate`, `_purecall`, `__std_exception_copy` and
//!   `__std_exception_destroy`.

#![no_std]

// The callback and guard functions are called only from the assembly,
// which is Windows-only.
#[cfg_attr(not(windows), allow(dead_code))]
pub mod eh;
#[allow(non_snake_case)]
mod imports;
pub mod memory;
mod ptr;
pub mod state;
pub mod std;
pub mod throw;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

/// `DllMain`: allocate the FLS slot of the thread exception block at
/// process attach.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH && !state::attach() {
        return 0;
    }
    1
}

guest_common::dll_entry!(dll_main);
