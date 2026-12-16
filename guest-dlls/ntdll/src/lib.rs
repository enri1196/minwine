//! Our ntdll.dll (plan M3, §3.1).
//!
//! - [`stubs`]: the syscall stubs. They build a `RawCall` and call through
//!   the gate page; they never issue a `syscall` instruction. `Zw*` are
//!   aliases (`exports.def`). The `Ldr*` stubs are `Local` calls into the
//!   runtime's loader.
//! - Rtl basics: [`strings`], [`convert`] (ANSI 1252 and UTF-8),
//!   [`misc`] (memory, integers, errors), [`heap`], [`critsec`]. Their
//!   logic lives in the host-tested `rtl` crate.
//! - M4: DOS paths and the current directory ([`path`]), environment
//!   blocks ([`env`]), time ([`time`]), the process-wide state
//!   ([`process`]: PEB lock, exit, pointer encoding, version) and image
//!   headers and the LDR lists ([`image`]).
//! - M6: threads ([`thread`]: where every thread starts and ends), address
//!   waits and the locks on them ([`sync`]: SRW locks, condition
//!   variables, run-once, barriers), critical sections that wait, per-heap
//!   locks, SLists ([`slist`]), FLS ([`fls`]) and the thread pool
//!   ([`pool`]: the `Tp*` functions).
//! - M7: structured exception handling ([`except`]: dispatch, raising,
//!   unwinding, `__C_specific_handler`, setjmp/longjmp, thread contexts),
//!   dynamic function tables ([`functable`]) and the legacy extended
//!   context ([`xstate`]). The unwinding logic lives in `rtl`.
//! - M9 Task 41: UI languages ([`uilang`]: the settings, the TEB's
//!   language lists and the `Nt*UILanguage*` calls handled in ntdll) and
//!   delay-load resolution ([`delayload`]).
//! - M11: the DLL directory of `SetDllDirectory` ([`dlldir`], D908), and
//!   raw `syscall` instructions, which the runtime resumes in [`rawsys`]
//!   (D953).
//! - The process initialization: the runtime calls this DLL's entry point
//!   with `DLL_PROCESS_ATTACH` before every other DLL's (D46), which
//!   creates the process heap, the PEB lock and the TLS bitmaps.
//!
//! ntdll imports nothing (checked by `cargo xtask check-guest-binaries`).

#![no_std]
#![allow(non_snake_case)]
// The i686 build holds only the modules ported so far (D1109); what they
// leave unused is used by the modules still to come.
#![cfg_attr(target_arch = "x86", allow(dead_code, unused_imports, unused_variables))]

extern crate alloc;

#[cfg(not(target_arch = "x86"))]
pub mod actctx;
#[cfg(not(target_arch = "x86"))]
pub mod convert;
#[cfg(not(target_arch = "x86"))]
pub mod critsec;
#[cfg(not(target_arch = "x86"))]
pub mod crtstr;
#[cfg(not(target_arch = "x86"))]
pub mod delayload;
#[cfg(not(target_arch = "x86"))]
pub mod dlldir;
#[cfg(not(target_arch = "x86"))]
pub mod env;
#[cfg(not(target_arch = "x86"))]
pub mod etw;
#[cfg(not(target_arch = "x86"))]
pub mod except;
#[cfg(not(target_arch = "x86"))]
pub mod fls;
#[cfg(not(target_arch = "x86"))]
pub mod functable;
#[cfg(not(target_arch = "x86"))]
pub mod heap;
#[cfg(not(target_arch = "x86"))]
pub mod icb;
#[cfg(not(target_arch = "x86"))]
pub mod image;
#[cfg(not(target_arch = "x86"))]
pub mod math;
#[cfg(not(target_arch = "x86"))]
pub mod message;
#[cfg(not(target_arch = "x86"))]
pub mod misc;
#[cfg(not(target_arch = "x86"))]
pub mod path;
#[cfg(not(target_arch = "x86"))]
pub mod pool;
#[cfg(not(target_arch = "x86"))]
pub mod process;
pub mod procparams;
mod ptr;
#[cfg(not(target_arch = "x86"))]
pub mod rawsys;
#[cfg(not(target_arch = "x86"))]
pub mod resource;
#[cfg(not(target_arch = "x86"))]
pub mod slist;
#[cfg(not(target_arch = "x86"))]
pub mod strings;
pub mod stubs;
#[cfg(not(target_arch = "x86"))]
pub mod sync;
#[cfg(not(target_arch = "x86"))]
pub mod thread;
#[cfg(not(target_arch = "x86"))]
pub mod time;
#[cfg(not(target_arch = "x86"))]
pub mod tqueue;
#[cfg(not(target_arch = "x86"))]
pub mod uilang;
#[cfg(target_arch = "x86")]
pub mod wow64;
#[cfg(not(target_arch = "x86"))]
pub mod xstate;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));
// The system call exports (D1029): `NtX` and `ZwX` are a 32-byte stub of
// Windows' shape, `mov r10, rcx; mov eax, N`, that jumps to the Rust
// function `NtX`; `N` is the export's raw-syscall number (D953). Generated
// by guest-build from exports.def.
#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/syscall_stubs.s")));

guest_common::dll_entry!(dll_main);

// Every allocation names its allocator (D682 item 3): the activation
// frames' `Box<_, ProcessHeap>` (D689).
guest_common::explicit_allocators_only!();

#[cfg(not(target_arch = "x86"))]
use nt_types::abi::Peb;

/// `DLL_PROCESS_ATTACH`.
const DLL_PROCESS_ATTACH: u32 = 1;

/// ntdll's entry point: process initialization on `DLL_PROCESS_ATTACH`.
/// Creates the process heap unless the PEB already has one, then the PEB
/// lock and the TLS bitmaps. Returns FALSE (the runtime then refuses to
/// start the exe) if that fails.
extern "system" fn dll_main(_instance: nt_types::Ptr, reason: u32, _reserved: nt_types::Ptr) -> u32 {
    // The i686 build has no process heap, PEB lock or activation contexts
    // yet: their modules are not ported (D1109).
    #[cfg(not(target_arch = "x86"))]
    if reason == DLL_PROCESS_ATTACH {
        let slot = guest_common::field!(ptr::peb(), Peb.process_heap);
        if slot.read() == 0 {
            let h = heap::create(rtl::heap::HEAP_GROWABLE, 0);
            if h == 0 {
                return 0;
            }
            slot.write(h);
        }
        if !process::init() {
            return 0;
        }
        actctx::init();
    }
    1
}
