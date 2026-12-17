//! Fiber-local storage in ntdll (`RtlFls*`, M6): moved here from
//! kernelbase (M4), as Windows 10 has it, so threads can run their FLS
//! callbacks when they end ([`crate::thread::RtlExitUserThread`]).
//!
//! The callbacks are process-wide, one per index. Each thread's values are
//! an array behind `TEB.FlsData`, allocated on its first `RtlFlsSetValue`.
//! Every live array is listed, so `RtlFlsFree` clears its index in all of
//! them (running the callback on each value, on the calling thread, as
//! Windows does).

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::Teb;
use rtl::heap::RecursiveLock;

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::sync;
use nt_types::Ptr;

/// `FLS_MAXIMUM_AVAILABLE` (10.0.19045).
pub const FLS_SLOTS: usize = 4080;

nt_types::abi_struct! {
    #[layout(size = 32640, no_padding)]
    /// A thread's values, one per index: a process-heap block (made zeroed)
    /// behind `TEB.FlsData`, whose size a program can see in a heap walk
    /// (D688 rule 3). `RtlFlsFree` clears an index in every thread's array, so
    /// it is reached only through element projections (D688 rule 1).
    #[repr(C)]
    struct FlsArray {
        values: [u64; FLS_SLOTS] = 0,
    }
}

/// The values of the array at `d` (a thread's `FlsData`).
fn values(d: u64) -> GuestSlice<u64> {
    GuestSlice::from(field!(GuestPtr::<FlsArray>::new(d), FlsArray.values))
}

/// Per index: 0 free, else [`IN_USE`] with the callback (0 for none) in the
/// low bits.
static CALLBACKS: [AtomicU64; FLS_SLOTS] = [const { AtomicU64::new(0) }; FLS_SLOTS];

/// Marks an allocated index. A code address may be odd (an MSVC incremental
/// linking thunk is 5 bytes, so every other one is), so the mark cannot be
/// bit 0; bit 63 is never set in a user-mode address.
const IN_USE: u64 = 1 << 63;

/// The arrays of the live threads.
const MAX_ARRAYS: usize = 1024;
static ARRAYS: [AtomicU64; MAX_ARRAYS] = [const { AtomicU64::new(0) }; MAX_ARRAYS];
/// Guards `ARRAYS` and clearing an index ([`sync::lock_recursive`]).
static LOCK: RecursiveLock = RecursiveLock::new();

fn lock() {
    sync::lock_recursive(GuestPtr::new(&raw const LOCK as u64));
}

fn unlock() {
    sync::unlock_recursive(GuestPtr::new(&raw const LOCK as u64));
}

/// `RtlProcessFlsData` flags: run the callbacks, free the array.
pub const FLS_RUN_CALLBACKS: u32 = 1;
pub const FLS_FREE: u32 = 2;

fn valid(i: u32) -> bool {
    (i as usize) < FLS_SLOTS && i != 0 && CALLBACKS[i as usize].load(Ordering::Acquire) != 0
}

/// The calling thread's array, allocated (and listed) if `create`.
fn data(create: bool) -> Option<u64> {
    let at = field!(ptr::this_teb(), Teb.fls_data);
    let d = at.read();
    if d != 0 || !create {
        return (d != 0).then_some(nt_types::wide(d));
    }
    let array = HeapBlock::new_zeroed(size_of::<FlsArray>() as u64)?;
    let d = array.addr();
    lock();
    let listed = ARRAYS.iter().any(|a| a.compare_exchange(0, d, Ordering::AcqRel, Ordering::Relaxed).is_ok());
    unlock();
    if !listed {
        return None;
    }
    // The thread's (its TEB's) until FLS_FREE.
    at.write(nt_types::narrow(array.into_raw()));
    Some(d)
}

/// `NTSTATUS RtlFlsAlloc(PFLS_CALLBACK_FUNCTION Callback, PULONG FlsIndex)`: index 0 is never
/// handed out.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlsAlloc(callback: Ptr, index: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
    let index = nt_types::wide(index);
    for (i, slot) in CALLBACKS.iter().enumerate().skip(1) {
        if slot.compare_exchange(0, callback | IN_USE, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            ptr::write_u32(index, i as u32);
            return NtStatus::SUCCESS.to_raw();
        }
    }
    NtStatus::NO_MEMORY.to_raw()
}

/// `NTSTATUS RtlFlsFree(ULONG FlsIndex)`: the index is cleared in every
/// thread, the callback running for each value that was set.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlsFree(i: u32) -> u32 {
    if !valid(i) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    lock();
    let cb = CALLBACKS[i as usize].swap(0, Ordering::AcqRel) & !IN_USE;
    for a in &ARRAYS {
        let d = a.load(Ordering::Acquire);
        if d == 0 {
            continue;
        }
        let values = values(d);
        let v = values.get(i as usize);
        values.set(i as usize, 0);
        if v != 0 && cb != 0 {
            ptr::call1(cb, v);
        }
    }
    unlock();
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlFlsGetValue(ULONG FlsIndex, PVOID *FlsData)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlsGetValue(i: u32, value: Ptr) -> u32 {
    let value = nt_types::wide(value);
    if !valid(i) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    ptr::write_ptr(value, data(false).map_or(0, |d| values(d).get(i as usize)));
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlFlsSetValue(ULONG FlsIndex, PVOID FlsData)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFlsSetValue(i: u32, value: Ptr) -> u32 {
    let value = nt_types::wide(value);
    if !valid(i) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    match data(true) {
        Some(d) => {
            values(d).set(i as usize, value);
            NtStatus::SUCCESS.to_raw()
        }
        None => NtStatus::NO_MEMORY.to_raw(),
    }
}

/// `VOID RtlProcessFlsData(PVOID FlsData, ULONG Flags)`: run the callbacks
/// for the values in `FlsData` (a thread's array) and/or free it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlProcessFlsData(d: Ptr, flags: u32) {
    let d = nt_types::wide(d);
    if d == 0 {
        return;
    }
    if flags & FLS_RUN_CALLBACKS != 0 {
        let values = values(d);
        for (i, f) in CALLBACKS.iter().enumerate() {
            let cb = f.load(Ordering::Acquire) & !IN_USE;
            let v = values.get(i);
            if v != 0 {
                values.set(i, 0);
                if cb != 0 {
                    ptr::call1(cb, v);
                }
            }
        }
    }
    if flags & FLS_FREE != 0 {
        lock();
        if let Some(a) = ARRAYS.iter().find(|a| a.load(Ordering::Acquire) == d) {
            a.store(0, Ordering::Release);
        }
        unlock();
        let at = field!(ptr::this_teb(), Teb.fls_data);
        if at.read() == nt_types::narrow(d) {
            at.write(0);
        }
        drop(HeapBlock::from_raw(d));
    }
}
