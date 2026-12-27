//! msvcrt's per-thread data and `errno` (D119), as ucrtbase's (D104) but
//! in msvcrt's own FLS slot, so the two CRTs' `errno` never alias.
//!
//! Each thread's data is a zeroed process-heap block found through the
//! slot, whose callback frees it when the thread ends, so threads the CRT
//! did not create are covered too. Looking it up preserves the thread's
//! last error, as Windows' msvcrt does: CRT calls must not disturb
//! `GetLastError`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;

use crt::abi::{Lconv, ThreadExceptionBlock, Tm};
use crt_text::signal::ThreadHandlers;
use guest_common::field;
use guest_common::ptr::GuestPtr;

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
pub const EDEADLOCK: i32 = 36;
pub const EILSEQ: i32 = 42;

nt_types::abi_struct! {
    // Today's offsets (the `field` constants this struct replaces).
    #[layout(size = 2536, x86 = 2432, no_padding)]
    /// The per-thread block, minwine's own layout: a zeroed process-heap block (2536 bytes on x64) a heap walk or
    /// `HeapSize` shows (D688 rule 3). The program holds interior pointers into
    /// it (`_errno`, `__doserrno`, `localeconv`, the `tm` conversions,
    /// `setlocale`'s query) and writes through them, so it is reached only
    /// through `GuestPtr<Ptd>` field projections, never a Rust reference
    /// (rule 1).
    #[repr(C)]
    pub struct Ptd {
        pub errno: i32 = 0 | 0,
        pub doserrno: u32 = 4 | 4,
        /// `strtok`'s and `wcstok`'s saved positions.
        pub strtok: Ptr = 8 | 8,
        pub wcstok: Ptr = 16 | 12,
        /// guest-common's `lconv` writes all of it.
        pub lconv: Lconv = 24 | 16,
        pub locale_query: [u8; 256] = 176 | 96,
        pub rand: RandState = 432 | 352,
        /// The `tm` the time conversions share (D178).
        pub tm: Tm = 440 | 360,
        /// The hole before `lconv_generation`; zero.
        pub _pad0: u32 = 476 | 396,
        /// D192: generation of the public lconv object; zero means never built.
        pub lconv_generation: u32 = 480 | 400,
        /// The hole before `mbstok`; zero.
        pub _pad1: u32 = 484 | 404,
        /// `_mbstok`'s saved position (D1322).
        pub mbstok: Ptr = 488 | 408,
        /// Keeps the block a multiple of 8 bytes on x86 too; zero.
        pub _pad2: Ptr = 496 | 412,
        /// `_strerror`'s and `_wcserror`'s texts (D1322).
        pub strerror_buf: [u8; 136] = 504 | 416,
        pub wcserror_buf: [u16; 136] = 640 | 552,
        /// The handle `_endthread` closes for a `_beginthread` thread; what
        /// follows is D1329's.
        pub thread_handle: u64 = 912 | 824,
        /// The thread's `set_terminate` and `_set_se_translator` functions, 0
        /// for none; `set_unexpected`'s is in `cxx`.
        pub terminate: u64 = 920 | 832,
        pub se_translator: u64 = 928 | 840,
        /// `_pxcptinfoptrs`.
        pub exception_pointers: u64 = 936 | 848,
        /// msvcrt's own C++ exception block, in vcruntime140's layout.
        pub cxx: ThreadExceptionBlock = 944 | 856,
        /// `_fpecode`.
        pub fpecode: i32 = 984 | 896,
        /// The hole before `asctime`; zero.
        pub _pad3: u32 = 988 | 900,
        pub asctime: [u8; 32] = 992 | 904,
        pub wasctime: [u16; 28] = 1024 | 936,
        /// `_ecvt`'s and `_fcvt`'s digits (`_CVTBUFSIZE` 349 and padding).
        pub cvt_buf: [u8; 352] = 1080 | 992,
        /// `_wsetlocale`'s result.
        pub wlocale: [u16; 512] = 1432 | 1344,
        /// `_wtmpnam`'s and `tmpnam`'s names (D1328): `L_tmpnam`, 14, fits.
        pub wtmpnam_buf: [u16; 16] = 2456 | 2368,
        pub tmpnam_buf: [u8; 16] = 2488 | 2400,
        /// The thread's own signal handlers (D1461).
        pub signals: ThreadHandlers = 2504 | 2416,
        /// Keeps the block a multiple of 8 bytes on x86 too; zero.
        pub _pad4: Ptr = 2528 | 2428,
    }
}

nt_types::abi_struct! {
    // Today's offsets (`RAND`, `RAND + 4`).
    #[layout(size = 8, no_padding)]
    /// `rand`'s state and whether it was seeded (D178). The block is zeroed,
    /// so an unseeded thread has `seeded` 0 and `rand` starts from seed 1.
    #[repr(C)]
    pub struct RandState {
        pub state: u32 = 0,
        pub seeded: u32 = 4,
    }
}

/// `FLS_OUT_OF_INDEXES`.
const NO_SLOT: u32 = u32::MAX;

static SLOT: AtomicU32 = AtomicU32::new(NO_SLOT);
/// Used when a thread's block cannot be allocated, so `errno` still has
/// somewhere to live: a [`Ptd`]'s size and alignment, in atomic words so
/// that it is writable through the pointers handed out.
static FALLBACK: [AtomicU64; FALLBACK_WORDS] = [const { AtomicU64::new(0) }; FALLBACK_WORDS];
const FALLBACK_WORDS: usize = size_of::<Ptd>() / 8;
const _: () = assert!(size_of::<[AtomicU64; FALLBACK_WORDS]>() == size_of::<Ptd>());
const _: () = assert!(align_of::<AtomicU64>() >= align_of::<Ptd>());

extern "system" fn free_block(block: Ptr) {
    let block = nt_types::wide(block);
    if block != fallback().addr() {
        heap::release(block);
    }
}

fn fallback() -> GuestPtr<Ptd> {
    GuestPtr::new(FALLBACK.as_ptr() as u64)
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
pub fn ptd() -> GuestPtr<Ptd> {
    let slot = SLOT.load(Ordering::Relaxed);
    if slot == NO_SLOT {
        return fallback();
    }
    let saved = GetLastError();
    let mut block = FlsGetValue(slot);
    if block == 0 {
        block = heap::alloc(size_of::<Ptd>() as u64, true);
        if block == 0 || FlsSetValue(slot, block) == 0 {
            heap::release(block);
            block = fallback().addr();
        }
    }
    SetLastError(saved);
    GuestPtr::new(block)
}

pub fn set(e: i32) {
    field!(ptd(), Ptd.errno).write(e);
}

/// `int *_errno(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _errno() -> u64 {
    field!(ptd(), Ptd.errno).addr()
}

/// `unsigned long *__doserrno(void)`
#[unsafe(no_mangle)]
pub extern "C" fn __doserrno() -> u64 {
    field!(ptd(), Ptd.doserrno).addr()
}

pub fn get() -> i32 {
    field!(ptd(), Ptd.errno).read()
}

pub fn set_doserrno(e: u32) {
    field!(ptd(), Ptd.doserrno).write(e);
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
