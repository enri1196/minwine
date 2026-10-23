//! Our kernelbase.dll (plan M4): thin Win32 wrappers over our ntdll.
//!
//! - [`process`]: ids, exit, startup information, std handles, handle
//!   functions, error modes and the last error;
//! - [`file`], [`fileops`], [`find`], [`volume`]: files by handle and by
//!   path, directory listings, the volume;
//! - [`memory`]: `Virtual*`, `Heap*`, `Local*`/`Global*`;
//! - [`tls`]: TLS and FLS;
//! - [`module`]: `LoadLibrary`, `GetProcAddress`, module names;
//! - [`env`]: the environment and the command line;
//! - [`time`], [`version`], [`string`], [`console`], [`error`]
//!   (`FormatMessage`).
//!
//! Every NT call goes through ntdll ([`imports`]); kernelbase never calls
//! the host. Heap allocation, pointer encoding and critical sections are
//! forwarders to ntdll (`exports.def`), as on Windows.

#![no_std]
#![allow(non_snake_case)]

mod base;
pub mod console;
pub mod env;
pub mod error;
pub mod file;
pub mod fileops;
pub mod find;
mod imports;
pub mod memory;
pub mod module;
pub mod process;
mod ptr;
pub mod string;
pub mod time;
pub mod tls;
pub mod version;
pub mod volume;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

/// `DLL_PROCESS_DETACH`.
const DLL_PROCESS_DETACH: u32 = 0;

/// kernelbase's entry point: at process detach the main thread's FLS
/// callbacks run, as they do when a thread ends.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason == DLL_PROCESS_DETACH {
        tls::run_fls_callbacks();
    }
    1
}
