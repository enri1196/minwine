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
        if let Some(r) = self.read_unleased(&mut [(addr, &mut *buf)]) {
            return r;
        }
        let host = buf.as_mut_ptr();
        self.check(addr, host as u64, buf.len())?;
        let _mapping = crate::mm::lease().map_err(|_| CopyError::Fault)?;
        leased(&_mapping, (0, 0), addr, buf.len())?;
        let _active =
            ActiveGuard::enter(Active { guest: addr, host: host as u64, len: buf.len() as u64, write: false })?;
        // SAFETY: `addr` is in the claimed interval with no Rust objects;
        // `buf` is exclusively borrowed, valid and outside that interval.
        // Active TLS and thread setup allow the handler to recover guest
        // faults at the one copy instruction, without crossing Rust frames.
        let result = unsafe { minwine_guest_copy(host, addr as *const u8, buf.len()) };
        if result == 0 { Ok(()) } else { Err(CopyError::Fault) }
    }

    /// Copy into guest memory part by part, in order, under one ownership
    /// lease: the copies [`GuestAccess::write`] would make one after the
    /// other. The first failure stops them; earlier parts stay written.
    pub fn write_parts(&self, parts: &[(u64, &[u8])]) -> Result<(), CopyError> {
        if let Some(r) = self.write_unleased(parts) {
            return r;
        }
        let regions = crate::mm::lease().map_err(|_| CopyError::Fault)?;
        let mut run = (0, 0);
        for &(addr, data) in parts {
            if data.is_empty() {
                continue;
            }
            self.check(addr, data.as_ptr() as u64, data.len())?;
            run = leased(&regions, run, addr, data.len())?;
            let _active = ActiveGuard::enter(Active {
                guest: addr,
                host: data.as_ptr() as u64,
                len: data.len() as u64,
                write: true,
            })?;
            // SAFETY: as for `write`: the lease covers the guest range for
            // the whole loop, and `data` is a disjoint host slice.
            let result = unsafe { minwine_guest_copy(addr as *mut u8, data.as_ptr(), data.len()) };
            if result != 0 {
                return Err(CopyError::Fault);
            }
        }
        Ok(())
    }

    /// Copy out of guest memory part by part, in order, under one
    /// ownership lease. The first failure stops them.
    pub fn read_parts(&self, parts: &mut [(u64, &mut [u8])]) -> Result<(), CopyError> {
        if let Some(r) = self.read_unleased(parts) {
            return r;
        }
        let regions = crate::mm::lease().map_err(|_| CopyError::Fault)?;
        let mut run = (0, 0);
        for (addr, buf) in parts.iter_mut() {
            let (addr, buf) = (*addr, &mut **buf);
            if buf.is_empty() {
                continue;
            }
            let host = buf.as_mut_ptr();
            self.check(addr, host as u64, buf.len())?;
            run = leased(&regions, run, addr, buf.len())?;
            let _active =
                ActiveGuard::enter(Active { guest: addr, host: host as u64, len: buf.len() as u64, write: false })?;
            // SAFETY: as for `read`: the lease covers the guest range for the
            // whole loop, and `buf` is exclusively borrowed host memory.
            let result = unsafe { minwine_guest_copy(host, addr as *const u8, buf.len()) };
            if result != 0 {
                return Err(CopyError::Fault);
            }
        }
        Ok(())
    }

    /// A read without the ownership lease (D312): when every part lies in a
    /// run this thread found owned under the current ownership version, copy
    /// it, then check that the version did not change. Ownership changes
    /// bump the version before they unmap anything, so an unchanged version
    /// means every byte came from guest storage. `None` (a part outside a
    /// known run, or a change meanwhile) asks for the leased copy, which
    /// overwrites whatever this one read. Writes never do this: a write
    /// must not land in memory that stopped being the guest's.
    fn read_unleased(&self, parts: &mut [(u64, &mut [u8])]) -> Option<Result<(), CopyError>> {
        let version = crate::mm::owned_version_acquire();
        let runs = RUNS.with(Cell::get);
        for (addr, buf) in parts.iter() {
            let end = addr.checked_add(buf.len() as u64)?;
            if !buf.is_empty() && !runs.iter().any(|&(v, s, e)| v == version && s <= *addr && end <= e) {
                return None;
            }
        }
        let mut result = Ok(());
        for (addr, buf) in parts.iter_mut() {
            let (addr, buf) = (*addr, &mut **buf);
            if buf.is_empty() {
                continue;
            }
            let host = buf.as_mut_ptr();
            if let Err(e) = self.check(addr, host as u64, buf.len()) {
                return Some(Err(e));
            }
            let active =
                ActiveGuard::enter(Active { guest: addr, host: host as u64, len: buf.len() as u64, write: false });
            let _active = match active {
                Ok(a) => a,
                Err(e) => return Some(Err(e)),
            };
            // SAFETY: `addr..addr + len` is in the claimed interval and was
            // owned guest storage under `version`; should it change during
            // the copy, a fault is recovered as for any guest copy and the
            // result is discarded below. `buf` is exclusively borrowed host
            // memory outside the interval.
            if unsafe { minwine_guest_copy(host, addr as *const u8, buf.len()) } != 0 {
                result = Err(CopyError::Fault);
                break;
            }
        }
        // The copies' loads complete before the version is read again.
        std::sync::atomic::fence(Ordering::SeqCst);
        (crate::mm::owned_version_acquire() == version).then_some(result)
    }

    /// A write without the ownership lease: when every part lies in a run
    /// this thread found owned under the version [`crate::mm::InFlight`]
    /// read, copy them in order, as [`GuestAccess::write_parts`] does. The
    /// in-flight mark holds off any ownership change until the copies are
    /// done, so they land in guest storage. `None` (a part outside a known
    /// run, or a thread past its slot) asks for the leased copy; nothing is
    /// written then.
    fn write_unleased(&self, parts: &[(u64, &[u8])]) -> Option<Result<(), CopyError>> {
        let (_in_flight, version) = crate::mm::InFlight::enter()?;
        let runs = RUNS.with(Cell::get);
        for &(addr, data) in parts {
            let end = addr.checked_add(data.len() as u64)?;
            if !data.is_empty() && !runs.iter().any(|&(v, s, e)| v == version && s <= addr && end <= e) {
                return None;
            }
        }
        for &(addr, data) in parts {
            if data.is_empty() {
                continue;
            }
            if let Err(e) = self.check(addr, data.as_ptr() as u64, data.len()) {
                return Some(Err(e));
            }
            let active = ActiveGuard::enter(Active {
                guest: addr,
                host: data.as_ptr() as u64,
                len: data.len() as u64,
                write: true,
            });
            let _active = match active {
                Ok(a) => a,
                Err(e) => return Some(Err(e)),
            };
            // SAFETY: as for `write`: the range was owned guest storage
            // under `version`, and the in-flight mark keeps it so until the
            // copy is done. `data` is a disjoint host slice.
            if unsafe { minwine_guest_copy(addr as *mut u8, data.as_ptr(), data.len()) } != 0 {
                return Some(Err(CopyError::Fault));
            }
        }
        Some(Ok(()))
    }

    /// Copy into guest memory. An error does not roll back a written prefix.
    pub fn write(&self, addr: u64, data: &[u8]) -> Result<(), CopyError> {
        if data.is_empty() {
            return Ok(());
        }
        if let Some(r) = self.write_unleased(&[(addr, data)]) {
            return r;
        }
        self.check(addr, data.as_ptr() as u64, data.len())?;
        let _mapping = crate::mm::lease().map_err(|_| CopyError::Fault)?;
        leased(&_mapping, (0, 0), addr, data.len())?;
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

    /// Read up to `len` bytes of `fd` at `offset` straight into guest
    /// memory at `addr`, if the page cache already holds them (D827):
    /// `preadv2` with `RWF_NOWAIT`, so the ownership lease, held across the
    /// call as for a guarded write, never waits for a disk. The kernel
    /// copies to the guest's pages itself; a fault there is `EFAULT`, not a
    /// signal. Bytes read (0 at the end of the file), or why not:
    /// [`ReadInto::WouldBlock`] when the data is not cached.
    pub fn read_fd_cached(&self, fd: std::os::fd::BorrowedFd<'_>, addr: u64, len: usize, offset: u64) -> ReadInto {
        if len == 0 {
            return ReadInto::Read(0);
        }
        let Some(end) = addr.checked_add(len as u64) else { return ReadInto::Fault };
        if addr < self.start || end > self.end {
            return ReadInto::Fault;
        }
        let Ok(offset) = i64::try_from(offset) else { return ReadInto::Error(libc::EINVAL) };
        let Ok(mapping) = crate::mm::lease() else { return ReadInto::Fault };
        if leased(&mapping, (0, 0), addr, len).is_err() {
            return ReadInto::Fault;
        }
        let iov = libc::iovec { iov_base: addr as *mut libc::c_void, iov_len: len };
        loop {
            // SAFETY: `addr..addr + len` is guest storage owned under the
            // held lease (no host object lives there, and it cannot be
            // unmapped or given to the host meanwhile); the kernel writes it
            // with user-copy semantics, so an unmapped or protected page is
            // EFAULT. No Rust reference to it is formed.
            let r = unsafe { libc::preadv2(std::os::fd::AsRawFd::as_raw_fd(&fd), &iov, 1, offset, libc::RWF_NOWAIT) };
            if r >= 0 {
                return ReadInto::Read(r as usize);
            }
            match std::io::Error::last_os_error().raw_os_error().unwrap_or(0) {
                libc::EINTR => continue,
                libc::EAGAIN => return ReadInto::WouldBlock,
                libc::EFAULT => return ReadInto::Fault,
                // A file system without RWF_NOWAIT for reads.
                libc::EOPNOTSUPP => return ReadInto::WouldBlock,
                e => return ReadInto::Error(e),
            }
        }
    }
}

/// What [`GuestAccess::read_fd_cached`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadInto {
    /// This many bytes; 0 at the end of the file.
    Read(usize),
    /// The data is not in the page cache (or the file system cannot say):
    /// nothing was read.
    WouldBlock,
    /// The guest range is not the guest's, or a page of it faulted.
    Fault,
    /// The read failed with this errno.
    Error(i32),
}

thread_local! {
    /// Owned runs this thread's copies found, with the ownership version
    /// they were found under (two: a stack and a data buffer).
    static RUNS: Cell<[(u64, u64, u64); 2]> = const { Cell::new([(u64::MAX, 0, 0); 2]) };
}

/// The owned run covering `addr..addr + len` under `regions`: `run` (the
/// last one found under the same lease), a run this thread found under the
/// current ownership version (the lease holds it), else a lookup.
fn leased(
    regions: &std::collections::BTreeMap<u64, u64>,
    run: (u64, u64),
    addr: u64,
    len: usize,
) -> Result<(u64, u64), CopyError> {
    let end = addr.checked_add(len as u64).ok_or(CopyError::Overflow)?;
    if run.0 <= addr && end <= run.1 {
        return Ok(run);
    }
    let version = crate::mm::owned_version();
    let mut runs = RUNS.with(Cell::get);
    if let Some(&(_, s, e)) = runs.iter().find(|&&(v, s, e)| v == version && s <= addr && end <= e) {
        return Ok((s, e));
    }
    let (s, e) = crate::mm::leased_run(regions, addr, len as u64).ok_or(CopyError::Fault)?;
    runs[1] = runs[0];
    runs[0] = (version, s, e);
    RUNS.with(|r| r.set(runs));
    Ok((s, e))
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
