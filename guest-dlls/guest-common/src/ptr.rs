//! Raw guest-state access: the gate call and TEB fields.
//!
//! Guest-pointer contract: guest DLLs run inside the guest process and are
//! not part of the security boundary. Functions here behave like the
//! Windows code they replace: a bad pointer from the guest faults in the
//! guest (an access violation), exactly as it would on Windows. They are
//! therefore exposed as safe functions with that documented contract.

use nt_types::layout::{GATE_PAGE, teb};
use nt_types::{NtStatus, RawCall};

type GateFn = extern "win64" fn(*const RawCall) -> u32;

/// Call through the gate page (plan §4.2). The first 8 bytes of
/// [`GATE_PAGE`] hold the address of the runtime's gate entry.
pub fn gate_call(call: &RawCall) -> NtStatus {
    // SAFETY: the guest runtime maps the gate page (read-only) before any
    // guest code runs and stores a valid `extern "win64"` entry address in
    // its first word. If it is absent, the read faults in the guest, which
    // is the documented contract of this module.
    let entry = unsafe { core::ptr::read_volatile(GATE_PAGE as *const u64) };
    // SAFETY: see above: the word is the address of a function with the
    // `GateFn` signature, installed by the runtime.
    let f: GateFn = unsafe { core::mem::transmute::<u64, GateFn>(entry) };
    NtStatus(f(call))
}

/// Read a 32-bit TEB field at `offset` (`gs:[offset]`).
pub fn teb_read_u32(offset: usize) -> u32 {
    let v: u32;
    // SAFETY: GS points at this thread's TEB (set by the runtime before
    // entry); `offset` is a field offset inside the TEB.
    unsafe {
        core::arch::asm!("mov {v:e}, dword ptr gs:[{o}]", v = out(reg) v, o = in(reg) offset, options(nostack, readonly, preserves_flags))
    };
    v
}

/// Write a 32-bit TEB field at `offset`.
pub fn teb_write_u32(offset: usize, value: u32) {
    // SAFETY: as for `teb_read_u32`; the TEB is writable by its own thread.
    unsafe {
        core::arch::asm!("mov dword ptr gs:[{o}], {v:e}", v = in(reg) value, o = in(reg) offset, options(nostack, preserves_flags))
    };
}

/// `TEB.LastErrorValue`.
pub fn last_error() -> u32 {
    teb_read_u32(teb::LAST_ERROR_VALUE)
}

pub fn set_last_error(e: u32) {
    teb_write_u32(teb::LAST_ERROR_VALUE, e)
}
