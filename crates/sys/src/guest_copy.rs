//! Guarded copies in the claimed guest range (D92).
//!
//! No Rust references are made to guest storage. The separate host slice is
//! borrowed across the assembly call; guest mappings may change concurrently.
//! Recovery only handles the guest operand, never a fault in the host buffer.
//! These wrappers are not signal-handler APIs: ownership leases are acquired
//! before assembly. The recovery handler itself never locks.

use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering, compiler_fence};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyError {
    NoGuestRange,
    Overflow,
    Fault,
    Unprepared,
    Reentrant,
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "guarded guest copy: {self:?}")
    }
}

impl std::error::Error for CopyError {}

/// Capability for the immutable interval claimed by `mm` (not arbitrary
/// user-supplied bounds). Each copy additionally leases actual sys-owned
/// mappings; a host allocation in an unowned hole is never guest storage.
#[derive(Clone, Copy, Debug)]
pub struct GuestAccess {
    start: u64,
    end: u64,
}

impl GuestAccess {
    pub fn new() -> Result<Self, CopyError> {
        let (start, end) = crate::mm::guest_range().ok_or(CopyError::NoGuestRange)?;
        Ok(Self { start, end })
    }

    fn check(&self, addr: u64, host: u64, len: usize) -> Result<(), CopyError> {
        let end = addr.checked_add(len as u64).ok_or(CopyError::Overflow)?;
        let host_end = host.checked_add(len as u64).ok_or(CopyError::Overflow)?;
        if addr < self.start || end > self.end || (host < self.end && host_end > self.start) {
            return Err(CopyError::Fault);
        }
        if !crate::signals::copy_ready() {
            return Err(CopyError::Unprepared);
        }
        if ACTIVE.with(|s| s.active.load(Ordering::Relaxed)) {
            return Err(CopyError::Reentrant);
        }
        Ok(())
    }

    /// Copy out of guest memory. An error may leave a copied prefix in `buf`.
    pub fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), CopyError> {
        if buf.is_empty() {
            return Ok(());
        }
        let host = buf.as_mut_ptr();
        self.check(addr, host as u64, buf.len())?;
        let _mapping = crate::mm::owned(addr, buf.len() as u64).map_err(|_| CopyError::Fault)?;
        let _active =
            ActiveGuard::enter(Active { guest: addr, host: host as u64, len: buf.len() as u64, write: false })?;
        // SAFETY: `addr` is in the claimed interval with no Rust objects;
        // `buf` is exclusively borrowed, valid and outside that interval.
        // Active TLS and thread setup allow the handler to recover guest
        // faults at the one copy instruction, without crossing Rust frames.
        let result = unsafe { minwine_guest_copy(host, addr as *const u8, buf.len()) };
        if result == 0 { Ok(()) } else { Err(CopyError::Fault) }
    }

    /// Copy into guest memory. An error does not roll back a written prefix.
    pub fn write(&self, addr: u64, data: &[u8]) -> Result<(), CopyError> {
        if data.is_empty() {
            return Ok(());
        }
        self.check(addr, data.as_ptr() as u64, data.len())?;
        let _mapping = crate::mm::owned(addr, data.len() as u64).map_err(|_| CopyError::Fault)?;
        let _active = ActiveGuard::enter(Active {
            guest: addr,
            host: data.as_ptr() as u64,
            len: data.len() as u64,
            write: true,
        })?;
        // SAFETY: as for `read`, with the guest as destination. `data` stays
        // shared-borrowed and the disjoint guest write cannot invalidate it.
        let result = unsafe { minwine_guest_copy(addr as *mut u8, data.as_ptr(), data.len()) };
        if result == 0 { Ok(()) } else { Err(CopyError::Fault) }
    }
}

#[derive(Clone, Copy, Debug)]
struct Active {
    guest: u64,
    host: u64,
    len: u64,
    write: bool,
}

struct CopyState {
    active: AtomicBool,
    descriptor: Cell<Active>,
}

thread_local! {
    // Const-initialized, no destructor: native Linux TLS, no lazy allocation
    // or TLS resolver on the handler path. Touched during thread preparation.
    static ACTIVE: CopyState = const { CopyState {
        active: AtomicBool::new(false),
        descriptor: Cell::new(Active { guest: 0, host: 0, len: 0, write: false }),
    } };
}

pub(crate) fn prepare() {
    ACTIVE.with(|s| {
        let _ = s.active.load(Ordering::Relaxed);
    });
}

struct ActiveGuard;

impl ActiveGuard {
    fn enter(active: Active) -> Result<Self, CopyError> {
        ACTIVE.with(|s| {
            if s.active.load(Ordering::Relaxed) {
                return Err(CopyError::Reentrant);
            }
            // Publish the flag before writing the descriptor, so a signal
            // attempting a reentrant copy cannot observe a torn descriptor.
            // Recovery reads it only at the REP instruction, never here.
            s.active.store(true, Ordering::Relaxed);
            compiler_fence(Ordering::SeqCst);
            s.descriptor.set(active);
            // A same-thread signal observes the complete descriptor before
            // the assembly access. Do not move TLS stores across that call.
            compiler_fence(Ordering::SeqCst);
            Ok(Self)
        })
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        compiler_fence(Ordering::SeqCst);
        ACTIVE.with(|s| s.active.store(false, Ordering::Release));
    }
}

/// Called only by the fault handler, after excluding nested SEH delivery.
/// Require both cursors to agree with the interrupted REP iteration and the
/// fault to name its guest byte. Never accept a host operand fault.
pub(crate) fn recovery(sig: i32, code: i32, addr: u64, rip: u64, dst: u64, src: u64, left: u64) -> Option<u64> {
    if !matches!((sig, code), (11, 1 | 2) | (7, 1..=3)) || rip != minwine_guest_copy_fault as *const () as u64 {
        return None;
    }
    ACTIVE.with(|s| {
        if !s.active.load(Ordering::Acquire) {
            return None;
        }
        let a = s.descriptor.get();
        if left == 0 || left > a.len {
            return None;
        }
        let done = a.len - left;
        let (guest, host) = if a.write { (dst, src) } else { (src, dst) };
        (guest == a.guest + done && host == a.host + done && addr == guest)
            .then_some(minwine_guest_copy_recover as *const () as u64)
    })
}

// SysV ABI: RDI=dst, RSI=src, RDX=len. REP updates only the caller-saved
// RDI/RSI/RCX. No stack frame, no over-read, no callee-saved changes. CLD
// enforces the ABI on entry and on the recovery/success paths. EAX is 0/1.
core::arch::global_asm!(
    ".text",
    ".global minwine_guest_copy",
    ".hidden minwine_guest_copy",
    ".type minwine_guest_copy,@function",
    "minwine_guest_copy:",
    ".cfi_startproc",
    "cld",
    "mov rcx, rdx",
    ".global minwine_guest_copy_fault",
    ".hidden minwine_guest_copy_fault",
    "minwine_guest_copy_fault:",
    "rep movsb",
    "xor eax, eax",
    "ret",
    ".global minwine_guest_copy_recover",
    ".hidden minwine_guest_copy_recover",
    "minwine_guest_copy_recover:",
    "cld",
    "mov eax, 1",
    "ret",
    ".cfi_endproc",
    ".size minwine_guest_copy, .-minwine_guest_copy",
);

unsafe extern "C" {
    fn minwine_guest_copy(dst: *mut u8, src: *const u8, len: usize) -> u32;
    fn minwine_guest_copy_fault();
    fn minwine_guest_copy_recover();
}

#[cfg(test)]
mod tests;
