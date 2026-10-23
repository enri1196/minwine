//! Raw guest memory: the only module of ntdll that dereferences pointers.
//!
//! Guest-pointer contract (D14): these functions behave like the Windows
//! code they replace. A bad pointer from the caller faults in the guest (an
//! access violation), exactly as it would on Windows, so they are exposed as
//! safe functions. Unaligned addresses are allowed: every access is
//! `read_unaligned`/`write_unaligned`. ntdll is outside the TCB.

use core::sync::atomic::{AtomicI32, Ordering};

pub fn read_u8(addr: u64) -> u8 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_volatile(addr as *const u8) }
}

pub fn read_u16(addr: u64) -> u16 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u16) }
}

pub fn read_u32(addr: u64) -> u32 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u32) }
}

pub fn read_u64(addr: u64) -> u64 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u64) }
}

pub fn write_u8(addr: u64, v: u8) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_volatile(addr as *mut u8, v) }
}

pub fn write_u16(addr: u64, v: u16) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u16, v) }
}

pub fn write_u32(addr: u64, v: u32) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u32, v) }
}

pub fn write_u64(addr: u64, v: u64) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u64, v) }
}

/// `memmove`: the ranges may overlap.
pub fn copy(dst: u64, src: u64, len: u64) {
    if len == 0 {
        return;
    }
    // SAFETY: guest-pointer contract above; `copy` allows overlap.
    unsafe { core::ptr::copy(src as *const u8, dst as *mut u8, len as usize) }
}

pub fn fill(dst: u64, len: u64, byte: u8) {
    if len == 0 {
        return;
    }
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_bytes(dst as *mut u8, byte, len as usize) }
}

/// The bytes at `addr`. The caller must not write them while the slice is
/// alive (ntdll runs on one thread until M6, and no function here keeps a
/// slice across a write to the same buffer).
pub fn bytes<'a>(addr: u64, len: usize) -> &'a [u8] {
    if len == 0 {
        return &[];
    }
    // SAFETY: guest-pointer contract above; bytes have no alignment
    // requirement.
    unsafe { core::slice::from_raw_parts(addr as *const u8, len) }
}

/// Length of the NUL-terminated byte string at `addr`.
pub fn strlen(addr: u64) -> usize {
    let mut n = 0;
    while read_u8(addr + n as u64) != 0 {
        n += 1;
    }
    n
}

/// Length in units of the NUL-terminated UTF-16 string at `addr`.
pub fn wcslen(addr: u64) -> usize {
    let mut n = 0;
    while read_u16(addr + 2 * n as u64) != 0 {
        n += 1;
    }
    n
}

/// `InterlockedExchangeAdd` on an `i32`; returns the new value.
pub fn atomic_add_i32(addr: u64, delta: i32) -> i32 {
    // SAFETY: guest-pointer contract above; the field is a naturally
    // aligned LONG of a structure the caller owns.
    let a = unsafe { AtomicI32::from_ptr(addr as *mut i32) };
    a.fetch_add(delta, Ordering::AcqRel).wrapping_add(delta)
}

/// `InterlockedCompareExchange` on an `i32`; true if it was `old`.
pub fn compare_exchange_i32(addr: u64, old: i32, new: i32) -> bool {
    // SAFETY: as for `atomic_add_i32`.
    let a = unsafe { AtomicI32::from_ptr(addr as *mut i32) };
    a.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

/// The TEB (`gs:[0x30]`).
pub fn teb() -> u64 {
    let v: u64;
    // SAFETY: GS points at this thread's TEB (set by the runtime before
    // entry), and `NtTib.Self` is at 0x30.
    unsafe {
        core::arch::asm!("mov {v}, qword ptr gs:[0x30]", v = out(reg) v, options(nostack, readonly, preserves_flags))
    };
    v
}

/// The address of a local, as the guest pointer a syscall stub passes.
pub fn addr_of<T>(v: &mut T) -> u64 {
    v as *mut T as u64
}
