//! Thread-local storage: TLS slots over the PEB's bitmaps and the TEB's
//! slots (`TlsSlots`, then `TlsExpansionSlots`), and fiber-local storage
//! over ntdll's `RtlFls*` (M6).

use guest_common::ptr::{self, read_u32, read_u64, write_u32, write_u64};
use nt_types::layout::{peb, teb};

use crate::base::{self, TRUE, err, fail};
use crate::imports::{self, HeapBlock};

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
        // The TEB's until the thread ends (`thread::remove_teb`).
        x = HeapBlock::new_zeroed(8 * EXPANSION as u64)?.into_raw();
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

/// `BOOL TlsFree(DWORD dwTlsIndex)`: the slot is cleared in every thread
/// (D75: kernelbase keeps the list of TEBs, [`crate::thread::for_each_teb`]).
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
    crate::thread::for_each_teb(|t| {
        if i < SLOTS {
            write_u64(t + teb::TLS_SLOTS as u64 + 8 * i as u64, 0);
        } else {
            let x = read_u64(t + teb::TLS_EXPANSION_SLOTS as u64);
            if x != 0 {
                write_u64(x + 8 * (i - SLOTS) as u64, 0);
            }
        }
    });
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

/// `DWORD FlsAlloc(PFLS_CALLBACK_FUNCTION lpCallback)`: over ntdll's
/// `RtlFlsAlloc` (M6), which keeps the values and runs the callbacks when
/// a thread ends.
#[unsafe(no_mangle)]
pub extern "system" fn FlsAlloc(callback: u64) -> u32 {
    let mut i = 0u32;
    if imports::RtlFlsAlloc(callback, ptr::addr_of(&mut i)) != 0 {
        base::set_error(ERROR_NO_MORE_ITEMS);
        return OUT_OF_INDEXES;
    }
    i
}

/// `BOOL FlsFree(DWORD dwFlsIndex)`: the callback runs for every thread's
/// value that is set.
#[unsafe(no_mangle)]
pub extern "system" fn FlsFree(i: u32) -> u32 {
    if imports::RtlFlsFree(i) != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    TRUE
}

/// `PVOID FlsGetValue(DWORD dwFlsIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn FlsGetValue(i: u32) -> u64 {
    let mut v = 0u64;
    if imports::RtlFlsGetValue(i, ptr::addr_of(&mut v)) != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    v
}

/// `PVOID FlsGetValue2(DWORD dwFlsIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn FlsGetValue2(i: u32) -> u64 {
    FlsGetValue(i)
}

/// `BOOL FlsSetValue(DWORD dwFlsIndex, PVOID lpFlsData)`
#[unsafe(no_mangle)]
pub extern "system" fn FlsSetValue(i: u32, v: u64) -> u32 {
    match imports::RtlFlsSetValue(i, v) {
        0 => TRUE,
        s if s == nt_types::NtStatus::NO_MEMORY.to_raw() => fail(err::NOT_ENOUGH_MEMORY),
        _ => fail(err::INVALID_PARAMETER),
    }
}

/// The process is detaching: the main thread's FLS callbacks run, as they
/// do when any other thread ends (`RtlExitUserThread`).
pub(crate) fn run_fls_callbacks() {
    imports::RtlProcessFlsData(read_u64(ptr::teb() + teb::FLS_DATA as u64), 1);
}
