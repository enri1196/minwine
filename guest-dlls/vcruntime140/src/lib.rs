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
//!   ([`state`]), over the glue in the `vcruntime_eh` crate (shared with
//!   vcruntime140_1, D682 item 5) and the engine in `crt::cxxeh`.
//! - [`std`]: `__std_terminate`, `_purecall`, `__std_exception_copy` and
//!   `__std_exception_destroy`.

#![no_std]

use nt_types::Ptr;

#[allow(non_snake_case)]
mod imports;
pub mod memory;
pub mod rtti;
pub mod state;
pub mod std;
pub mod throw;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// The guarded caller and the catch callback, over this DLL's runtime.
vcruntime_eh::assembly!(state::Vcr);

/// `DllMain`: allocate the FLS slot of the thread exception block at
/// process attach, and give it back when the DLL is unloaded. At the end of
/// the process (`reserved` not NULL, Learn "DllMain") the memory goes with it.
extern "system" fn dll_main(_instance: Ptr, reason: u32, reserved: Ptr) -> u32 {
    const DLL_PROCESS_DETACH: u32 = 0;
    const DLL_PROCESS_ATTACH: u32 = 1;
    match reason {
        DLL_PROCESS_ATTACH => state::attach().into(),
        DLL_PROCESS_DETACH if reserved == 0 => {
            state::detach();
            1
        }
        _ => 1,
    }
}

guest_common::dll_entry!(dll_main);
