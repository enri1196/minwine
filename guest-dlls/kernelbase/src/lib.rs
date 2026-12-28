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
//! - [`secbase`]: access control lists, SIDs, security descriptors and
//!   thread tokens; [`audit`]: the audit messages (M11, D1281);
//! - [`shl_str`], [`shl_path`], [`shl_url`], [`shl_reg`]: shlwapi's string, path, URL
//!   and registry functions (M11, D1324);
//! - [`symlink`]: symbolic links (M11, D833); [`dosdev`]: DOS device names
//!   and the volumes' names and mount points (M11, D1304);
//! - [`procinfo`], [`residency`]: process and system information, code
//!   writes, page locks and page advice (M11, D1111, D1112);
//! - [`uilang`]: UI-language settings and information (M9 Task 41, D667);
//! - [`debug`]: the debugger's functions and `OutputDebugString` (D1326);
//! - [`except`]: `RaiseException`, the unhandled-exception filter, thread
//!   contexts and the extended context (M7).
//!
//! Every NT call goes through ntdll ([`imports`]); kernelbase never calls
//! the host. Heap allocation, pointer encoding and critical sections are
//! forwarders to ntdll (`exports.def`), as on Windows.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

pub mod actctx;
pub mod ansi;
mod answer;
pub mod audit;
mod base;
pub mod beep;
pub mod comm;
pub mod computername;
pub mod console;
mod copy;
pub mod cpu;
pub mod cpu_sets;
pub mod create;
pub mod cycles;
mod datafile;
pub mod debug;
pub mod dosdev;
pub mod env;
pub mod error;
pub mod except;
pub mod fiber;
pub mod file;
pub mod file2;
pub mod file_version;
pub mod fileops;
pub mod find;
pub mod firmware;
pub mod hooks;
mod imports;
mod io;
pub mod iocp;
mod list;
pub mod mapping;
pub mod memory;
pub mod mitigation;
pub mod module;
pub mod mui;
pub mod notify;
mod nt;
mod owned;
pub mod pathcch;
pub mod pipe;
pub mod pool;
pub mod power;
pub mod process;
pub mod procinfo;
pub mod psapi;
pub mod pss;
mod ptr;
pub mod registry;
pub mod registry_a;
pub mod residency;
pub mod resource;
pub mod search;
pub mod secbase;
pub mod security;
pub mod shl_com;
pub mod shl_path;
pub mod shl_reg;
pub mod shl_str;
pub mod shl_url;
pub mod shlwapi;
pub mod string;
pub mod symlink;
pub mod sync;
mod text;
pub mod thread;
pub mod time;
pub mod timezones;
pub mod tls;
pub mod tokens;
pub mod uilang;
pub mod version;
pub mod volume;
pub mod wer;
pub mod working_set;

use guest_common::handle;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

// Every allocation names its allocator (D682 item 3).
guest_common::explicit_allocators_only!();

/// `DLL_PROCESS_DETACH`, `_ATTACH`, `DLL_THREAD_DETACH`.
const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_THREAD_DETACH: u32 = 3;

/// kernelbase's entry point: `UnhandledExceptionFilter` becomes ntdll's
/// unhandled-exception filter (D79); `CtrlRoutine` is registered for the
/// console's control events (D654); a thread that ends frees its TLS
/// expansion slots and the fiber it was made into; at process detach the main thread's FLS callbacks run,
/// as they do when any thread ends.
extern "system" fn dll_main(_instance: nt_types::Ptr, reason: u32, _reserved: nt_types::Ptr) -> u32 {
    match reason {
        DLL_PROCESS_ATTACH => {
            except::install_unhandled_filter();
            // Console control events reach CtrlRoutine (D654 item 4).
            console::register_ctrl_routine();
        }
        DLL_THREAD_DETACH => {
            fiber::free_converted();
            tls::free_expansion_slots();
        }
        DLL_PROCESS_DETACH => tls::run_fls_callbacks(),
        _ => {}
    }
    1
}

pub mod namespace;
pub mod nls;
pub mod nls_a;
pub mod nls_calendar;
pub mod nls_scripts;
pub mod nls_text;
pub mod nls_user;
