//! Thread-local storage: TLS slots over the PEB's bitmaps and the TEB's
//! slots (`TlsSlots`, then `TlsExpansionSlots`), and fiber-local storage
//! over ntdll's `RtlFls*` (M6).
//!
//! The PEB lock guards the bitmaps, and each thread's `TlsExpansionSlots`
//! pointer against the zeroing of a cell in every thread (D1216): only its
//! own thread changes the pointer, and only with the lock.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{Peb, Teb};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};

use crate::base::{self, FALSE, TRUE, err, fail};
use crate::imports::{self, HeapBlock};
use nt_types::Ptr;

/// `TLS_OUT_OF_INDEXES`, `FLS_OUT_OF_INDEXES`.
const OUT_OF_INDEXES: u32 = u32::MAX;
const ERROR_NO_MORE_ITEMS: u32 = 259;
const SLOTS: u32 = Teb::TLS_SLOT_COUNT as u32;
const EXPANSION: u32 = Teb::TLS_EXPANSION_SLOT_COUNT as u32;

/// The bitmap word and bit of TLS index `i`.
fn bit(i: u32) -> (GuestPtr<u32>, u32) {
    let p = ptr::peb();
    if i < SLOTS {
        (field!(p, Peb.tls_bitmap_bits).cast::<u32>().add((i / 32) as usize), i % 32)
    } else {
        let j = i - SLOTS;
        (field!(p, Peb.tls_expansion_bitmap_bits).cast::<u32>().add((j / 32) as usize), j % 32)
    }
}

fn allocated(i: u32) -> bool {
    let (w, b) = bit(i);
    w.read() & (1 << b) != 0
}

/// Slot `i` of the thread whose TEB is `t`, if it has it: one of
/// `TlsSlots`, or of the `TlsExpansionSlots` block.
fn slot_of(t: GuestPtr<Teb>, i: u32) -> Option<GuestPtr<Ptr>> {
    if i < SLOTS {
        return Some(field!(t, Teb.tls_slots).cast::<Ptr>().add(i as usize));
    }
    let x = field!(t, Teb.tls_expansion_slots).read();
    (x != 0).then(|| GuestPtr::<Ptr>::new(nt_types::wide(x)).add((i - SLOTS) as usize))
}

/// The current thread's slot `i`, allocating the expansion slots if
/// `create`.
fn slot(i: u32, create: bool) -> Option<GuestPtr<Ptr>> {
    let t = ptr::this_teb();
    if i >= SLOTS && create {
        let x = field!(t, Teb.tls_expansion_slots);
        if x.read() == 0 {
            // The TEB's until the thread ends (`free_expansion_slots`).
            let slots = HeapBlock::new_zeroed(ptr::PTR_BYTES * EXPANSION as u64)?.into_raw();
            imports::RtlAcquirePebLock();
            x.write(nt_types::narrow(slots));
            imports::RtlReleasePebLock();
        }
    }
    slot_of(t, i)
}

/// The calling thread ends (kernelbase's detach): its expansion slots go. A
/// thread that another one ends keeps them, as it runs no detach.
pub(crate) fn free_expansion_slots() {
    let x = field!(ptr::this_teb(), Teb.tls_expansion_slots);
    if let Some(slots) = HeapBlock::from_raw(nt_types::wide(x.read())) {
        // With the lock, so that no `TlsFree` still writes to the block.
        imports::RtlAcquirePebLock();
        x.write(0);
        imports::RtlReleasePebLock();
        drop(slots);
    }
}

/// `DWORD TlsAlloc(void)`
#[unsafe(no_mangle)]
pub extern "system" fn TlsAlloc() -> u32 {
    imports::RtlAcquirePebLock();
    let found = (0..SLOTS + EXPANSION).find(|&i| !allocated(i));
    if let Some(i) = found {
        let (w, b) = bit(i);
        w.write(w.read() | 1 << b);
    }
    imports::RtlReleasePebLock();
    match found {
        Some(i) => {
            match slot(i, true) {
                Some(s) => s.write(0),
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

/// `BOOL TlsFree(DWORD dwTlsIndex)`: the NT layer clears the cell in every
/// thread (`ThreadZeroTlsCell`, D1216), and only then is the index free: a
/// thread that gets it next finds 0, and no value it sets is cleared.
#[unsafe(no_mangle)]
pub extern "system" fn TlsFree(i: u32) -> u32 {
    if i >= SLOTS + EXPANSION {
        return fail(err::INVALID_PARAMETER);
    }
    let mut cell = i;
    imports::RtlAcquirePebLock();
    let status = if allocated(i) {
        imports::NtSetInformationThread(Handle::CURRENT_THREAD.0, th::ZERO_TLS_CELL, ptr::addr_of(&mut cell), 4)
    } else {
        NtStatus::INVALID_PARAMETER.to_raw()
    };
    if status == 0 {
        let (w, b) = bit(i);
        w.write(w.read() & !(1 << b));
    }
    imports::RtlReleasePebLock();
    if status != 0 {
        base::nt_error(status);
        return FALSE;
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
    slot(i, false).map_or(0, |s| nt_types::wide(s.read()))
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
    slot(i, false).map_or(0, |s| nt_types::wide(s.read()))
}

/// `BOOL TlsSetValue(DWORD dwTlsIndex, LPVOID lpTlsValue)`
#[unsafe(no_mangle)]
pub extern "system" fn TlsSetValue(i: u32, v: Ptr) -> u32 {
    let v = nt_types::wide(v);
    if i >= SLOTS + EXPANSION {
        return fail(err::INVALID_PARAMETER);
    }
    match slot(i, true) {
        Some(s) => {
            s.write(nt_types::narrow(v));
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
pub extern "system" fn FlsAlloc(callback: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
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
pub extern "system" fn FlsSetValue(i: u32, v: Ptr) -> u32 {
    let v = nt_types::wide(v);
    match imports::RtlFlsSetValue(i, v) {
        0 => TRUE,
        s if s == nt_types::NtStatus::NO_MEMORY.to_raw() => fail(err::NOT_ENOUGH_MEMORY),
        _ => fail(err::INVALID_PARAMETER),
    }
}

/// The process is detaching: the main thread's FLS callbacks run, as they
/// do when any other thread ends (`RtlExitUserThread`).
pub(crate) fn run_fls_callbacks() {
    imports::RtlProcessFlsData(nt_types::wide(field!(ptr::this_teb(), Teb.fls_data).read()), 1);
}
