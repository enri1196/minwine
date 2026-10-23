//! Thread-local storage: TLS slots over the PEB's bitmaps and the TEB's
//! slots (`TlsSlots`, then `TlsExpansionSlots`), and fiber-local storage
//! with its callbacks (per-thread data behind `TEB.FlsData`).

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::{self, read_u32, read_u64, write_u32, write_u64};
use nt_types::layout::{peb, teb};

use crate::base::{self, TRUE, err, fail};
use crate::imports;

/// `TLS_OUT_OF_INDEXES`, `FLS_OUT_OF_INDEXES`.
const OUT_OF_INDEXES: u32 = u32::MAX;
const ERROR_NO_MORE_ITEMS: u32 = 259;
const SLOTS: u32 = teb::TLS_SLOT_COUNT as u32;
const EXPANSION: u32 = teb::TLS_EXPANSION_SLOT_COUNT as u32;

/// The bitmap word and bit of TLS index `i`.
fn bit(i: u32) -> (u64, u32) {
    let p = base::peb_addr();
    if i < SLOTS {
        (p + peb::TLS_BITMAP_BITS as u64 + 4 * (i / 32) as u64, i % 32)
    } else {
        let j = i - SLOTS;
        (p + peb::TLS_EXPANSION_BITMAP_BITS as u64 + 4 * (j / 32) as u64, j % 32)
    }
}

fn allocated(i: u32) -> bool {
    let (w, b) = bit(i);
    read_u32(w) & (1 << b) != 0
}

/// The address of the current thread's slot `i`, allocating the
/// expansion slots if `create`.
fn slot(i: u32, create: bool) -> Option<u64> {
    let t = ptr::teb();
    if i < SLOTS {
        return Some(t + teb::TLS_SLOTS as u64 + 8 * i as u64);
    }
    let mut x = read_u64(t + teb::TLS_EXPANSION_SLOTS as u64);
    if x == 0 {
        if !create {
            return None;
        }
        x = imports::RtlAllocateHeap(base::process_heap(), 0x8, 8 * EXPANSION as u64);
        if x == 0 {
            return None;
        }
        write_u64(t + teb::TLS_EXPANSION_SLOTS as u64, x);
    }
    Some(x + 8 * (i - SLOTS) as u64)
}

/// `DWORD TlsAlloc(void)`
#[unsafe(no_mangle)]
pub extern "system" fn TlsAlloc() -> u32 {
    imports::RtlAcquirePebLock();
    let found = (0..SLOTS + EXPANSION).find(|&i| !allocated(i));
    if let Some(i) = found {
        let (w, b) = bit(i);
        write_u32(w, read_u32(w) | 1 << b);
    }
    imports::RtlReleasePebLock();
    match found {
        Some(i) => {
            match slot(i, true) {
                Some(s) => write_u64(s, 0),
                None => {
                    TlsFree(i);
                    base::set_error(err::NOT_ENOUGH_MEMORY);
                    return OUT_OF_INDEXES;
                }
            }
            i
        }
        None => {
            base::set_error(ERROR_NO_MORE_ITEMS);
            OUT_OF_INDEXES
        }
    }
}

/// `BOOL TlsFree(DWORD dwTlsIndex)`: the slot is cleared (in the one
/// thread until M6).
#[unsafe(no_mangle)]
pub extern "system" fn TlsFree(i: u32) -> u32 {
    if i >= SLOTS + EXPANSION {
        return fail(err::INVALID_PARAMETER);
    }
    imports::RtlAcquirePebLock();
    let was = allocated(i);
    if was {
        let (w, b) = bit(i);
        write_u32(w, read_u32(w) & !(1 << b));
    }
    imports::RtlReleasePebLock();
    if !was {
        return fail(err::INVALID_PARAMETER);
    }
    if let Some(s) = slot(i, false) {
        write_u64(s, 0);
    }
    TRUE
}

/// `LPVOID TlsGetValue2(DWORD dwTlsIndex)`: without touching the last
/// error.
#[unsafe(no_mangle)]
pub extern "system" fn TlsGetValue2(i: u32) -> u64 {
    if i >= SLOTS + EXPANSION {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    slot(i, false).map_or(0, read_u64)
}

/// `LPVOID TlsGetValue(DWORD dwTlsIndex)`: sets the last error to 0 on
/// success, as documented.
#[unsafe(no_mangle)]
pub extern "system" fn TlsGetValue(i: u32) -> u64 {
    if i >= SLOTS + EXPANSION {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    base::set_error(err::SUCCESS);
    slot(i, false).map_or(0, read_u64)
}

/// `BOOL TlsSetValue(DWORD dwTlsIndex, LPVOID lpTlsValue)`
#[unsafe(no_mangle)]
pub extern "system" fn TlsSetValue(i: u32, v: u64) -> u32 {
    if i >= SLOTS + EXPANSION {
        return fail(err::INVALID_PARAMETER);
    }
    match slot(i, true) {
        Some(s) => {
            write_u64(s, v);
            TRUE
        }
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

// ------------------------------------------------------------ FLS

/// `FLS_MAXIMUM_AVAILABLE` (10.0.19045).
pub const FLS_SLOTS: usize = 4080;

/// Per index: 0 free, else the callback with bit 0 set (callbacks are
/// aligned code addresses, so the bit is free).
static FLS: [AtomicU64; FLS_SLOTS] = [const { AtomicU64::new(0) }; FLS_SLOTS];

/// The current thread's FLS array, allocated if `create`.
fn fls_data(create: bool) -> Option<u64> {
    let at = ptr::teb() + teb::FLS_DATA as u64;
    let d = read_u64(at);
    if d != 0 || !create {
        return (d != 0).then_some(d);
    }
    let d = imports::RtlAllocateHeap(base::process_heap(), 0x8, 8 * FLS_SLOTS as u64);
    if d != 0 {
        write_u64(at, d);
    }
    (d != 0).then_some(d)
}

fn fls_valid(i: u32) -> bool {
    (i as usize) < FLS_SLOTS && FLS[i as usize].load(Ordering::Acquire) != 0
}

/// `DWORD FlsAlloc(PFLS_CALLBACK_FUNCTION lpCallback)`: index 0 is never
/// handed out.
#[unsafe(no_mangle)]
pub extern "system" fn FlsAlloc(callback: u64) -> u32 {
    for (i, slot) in FLS.iter().enumerate().skip(1) {
        if slot.compare_exchange(0, callback | 1, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            if let Some(d) = fls_data(false) {
                write_u64(d + 8 * i as u64, 0);
            }
            return i as u32;
        }
    }
    base::set_error(ERROR_NO_MORE_ITEMS);
    OUT_OF_INDEXES
}

/// `BOOL FlsFree(DWORD dwFlsIndex)`: the callback runs for the current
/// thread's value, if it is set.
#[unsafe(no_mangle)]
pub extern "system" fn FlsFree(i: u32) -> u32 {
    if !fls_valid(i) {
        return fail(err::INVALID_PARAMETER);
    }
    let cb = FLS[i as usize].swap(0, Ordering::AcqRel) & !1;
    if let Some(d) = fls_data(false) {
        let v = read_u64(d + 8 * i as u64);
        write_u64(d + 8 * i as u64, 0);
        if v != 0 {
            crate::ptr::call_fls_callback(cb, v);
        }
    }
    TRUE
}

/// `PVOID FlsGetValue(DWORD dwFlsIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn FlsGetValue(i: u32) -> u64 {
    if !fls_valid(i) {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    fls_data(false).map_or(0, |d| read_u64(d + 8 * i as u64))
}

/// `PVOID FlsGetValue2(DWORD dwFlsIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn FlsGetValue2(i: u32) -> u64 {
    FlsGetValue(i)
}

/// `BOOL FlsSetValue(DWORD dwFlsIndex, PVOID lpFlsData)`
#[unsafe(no_mangle)]
pub extern "system" fn FlsSetValue(i: u32, v: u64) -> u32 {
    if !fls_valid(i) {
        return fail(err::INVALID_PARAMETER);
    }
    match fls_data(true) {
        Some(d) => {
            write_u64(d + 8 * i as u64, v);
            TRUE
        }
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// The thread is ending (process detach until M6): the callbacks run for
/// its values.
pub(crate) fn run_fls_callbacks() {
    let Some(d) = fls_data(false) else { return };
    for (i, f) in FLS.iter().enumerate() {
        let cb = f.load(Ordering::Acquire);
        if cb == 0 {
            continue;
        }
        let v = read_u64(d + 8 * i as u64);
        if v != 0 {
            write_u64(d + 8 * i as u64, 0);
            crate::ptr::call_fls_callback(cb & !1, v);
        }
    }
}
