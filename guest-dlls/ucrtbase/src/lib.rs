//! Our ucrtbase.dll (plan M8b, D103 to D107): the Universal C Runtime,
//! reached through the `api-ms-win-crt-*` API sets.
//!
//! - [`startup`]: argv, the environment, the initializer and onexit
//!   tables, the app type and default modes;
//! - [`exit`]: `exit`, `_exit`, `quick_exit`, `abort` and friends;
//! - [`heap`]: `malloc` and friends on the process heap;
//! - [`errno`]: per-thread data and `errno`;
//! - [`invalid`]: the invalid-parameter handlers;
//! - [`lowio`]: descriptors over HANDLEs; [`stdio`]: streams;
//! - [`printf`]: `__stdio_common_v*printf` over `crt::printf`; [`scanf`]: `__stdio_common_v*scanf` over `crt::scanf`;
//! - [`signal`]: `signal`, `raise`, `_seh_filter_exe`, `_seh_filter_dll`;
//! - [`process`]: spawn, exec, `_cwait`, `_pipe` and the module helpers
//!   (D674 to D676);
//! - [`string`]: strings, memory and character classes; [`mbcs`]: the
//!   multibyte-code-page functions (D896);
//! - [`convert`]: `strtol`, `strtod`, `atoi`, `_itoa`;
//! - [`conio`]: console input and output without stdio (D656);
//! - [`locale`]: D107 locales, per-thread state and conversions; [`time`]: UTC clock.
//!
//! Every OS call goes through kernelbase or ntdll ([`imports`]). The mem
//! functions and `strlen` are guest-common's single assembly copy,
//! exported by `exports.def` aliases (D103).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

/// An export's parameter as its core takes it: a pointer-wide one (`Ptr`)
/// widened to 64 bits (D1150), with its sign for an `intptr_t` (`SPtr`), any
/// other unchanged.
macro_rules! arg {
    (Ptr, $a:ident) => {
        nt_types::wide($a)
    };
    (SPtr, $a:ident) => {
        nt_types::wide_s($a)
    };
    ($t:tt, $a:ident) => {
        $a
    };
}

/// A plain export and its OS-mode twin over one core that takes the CRT
/// state first (D154, D887): the plain name passes `State::App`, the twin
/// `State::Os`. The core is the only body, so the two cannot drift apart.
macro_rules! twin {
    ($(#[$m:meta])* $name:ident, $o_name:ident => $core:ident($($a:ident: $t:tt),* $(,)?) $(-> $r:ty)?) => {
        $(#[$m])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t),*) $(-> $r)? {
            $core($crate::errno::State::App $(, arg!($t, $a))*)
        }

        #[doc = concat!("`", stringify!($name), "`'s OS-mode twin: the OS CRT state (D154, D887).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name($($a: $t),*) $(-> $r)? {
            $core($crate::errno::State::Os $(, arg!($t, $a))*)
        }
    };
}

/// A `_l` export and its OS-mode twin over a core that reads no locale
/// (D889, D895): the plain function's own core, the `_locale_t` (the last
/// argument) not read. The plain name passes `State::App`, the twin
/// `State::Os`, for the `errno` and handler a failure reports through.
macro_rules! twin_l {
    ($(#[$m:meta])* $name:ident, $o_name:ident => $core:ident($($a:ident: $t:tt),* $(,)?) $(-> $r:ty)?) => {
        $(#[$m])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t,)* _locale: nt_types::Ptr) $(-> $r)? {
            $core($crate::errno::State::App $(, arg!($t, $a))*)
        }

        #[doc = concat!("`", stringify!($name), "`'s OS-mode twin: the OS CRT state (D154, D895).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name($($a: $t,)* _locale: nt_types::Ptr) $(-> $r)? {
            $core($crate::errno::State::Os $(, arg!($t, $a))*)
        }
    };
}

pub mod aligned;
#[cfg(target_arch = "x86")]
mod ci32;
mod classes;
pub mod conio;
pub mod convert;
pub mod cxxeh;
pub mod cxxstate;
pub mod errno;
pub mod exit;
pub mod files;
pub mod fp_control;
pub mod fsops;
pub mod heap;
mod imports;
pub mod invalid;
pub mod locale;
pub mod lowio;
pub mod math;
pub mod mbcs;
pub mod printf;
pub mod process;
mod ptr;
pub mod scanf;
pub mod secure;
pub mod signal;
pub mod splitpath;
pub mod startup;
pub mod stdio;
pub mod string;
mod tempnames;
pub mod thread;
pub mod utility;

use nt_types::Ptr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

// D913: the guarded caller and the catch callback of ucrtbase's own C++
// exception functions (`cxxeh`), over its runtime.
vcruntime_eh::assembly!(cxxeh::Ucrt);

// Every allocation of ucrtbase's own names its allocator (D682 item 3);
// malloc stays the allocator it implements.
guest_common::explicit_allocators_only!();

const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;

/// ucrtbase's entry point: the heap, per-thread data, descriptors and
/// streams at attach (D104); a final flush at detach, whichever exit path
/// led to it (D891).
extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    match reason {
        DLL_PROCESS_ATTACH => {
            heap::init();
            startup::init();
            if !errno::init() {
                return 0;
            }
            invalid::init();
            exit::init();
            lowio::init();
            stdio::init();
            utility::init();
            conio::init();
            locale::init();
            string::init();
            mbcs::init();
        }
        DLL_PROCESS_DETACH => {
            stdio::flush_all();
        }
        _ => {}
    }
    1
}

pub mod time;
