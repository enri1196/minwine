//! Our msvcrt.dll (plan M8b, D107, D115, D118, D119): the legacy C
//! runtime that mingw's msvcrt flavour and older MSVC programs import
//! directly. It has its own state, independent of ucrtbase's, and
//! allocates from the process heap. Only the Task 07 subset exists so far:
//!
//! - [`startup`]: `__set_app_type`, `__getmainargs`, `_initterm`, the data
//!   `__initenv`, `__argv`, `_acmdln` and `_commode`, and the environment
//!   copy;
//! - [`exit`]: `atexit`, `_onexit`, `__dllonexit`, `exit`, `_exit`,
//!   `_cexit`, `_c_exit` and `_amsg_exit`;
//! - [`errno`]: the per-thread data, `_errno` and `__doserrno`;
//! - [`heap`]: `malloc`, `calloc`, `realloc` and `free` on the process heap;
//! - [`lock`]: `_lock` and `_unlock` over the lock table;
//! - [`locale`]: `__lconv_init`, `__mb_cur_max` and the "C" locale's `lconv`.
//!
//! Every OS call goes through kernelbase or ntdll ([`imports`]); stateless
//! logic is in `crates/crt`.

#![no_std]
#![allow(non_snake_case)]

pub mod errno;
pub mod exit;
pub mod heap;
mod imports;
pub mod locale;
pub mod lock;
pub mod startup;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;

/// msvcrt's entry point: its state is set up once at process attach, and
/// a failure undoes what was done, in reverse order, and fails the load.
/// `FreeLibrary` (a detach with `reserved` NULL) gives the FLS slot back,
/// so its callback is not called after msvcrt is unloaded; at process exit
/// nothing needs undoing.
extern "system" fn dll_main(_instance: u64, reason: u32, reserved: u64) -> u32 {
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
            if !startup::init() {
                exit::rollback();
                errno::rollback();
                lock::rollback();
                return 0;
            }
        }
        DLL_PROCESS_DETACH if reserved == 0 => errno::rollback(),
        _ => {}
    }
    1
}
