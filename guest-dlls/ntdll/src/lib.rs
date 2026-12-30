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
//!   The C runtime names of `string.h`, `stdlib.h`, `ctype.h` and
//!   `stdio.h` are in the `crt*` modules over the host-tested `crt` crate
//!   (D1271).
//! - M11: SIDs and access masks ([`sid`]), access control lists ([`acl`]),
//!   security descriptors ([`secdesc`], [`objsec`]), tokens and privileges
//!   ([`token`]) and boundary descriptors ([`boundary`]), D1273.
//! - P03 (D1275): the containers and algorithms programs embed, over the
//!   logic of `rtl`: [`bitmap`], [`digest`], [`trees`], [`table`],
//!   [`atoms`], [`handletable`], [`hashtable`], [`rtlres`], [`zones`] and
//!   [`compress`].
//! - The process initialization: the runtime calls this DLL's entry point
//!   with `DLL_PROCESS_ATTACH` before every other DLL's (D46), which
//!   creates the process heap, the PEB lock and the TLS bitmaps.
//!
//! ntdll imports nothing (checked by `cargo xtask check-guest-binaries`).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

pub mod acl;
pub mod actctx;
pub mod addrtext;
pub mod atoms;
pub mod bitmap;
pub mod boundary;
pub mod compress;
pub mod convert;
mod copies;
pub mod critsec;
pub mod crtctype;
pub mod crtfmt;
pub mod crtmem;
pub mod crtnarrow;
pub mod crtnum;
pub mod crtpath;
pub mod crtsort;
pub mod crtstr;
pub mod crtwide;
pub mod dbgprint;
pub mod debug;
pub mod debuginfo;
pub mod delayload;
pub mod digest;
pub mod dlldir;
pub mod env;
pub mod etw;
pub mod except;
#[cfg(target_arch = "x86")]
mod except32;
mod exit;
pub mod fls;

// x64 function tables; not part of x86 (D1131).
#[cfg(not(target_arch = "x86"))]
pub mod functable;
pub mod handletable;
pub mod hashtable;
pub mod heap;
pub mod heapextra;
pub mod icb;
pub mod image;
pub mod isolation;
mod keynotify;
pub mod math;
mod mem;
pub mod message;
pub mod misc;
pub mod modlock;
pub mod names;
pub mod normalize;
pub mod ntbase;
pub mod objsec;
pub mod oem;
mod ownhandle;
pub mod path;
pub mod pathextra;
pub mod pool;
pub mod process;
pub mod procextra;
pub mod procparams;
mod ptr;
#[cfg(not(target_arch = "x86"))]
pub mod rawsys;
pub mod regkeys;
pub mod resource;
pub mod rtlres;

pub mod secabi;
pub mod secdesc;
pub mod securecache;
#[cfg(target_arch = "x86")]
mod seh32;
pub mod sid;

pub mod apiset;
pub mod dllnotify;
pub mod ldrextra;
pub mod searchpath;
mod shared_list;
#[cfg_attr(target_arch = "x86", path = "slist32.rs")]
pub mod slist;
pub mod strings;
pub mod stubs;
pub mod sync;
pub mod system;
pub mod table;
mod text;
pub mod thread;
pub mod time;
pub mod token;
pub mod tqueue;
pub mod trees;
pub mod twait;
pub mod uilang;
pub mod unloadtrace;
pub mod userproc;
pub mod vectored;
mod waitnode;
pub mod wow64;

pub mod xstate;
pub mod zones;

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

use nt_types::abi::Peb;

/// `DLL_PROCESS_ATTACH`.
const DLL_PROCESS_ATTACH: u32 = 1;

/// ntdll's entry point: process initialization on `DLL_PROCESS_ATTACH`.
/// The module and the reserved pointer.
type Unused = nt_types::Ptr; // raw-address: not read

/// Creates the process heap unless the PEB already has one, then the PEB
/// lock and the TLS bitmaps. Returns FALSE (the runtime then refuses to
/// start the exe) if that fails.
extern "system" fn dll_main(_instance: Unused, reason: u32, _reserved: Unused) -> u32 {
    if reason == DLL_PROCESS_ATTACH {
        let slot = guest_common::field!(ptr::peb(), Peb.process_heap);
        if slot.read() == 0 {
            let Some(h) = heap::create_process_heap() else { return 0 };
            slot.write(h.raw());
        }
        if !process::init() {
            return 0;
        }
        actctx::init();
        debug::initial_breakpoint();
    }
    1
}
