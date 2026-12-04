//! msvcrt's per-thread data and `errno` (D119), as ucrtbase's (D104) but
//! in msvcrt's own FLS slot, so the two CRTs' `errno` never alias.
//!
//! Each thread's data is a zeroed process-heap block found through the
//! slot, whose callback frees it when the thread ends, so threads the CRT
//! did not create are covered too. Looking it up preserves the thread's
//! last error, as Windows' msvcrt does: CRT calls must not disturb
//! `GetLastError`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::ptr;

use crate::heap;
use crate::imports::{FlsAlloc, FlsFree, FlsGetValue, FlsSetValue, GetLastError, SetLastError};

pub const ENOENT: i32 = 2;
pub const EBADF: i32 = 9;
pub const ENOMEM: i32 = 12;
pub const EACCES: i32 = 13;
pub const EEXIST: i32 = 17;
pub const EINVAL: i32 = 22;
pub const EMFILE: i32 = 24;
pub const ENOSPC: i32 = 28;
pub const ERANGE: i32 = 34;
pub const EILSEQ: i32 = 42;

/// Offsets in the per-thread block.
pub mod field {
    pub const ERRNO: u64 = 0;
    pub const DOSERRNO: u64 = 4;
    /// `strtok`'s and `wcstok`'s saved positions.
    pub const STRTOK: u64 = 8;
    pub const WCSTOK: u64 = 16;
    pub const LCONV: u64 = 24;
    pub const LOCALE_QUERY: u64 = 176;
    /// `rand`'s state and whether it was seeded (D178).
    pub const RAND: u64 = 432;
    /// The `tm` the time conversions share (D178).
    pub const TM: u64 = 440;
    /// D192: generation of the public lconv object; zero means never built.
    pub const LCONV_GENERATION: u64 = 480;
    pub const SIZE: u64 = 488;
}

// guest-common's `lconv` writes a whole `crt::abi::Lconv` at `LCONV`.
const _: () = assert!(field::LOCALE_QUERY - field::LCONV >= core::mem::size_of::<crt::abi::Lconv>() as u64);

/// `FLS_OUT_OF_INDEXES`.
const NO_SLOT: u32 = u32::MAX;

static SLOT: AtomicU32 = AtomicU32::new(NO_SLOT);
/// Used when a thread's block cannot be allocated, so `errno` still has
/// somewhere to live.
static FALLBACK: [AtomicU64; (field::SIZE / 8) as usize] = [const { AtomicU64::new(0) }; (field::SIZE / 8) as usize];

extern "system" fn free_block(block: u64) {
    if block != fallback() {
        heap::release(block);
    }
}

fn fallback() -> u64 {
    FALLBACK.as_ptr() as u64
}

/// Called from `DLL_PROCESS_ATTACH`, after the heap; false when no slot
/// is left.
pub fn init() -> bool {
    let slot = FlsAlloc(free_block as *const () as u64);
    SLOT.store(slot, Ordering::Relaxed);
    slot != NO_SLOT
}

/// Undo [`init`]: when a later part of the attach fails, and when
/// `FreeLibrary` unloads msvcrt, so no thread's exit calls into an
/// unloaded callback. `FlsFree` frees every thread's block through it.
pub fn rollback() {
    let slot = SLOT.swap(NO_SLOT, Ordering::Relaxed);
    if slot != NO_SLOT {
        FlsFree(slot);
    }
}

/// This thread's block.
pub fn ptd() -> u64 {
    let slot = SLOT.load(Ordering::Relaxed);
    if slot == NO_SLOT {
        return fallback();
    }
    let saved = GetLastError();
    let mut block = FlsGetValue(slot);
    if block == 0 {
        block = heap::alloc(field::SIZE, true);
        if block == 0 || FlsSetValue(slot, block) == 0 {
            heap::release(block);
            block = fallback();
        }
    }
    SetLastError(saved);
    block
}

pub fn set(e: i32) {
    ptr::write_u32(ptd() + field::ERRNO, e as u32);
}

/// `int *_errno(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _errno() -> u64 {
    ptd() + field::ERRNO
}

/// `unsigned long *__doserrno(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __doserrno() -> u64 {
    ptd() + field::DOSERRNO
}

pub fn get() -> i32 {
    ptr::read_u32(ptd() + field::ERRNO) as i32
}

pub fn set_doserrno(e: u32) {
    ptr::write_u32(ptd() + field::DOSERRNO, e);
}

/// Windows' `errno` for an OS error code, by the C runtime's table.
pub fn errno_of(os: u32) -> i32 {
    match os {
        2 | 3 | 15 | 18 | 53 | 67 | 161 | 206 => ENOENT,
        4 => EMFILE,
        5 | 12 | 16 | 19..=36 | 65 | 82 | 83 | 108 | 132 | 158 | 167 => EACCES,
        6 | 114 | 130 => EBADF,
        7..=9 | 1816 => ENOMEM,
        10 => 7,             // E2BIG
        11 | 188..=202 => 8, // ENOEXEC
        17 => 18,            // EXDEV
        80 | 183 => EEXIST,
        89 | 164 | 215 => 11, // EAGAIN
        109 => 32,            // EPIPE
        112 => ENOSPC,
        128 | 129 => 10, // ECHILD
        145 => 41,       // ENOTEMPTY
        _ => EINVAL,
    }
}

/// Record an OS error in `_doserrno` and `errno`.
pub fn set_os_error(os: u32) {
    set_doserrno(os);
    set(errno_of(os));
}
