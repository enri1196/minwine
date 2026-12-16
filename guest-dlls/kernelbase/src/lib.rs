//! Our kernelbase.dll (plan M4): thin Win32 wrappers over our ntdll.
//!
//! - [`process`]: ids, exit, startup information, std handles, handle
//!   functions, error modes and the last error;
//! - [`file`], [`fileops`], [`find`], [`volume`]: files by handle and by
//!   path, directory listings, the volume;
//! - [`memory`]: `Virtual*`, `Heap*`, `Local*`/`Global*`;
//! - [`tls`]: TLS and FLS;
//! - [`sync`]: events, mutexes, semaphores, waits, condition variables,
//!   one-time initialization, address waits, barriers (M6);
//! - [`thread`]: threads (M6);
//! - [`fiber`]: fibers (M11, D795);
//! - [`pool`]: the thread pool (M6);
//! - [`module`]: `LoadLibrary`, `GetProcAddress`, module names;
//! - [`env`]: the environment and the command line;
//! - [`registry`], [`registry_a`]: the `Reg*` functions of the registry
//!   API sets (M9 Task 19, D307);
//! - [`time`], [`version`], [`string`], [`console`], [`error`]
//!   (`FormatMessage`);
//! - [`security`]: read-only process tokens (D543);
//! - [`symlink`]: symbolic links (M11, D833);
//! - [`uilang`]: UI-language settings and information (M9 Task 41, D667);
//! - [`except`]: `RaiseException`, the unhandled-exception filter, thread
//!   contexts and the extended context (M7).
//!
//! Every NT call goes through ntdll ([`imports`]); kernelbase never calls
//! the host. Heap allocation, pointer encoding and critical sections are
//! forwarders to ntdll (`exports.def`), as on Windows.

#![no_std]
#![allow(non_snake_case)]
// The i686 build holds only the modules ported so far (D1109); what they
// leave unused is used by the modules still to come.
#![cfg_attr(target_arch = "x86", allow(dead_code, unused_imports, unused_variables))]

extern crate alloc;

#[cfg(not(target_arch = "x86"))]
pub mod actctx;
pub mod ansi;
mod base;
#[cfg(not(target_arch = "x86"))]
pub mod console;
#[cfg(not(target_arch = "x86"))]
mod copy;
#[cfg(not(target_arch = "x86"))]
pub mod cpu;
#[cfg(not(target_arch = "x86"))]
pub mod create;
#[cfg(not(target_arch = "x86"))]
pub mod env;
#[cfg(not(target_arch = "x86"))]
pub mod error;
#[cfg(not(target_arch = "x86"))]
pub mod except;
#[cfg(not(target_arch = "x86"))]
pub mod fiber;
pub mod file;
#[cfg(not(target_arch = "x86"))]
pub mod file_version;
#[cfg(not(target_arch = "x86"))]
pub mod fileops;
#[cfg(not(target_arch = "x86"))]
pub mod find;
#[cfg(not(target_arch = "x86"))]
pub mod firmware;
mod imports;
#[cfg(not(target_arch = "x86"))]
pub mod iocp;
#[cfg(not(target_arch = "x86"))]
pub mod mapping;
#[cfg(not(target_arch = "x86"))]
pub mod memory;
#[cfg(not(target_arch = "x86"))]
pub mod mitigation;
#[cfg(not(target_arch = "x86"))]
pub mod module;
#[cfg(not(target_arch = "x86"))]
pub mod mui;
#[cfg(not(target_arch = "x86"))]
pub mod notify;
#[cfg(not(target_arch = "x86"))]
pub mod pathcch;
#[cfg(not(target_arch = "x86"))]
pub mod pipe;
#[cfg(not(target_arch = "x86"))]
pub mod pool;
#[cfg(not(target_arch = "x86"))]
pub mod power;
pub mod process;
#[cfg(not(target_arch = "x86"))]
pub mod psapi;
#[cfg(not(target_arch = "x86"))]
pub mod registry;
#[cfg(not(target_arch = "x86"))]
pub mod registry_a;
#[cfg(not(target_arch = "x86"))]
pub mod resource;
#[cfg(not(target_arch = "x86"))]
pub mod security;
#[cfg(not(target_arch = "x86"))]
pub mod shlwapi;
#[cfg(not(target_arch = "x86"))]
pub mod string;
#[cfg(not(target_arch = "x86"))]
pub mod symlink;
#[cfg(not(target_arch = "x86"))]
pub mod sync;
#[cfg(not(target_arch = "x86"))]
pub mod thread;
#[cfg(not(target_arch = "x86"))]
pub mod time;
#[cfg(not(target_arch = "x86"))]
pub mod tls;
#[cfg(not(target_arch = "x86"))]
pub mod uilang;
#[cfg(not(target_arch = "x86"))]
pub mod version;
#[cfg(not(target_arch = "x86"))]
pub mod volume;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

// Every allocation names its allocator (D682 item 3).
guest_common::explicit_allocators_only!();

/// `DLL_PROCESS_DETACH`, `_ATTACH`, `DLL_THREAD_ATTACH`, `_DETACH`.
const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_THREAD_ATTACH: u32 = 2;
const DLL_THREAD_DETACH: u32 = 3;

/// kernelbase's entry point: `UnhandledExceptionFilter` becomes ntdll's
/// unhandled-exception filter (D79); `CtrlRoutine` is registered for the
/// console's control events (D654); every thread joins the list of TEBs
/// `TlsFree` walks and leaves it when it ends; at process detach the main
/// thread's FLS callbacks run, as they do when any thread ends.
extern "system" fn dll_main(_instance: nt_types::Ptr, reason: u32, _reserved: nt_types::Ptr) -> u32 {
    // The i686 build has none of these modules yet (D1109).
    #[cfg(not(target_arch = "x86"))]
    match reason {
        DLL_PROCESS_ATTACH => {
            except::install_unhandled_filter();
            thread::add_teb();
            // Console control events reach CtrlRoutine (D654 item 4).
            console::register_ctrl_routine();
        }
        DLL_THREAD_ATTACH => thread::add_teb(),
        DLL_THREAD_DETACH => thread::remove_teb(),
        DLL_PROCESS_DETACH => tls::run_fls_callbacks(),
        _ => {}
    }
    1
}

#[cfg(not(target_arch = "x86"))]
pub mod nls;
#[cfg(not(target_arch = "x86"))]
pub mod nls_a;
