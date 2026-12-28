//! Our msvcrt.dll (plan M8b, D107, D115, D118, D119): the legacy C
//! runtime that mingw's msvcrt flavour and older MSVC programs import
//! directly. It has its own state, independent of ucrtbase's, and
//! allocates from the process heap. The subset of `docs/m8b-msvcrt-subset.md`
//! that Tasks 07 and 08 own:
//!
//! - [`startup`]: `__set_app_type`, `__getmainargs`, `_initterm`, the data
//!   `__initenv`, `__argv`, `_acmdln`, `_commode` and `_environ`, and the
//!   environment copy with `getenv` and `_putenv`;
//! - [`exit`]: `atexit`, `_onexit`, `__dllonexit`, `exit`, `_exit`,
//!   `_cexit`, `_c_exit` and `_amsg_exit`;
//! - [`errno`]: the per-thread data, `_errno` and `__doserrno`;
//! - [`heap`]: `malloc`, `calloc`, `realloc` and `free` on the process heap;
//! - [`lock`]: `_lock` and `_unlock` over the lock table;
//! - [`locale`]: `__lconv_init`, `__mb_cur_max` and the "C" locale's `lconv`;
//! - [`lowio`]: descriptors over HANDLEs, `_fmode`; [`files`]: the file
//!   system by name; [`stdio`]: the public `FILE` streams and `_iob`;
//! - [`printf`]: the printf and scanf family, with the variadic entry
//!   thunks in [`ptr`];
//! - [`string`]: the stateless string and memory functions; `memset` and
//!   `strlen` are guest-common's assembly, exported by `exports.def`
//!   aliases;
//! - [`exception`]: the C++ class of that name; [`cxxeh`]: C++ exceptions and
//!   casts, `set_terminate` and its kin (D1329);
//! - [`text`]: the rest of the strings, the character classes, the multibyte
//!   and number-text functions, over the crate `crt-text` ucrtbase shares
//!   (D1322);
//! - `vc6`: what only 32-bit programs import (D1150).
//!
//! Every OS call goes through kernelbase or ntdll ([`imports`]); stateless
//! logic is in `crates/crt`.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

#[macro_use]
mod macros;
pub mod console;
/// A static NUL-terminated UTF-16 string of ASCII `text`.
#[macro_export]
macro_rules! wide {
    ($text:literal) => {{
        const N: usize = $text.len() + 1;
        static W: [u16; N] = {
            let mut w = [0; N];
            let mut i = 0;
            while i + 1 < N {
                w[i] = $text[i] as u16;
                i += 1;
            }
            w
        };
        &W
    }};
}

pub mod convert;
pub mod cxxeh;
pub mod errno;
pub mod exception;
#[cfg(not(target_arch = "x86"))]
mod exception64;
pub mod exit;
pub mod files;
pub mod heap;
mod imports;
pub mod locale;
pub mod lock;
pub mod lowio;
pub mod math;
pub mod names;
pub mod popen;
pub mod printf;
pub mod process;
mod ptr;
pub mod scanf;
pub mod startup;
pub mod stdio;
pub mod streams;
pub mod string;
pub mod text;
pub mod time;
pub mod utility;
#[cfg(target_arch = "x86")]
mod vc6;

use nt_types::Ptr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// crt-text's scratch names its allocator.
guest_common::explicit_allocators_only!();

vcruntime_eh::assembly!(cxxeh::Vcrt);

guest_common::dll_entry!(dll_main);

const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;

/// msvcrt's entry point: its state is set up once at process attach, and
/// a failure undoes what was done, in reverse order, and fails the load.
/// At detach the bytes a stream still holds are written, as a fallback,
/// unless `_exit` or `_amsg_exit` ended the process (D121); `FreeLibrary`
/// (a detach with `reserved` NULL) also gives the FLS slot back, so its
/// callback is not called after msvcrt is unloaded.
extern "system" fn dll_main(_instance: Ptr, reason: u32, reserved: Ptr) -> u32 {
    let reserved = nt_types::wide(reserved);
    match reason {
        DLL_PROCESS_ATTACH => {
            heap::init();
            locale::init();
            if !lock::init() {
                return 0;
            }
            if !errno::init() {
                lock::rollback();
                return 0;
            }
            if !exit::init() {
                errno::rollback();
                lock::rollback();
                return 0;
            }
            if !lowio::init() {
                exit::rollback();
                errno::rollback();
                lock::rollback();
                return 0;
            }
            stdio::init();
            utility::init();
            crt_text::conio::init();
            text::multibyte::init();
            time::init();
            if !startup::init() {
                stdio::rollback();
                lowio::rollback();
                exit::rollback();
                errno::rollback();
                lock::rollback();
                return 0;
            }
        }
        DLL_PROCESS_DETACH => {
            if exit::flush_at_detach() {
                crt_text::stdio::flush_at_detach(text::Vc);
            }
            if reserved == 0 {
                errno::rollback();
            }
        }
        _ => {}
    }
    1
}
