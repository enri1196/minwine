//! Per-thread CRT data and `errno` (D104).
//!
//! Each thread's data is a zeroed heap block found through one FLS slot,
//! whose callback frees it, so threads the CRT did not create are covered
//! too. Looking it up preserves the thread's last error, as UCRT does: CRT
//! calls must not disturb `GetLastError`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::ptr;

use crate::imports::{FlsAlloc, FlsGetValue, FlsSetValue, GetLastError, HeapBlock, SetLastError};

pub const ENOENT: i32 = 2;
pub const EBADF: i32 = 9;
pub const ECHILD: i32 = 10;
pub const ENOMEM: i32 = 12;
pub const EACCES: i32 = 13;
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
    /// `rand`'s state (per thread in UCRT).
    pub const RAND: u64 = 24;
    /// The thread's invalid-parameter handler.
    pub const INVALID_HANDLER: u64 = 32;
    /// `_configthreadlocale`'s setting: 0 default, 1 per thread, 2 global.
    pub const LOCALE_MODE: u64 = 40;
    /// Last floating-point signal code, independently writable per thread.
    pub const FPECODE: u64 = 44;
    pub const OS_ERRNO: u64 = 48;
    pub const OS_DOSERRNO: u64 = 52;
    pub const OS_INVALID_HANDLER: u64 = 56;
    /// D157 checked large polynomial workspaces, including interrupted calls.
    pub const POLYNOMIAL_ALLOCATIONS: u64 = 64;
    pub const LOCALE_STATE: u64 = 72;
    /// D192: generation of the public lconv object; zero means never built.
    pub const LCONV_GENERATION: u64 = 76;
    pub const LCONV: u64 = 80;
    pub const LOCALE_QUERY: u64 = 232;
    /// The handle `_endthread` closes for a `_beginthread` thread (D178).
    pub const THREAD_HANDLE: u64 = 488;
    /// The `tm` that `gmtime`, `localtime` and `mktime` share (D178).
    pub const TM: u64 = 496;
    pub const ASCTIME: u64 = 536;
    pub const WASCTIME: u64 = 568;
    pub const SIZE: u64 = 624;
}

// guest-common's `lconv` writes a whole `crt::abi::Lconv` at `LCONV`.
const _: () = assert!(field::LOCALE_QUERY - field::LCONV >= core::mem::size_of::<crt::abi::Lconv>() as u64);

/// `FLS_OUT_OF_INDEXES`.
const NO_SLOT: u32 = u32::MAX;

static SLOT: AtomicU32 = AtomicU32::new(NO_SLOT);
/// Used when a thread's block cannot be allocated, so `errno` still has
/// somewhere to live.
static FALLBACK: [AtomicU64; (field::SIZE / 8) as usize] = [const { AtomicU64::new(0) }; (field::SIZE / 8) as usize];

/// The FLS callback: the thread's block (`ptd`) and the polynomial
/// workspaces it still owns.
extern "system" fn free_block(block: u64) {
    if block == fallback() {
        return;
    }
    let Some(block) = HeapBlock::from_raw(block) else { return };
    let mut allocation = ptr::read_u64(block.addr() + field::POLYNOMIAL_ALLOCATIONS);
    while let Some(workspace) = HeapBlock::from_raw(allocation) {
        allocation = ptr::read_u64(workspace.addr());
        drop(workspace);
    }
}

fn fallback() -> u64 {
    FALLBACK.as_ptr() as u64
}

/// Called from `DLL_PROCESS_ATTACH`, after the heap.
pub fn init() -> bool {
    let slot = FlsAlloc(free_block as *const () as u64);
    SLOT.store(slot, Ordering::Relaxed);
    slot != NO_SLOT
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
        block = match HeapBlock::new_zeroed(field::SIZE) {
            Some(b) if FlsSetValue(slot, b.addr()) != 0 => {
                ptr::write_u32(b.addr() + field::RAND, 1);
                // The FLS slot's until `free_block`.
                b.into_raw()
            }
            _ => fallback(),
        };
    }
    SetLastError(saved);
    block
}

/// Explicit CRT state ownership; hardware floating state remains per thread.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    App,
    Os,
}

impl State {
    pub fn errno_field(self) -> u64 {
        if self == Self::App { field::ERRNO } else { field::OS_ERRNO }
    }

    pub fn doserrno_field(self) -> u64 {
        if self == Self::App { field::DOSERRNO } else { field::OS_DOSERRNO }
    }

    pub fn invalid_field(self) -> u64 {
        if self == Self::App { field::INVALID_HANDLER } else { field::OS_INVALID_HANDLER }
    }
}

pub fn set_in(state: State, e: i32) {
    ptr::write_u32(ptd() + state.errno_field(), e as u32);
}

pub fn get_in(state: State) -> i32 {
    ptr::read_u32(ptd() + state.errno_field()) as i32
}

pub fn set(e: i32) {
    set_in(State::App, e);
}

pub fn get() -> i32 {
    get_in(State::App)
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

/// `errno_t _get_errno(int *value)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_errno(value: u64) -> i32 {
    if value == 0 {
        crate::invalid::parameter();
        return EINVAL;
    }
    ptr::write_u32(value, get() as u32);
    0
}

/// `errno_t _set_errno(int value)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_errno(value: i32) -> i32 {
    set(value);
    0
}

/// `errno_t _get_doserrno(unsigned long *value)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_doserrno(value: u64) -> i32 {
    if value == 0 {
        crate::invalid::parameter();
        return EINVAL;
    }
    ptr::write_u32(value, ptr::read_u32(ptd() + field::DOSERRNO));
    0
}

/// `errno_t _set_doserrno(unsigned long value)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_doserrno(value: u32) -> i32 {
    ptr::write_u32(ptd() + field::DOSERRNO, value);
    0
}

// D154 ordinary Microsoft prototypes plus documented OS-mode substitution.
#[unsafe(no_mangle)]
pub extern "C" fn _o__errno() -> u64 {
    ptd() + field::OS_ERRNO
}

fn os_get(value: u64, field: u64) -> i32 {
    if value == 0 {
        crate::invalid::parameter_for(State::Os);
        return EINVAL;
    }
    ptr::write_u32(value, ptr::read_u32(ptd() + field));
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__get_errno(value: u64) -> i32 {
    os_get(value, field::OS_ERRNO)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__set_errno(value: i32) -> i32 {
    set_in(State::Os, value);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__get_doserrno(value: u64) -> i32 {
    os_get(value, field::OS_DOSERRNO)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__set_doserrno(value: u32) -> i32 {
    ptr::write_u32(ptd() + field::OS_DOSERRNO, value);
    0
}
