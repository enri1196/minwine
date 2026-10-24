//! The ring between the broker and the guest child (D64): a sealed memfd
//! shared by both processes, with a header page, one page per thread slot
//! and the bootstrap area.
//!
//! ```text
//! page 0              header: magic, version, slot count and size, where
//!                     the bootstrap area is; the exit record (D66)
//! page 1 + i          slot i: 0x00 req_seq, 0x04 resp_seq (u32 futexes),
//!                     0x08 reply kind, 0x0C status, 0x40 the RawCall
//! page 1 + SLOTS ...  the bootstrap area (D65, D67)
//! ```
//!
//! **Why this can be safe.** The memfd is created and sized by the broker,
//! then sealed against shrinking and growing, so neither side can take
//! SIGBUS on its mapping. The mapping lives as long as the [`Ring`] value
//! and lies outside the guest range. Every access to it goes through
//! atomics, because the other process (hostile, on the broker's side of
//! things) may write any byte at any time: a torn or changing value is
//! then only a wrong number, which the protocol in `gateway` checks, never
//! undefined behaviour. The broker copies a slot's `RawCall` out once and
//! never reads it again (plan §8, invariant 2).
//!
//! The process side (fork, exec, pidfd) is [`process`].

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

pub mod process;

/// The ring's page size.
pub const PAGE: usize = 0x1000;
/// Thread slots: a hard ceiling on guest threads (D64).
pub const SLOTS: u32 = 256;
/// `"MWRN"`.
pub const MAGIC: u32 = u32::from_le_bytes(*b"MWRN");
pub const VERSION: u32 = 1;
/// Largest bootstrap area (D67).
pub const MAX_BOOTSTRAP: usize = 4 << 20;
/// Size of the `RawCall` in a slot.
pub const CALL_SIZE: usize = 136;
/// Longest message in the exit record.
pub const EXIT_MESSAGE_MAX: usize = 256;

/// Header offsets.
mod hdr {
    pub const MAGIC: usize = 0x00;
    pub const VERSION: usize = 0x04;
    pub const SLOT_COUNT: usize = 0x08;
    pub const SLOT_SIZE: usize = 0x0C;
    pub const BOOT_OFF: usize = 0x10;
    pub const BOOT_LEN: usize = 0x18;
    /// The exit record: `STATE` is written last (release).
    pub const EXIT_STATE: usize = 0x40;
    pub const EXIT_KIND: usize = 0x44;
    pub const EXIT_CODE: usize = 0x48;
    pub const EXIT_SIGNAL: usize = 0x4C;
    pub const EXIT_RIP: usize = 0x50;
    pub const EXIT_ADDR: usize = 0x58;
    pub const EXIT_MSG_LEN: usize = 0x60;
    pub const EXIT_MSG: usize = 0x80;
}

/// Slot offsets.
mod slot {
    pub const REQ_SEQ: usize = 0x00;
    pub const RESP_SEQ: usize = 0x04;
    pub const KIND: usize = 0x08;
    pub const STATUS: usize = 0x0C;
    pub const CALL: usize = 0x40;
}

/// Reply kinds (D64, D75).
pub const REPLY_RETURN: u32 = 0;
pub const REPLY_EXIT: u32 = 1;
pub const REPLY_EXIT_THREAD: u32 = 2;

/// What an ended thread leaves in its slot's `req_seq` (D75): the slot may
/// be given to a new thread.
pub const RELEASED: u32 = 0xFFFF_FFFF;

/// What the exit record says (D66, D67).
pub mod exit_kind {
    /// A fatal fault (D76, D85): signal, RIP and fault address are set,
    /// and the message is the reason.
    pub const FAULT: u32 = 1;
    /// The runtime failed (it could not start the process): a message.
    pub const RUNTIME_ERROR: u32 = 2;
    /// A panic in the child: a message.
    pub const PANIC: u32 = 3;
}

const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_SHARED: i32 = 0x01;
const MAP_FAILED: usize = usize::MAX;
const MFD_CLOEXEC: u32 = 1;
const MFD_ALLOW_SEALING: u32 = 2;
const F_ADD_SEALS: i32 = 1033;
const F_GET_SEALS: i32 = 1034;
const F_SEAL_SEAL: i32 = 1;
const F_SEAL_SHRINK: i32 = 2;
const F_SEAL_GROW: i32 = 4;
const SEALS: i32 = F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW;
const SEEK_END: i32 = 2;
const SYS_FUTEX: i64 = 202;
const FUTEX_WAIT: i64 = 0;
const FUTEX_WAKE: i64 = 1;

unsafe extern "C" {
    fn mmap(
        addr: *mut core::ffi::c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        off: i64,
    ) -> *mut core::ffi::c_void;
    fn munmap(addr: *mut core::ffi::c_void, len: usize) -> i32;
    fn memfd_create(name: *const core::ffi::c_char, flags: u32) -> i32;
    fn ftruncate(fd: i32, len: i64) -> i32;
    fn lseek(fd: i32, off: i64, whence: i32) -> i64;
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    fn syscall(nr: i64, ...) -> i64;
}

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("not a minwine ring: {what}"))
}

/// The pages before the bootstrap area.
const fn fixed_len() -> usize {
    (1 + SLOTS as usize) * PAGE
}

/// The shared ring, mapped read-write at a host address outside the guest
/// range. Unmapped on drop.
#[derive(Debug)]
pub struct Ring {
    fd: OwnedFd,
    host: u64,
    len: usize,
    boot_len: usize,
}

impl Ring {
    /// Create a ring holding `bootstrap` (the broker side, before the
    /// fork): memfd, size, header, bootstrap, seals.
    pub fn create(bootstrap: &[u8]) -> io::Result<Ring> {
        if bootstrap.len() > MAX_BOOTSTRAP {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "the bootstrap data is too large for the ring"));
        }
        let len = fixed_len() + bootstrap.len().next_multiple_of(PAGE);
        // SAFETY: the name is a NUL-terminated literal; memfd_create returns
        // a new descriptor or -1.
        let fd = unsafe { memfd_create(c"minwine-ring".as_ptr(), MFD_CLOEXEC | MFD_ALLOW_SEALING) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` was just returned by the kernel and nothing else owns it.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        // SAFETY: plain syscall on our own descriptor.
        if unsafe { ftruncate(fd.as_raw_fd(), len as i64) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let ring = Ring::map(fd, len, bootstrap.len())?;
        ring.u32_at(hdr::MAGIC).store(MAGIC, Ordering::Relaxed);
        ring.u32_at(hdr::VERSION).store(VERSION, Ordering::Relaxed);
        ring.u32_at(hdr::SLOT_COUNT).store(SLOTS, Ordering::Relaxed);
        ring.u32_at(hdr::SLOT_SIZE).store(PAGE as u32, Ordering::Relaxed);
        ring.u64_at(hdr::BOOT_OFF).store(fixed_len() as u64, Ordering::Relaxed);
        ring.u32_at(hdr::BOOT_LEN).store(bootstrap.len() as u32, Ordering::Relaxed);
        for (i, &b) in bootstrap.iter().enumerate() {
            ring.u8_at(fixed_len() + i).store(b, Ordering::Relaxed);
        }
        // SAFETY: plain fcntl on our own descriptor.
        if unsafe { fcntl(ring.fd.as_raw_fd(), F_ADD_SEALS, SEALS) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(ring)
    }

    /// Map a ring received as `fd` (the child side, or a test acting as a
    /// hostile guest), after checking the seals, the size and the header.
    pub fn from_fd(fd: OwnedFd) -> io::Result<Ring> {
        // SAFETY: plain fcntl on a descriptor we own.
        let seals = unsafe { fcntl(fd.as_raw_fd(), F_GET_SEALS) };
        if seals < 0 || seals & SEALS != SEALS {
            return Err(invalid("not a sealed memfd"));
        }
        // SAFETY: plain lseek on a descriptor we own; it only reports the size.
        let size = unsafe { lseek(fd.as_raw_fd(), 0, SEEK_END) };
        let size = usize::try_from(size).map_err(|_| invalid("no size"))?;
        if size < fixed_len() || size > fixed_len() + MAX_BOOTSTRAP || !size.is_multiple_of(PAGE) {
            return Err(invalid("wrong size"));
        }
        let mut ring = Ring::map(fd, size, 0)?;
        let field = |o| ring.u32_at(o).load(Ordering::Relaxed);
        if field(hdr::MAGIC) != MAGIC || field(hdr::VERSION) != VERSION {
            return Err(invalid("wrong magic or version"));
        }
        if field(hdr::SLOT_COUNT) != SLOTS || field(hdr::SLOT_SIZE) != PAGE as u32 {
            return Err(invalid("wrong slot layout"));
        }
        let boot_len = field(hdr::BOOT_LEN) as usize;
        if ring.u64_at(hdr::BOOT_OFF).load(Ordering::Relaxed) != fixed_len() as u64
            || boot_len > size - fixed_len()
            || boot_len.next_multiple_of(PAGE) != size - fixed_len()
        {
            return Err(invalid("wrong bootstrap area"));
        }
        ring.boot_len = boot_len;
        Ok(ring)
    }

    fn map(fd: OwnedFd, len: usize, boot_len: usize) -> io::Result<Ring> {
        // SAFETY: a NULL address lets the kernel choose a free range, so no
        // existing mapping is affected; `fd` is a memfd of at least `len`
        // bytes that cannot shrink once sealed (checked or done by the
        // callers before any other process holds it).
        let p = unsafe { mmap(core::ptr::null_mut(), len, PROT_READ | PROT_WRITE, MAP_SHARED, fd.as_raw_fd(), 0) };
        if p as usize == MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let ring = Ring { fd, host: p as u64, len, boot_len };
        if let Some((start, end)) = crate::mm::guest_range()
            && ring.host < end
            && ring.host + len as u64 > start
        {
            return Err(io::Error::other("the kernel placed the ring inside the guest range"));
        }
        Ok(ring)
    }

    fn check(&self, off: usize, size: usize) -> u64 {
        // Offsets are constants of this module or bounded by the callers;
        // a bad one is a bug here, not guest input.
        assert!(
            off.checked_add(size).is_some_and(|e| e <= self.len) && off.is_multiple_of(size),
            "ring offset {off:#x}"
        );
        self.host + off as u64
    }

    fn u8_at(&self, off: usize) -> &AtomicU8 {
        let at = self.check(off, 1);
        // SAFETY: `at` lies in our shared mapping, which lives as long as
        // `self`; every access to the mapping is atomic.
        unsafe { AtomicU8::from_ptr(at as *mut u8) }
    }

    fn u32_at(&self, off: usize) -> &AtomicU32 {
        let at = self.check(off, 4);
        // SAFETY: as for `u8_at`, 4-byte aligned (checked).
        unsafe { AtomicU32::from_ptr(at as *mut u32) }
    }

    fn u64_at(&self, off: usize) -> &AtomicU64 {
        let at = self.check(off, 8);
        // SAFETY: as for `u8_at`, 8-byte aligned (checked).
        unsafe { AtomicU64::from_ptr(at as *mut u64) }
    }

    /// The memfd, to pass to the child as fd 3.
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    /// A copy of the bootstrap area.
    pub fn bootstrap(&self) -> Vec<u8> {
        (0..self.boot_len).map(|i| self.u8_at(fixed_len() + i).load(Ordering::Relaxed)).collect()
    }

    /// Slot `i`, if it exists.
    pub fn slot(&self, i: u32) -> Option<Slot<'_>> {
        (i < SLOTS).then(|| Slot { ring: self, base: (1 + i as usize) * PAGE })
    }

    /// Write the exit record (the child: fatal runtime errors and panics).
    pub fn write_exit_record(&self, r: &ExitRecord) {
        self.u32_at(hdr::EXIT_KIND).store(r.kind, Ordering::Relaxed);
        self.u32_at(hdr::EXIT_CODE).store(r.code, Ordering::Relaxed);
        self.u32_at(hdr::EXIT_SIGNAL).store(r.signal, Ordering::Relaxed);
        self.u64_at(hdr::EXIT_RIP).store(r.rip, Ordering::Relaxed);
        self.u64_at(hdr::EXIT_ADDR).store(r.addr, Ordering::Relaxed);
        let msg = &r.message[..r.message.len().min(EXIT_MESSAGE_MAX)];
        for (i, &b) in msg.iter().enumerate() {
            self.u8_at(hdr::EXIT_MSG + i).store(b, Ordering::Relaxed);
        }
        self.u32_at(hdr::EXIT_MSG_LEN).store(msg.len() as u32, Ordering::Relaxed);
        self.u32_at(hdr::EXIT_STATE).store(1, Ordering::Release);
    }

    /// The exit record, if one was written (the broker, after the child
    /// exited). Guest-controlled: any field may hold anything.
    pub fn exit_record(&self) -> Option<ExitRecord> {
        if self.u32_at(hdr::EXIT_STATE).load(Ordering::Acquire) == 0 {
            return None;
        }
        let n = (self.u32_at(hdr::EXIT_MSG_LEN).load(Ordering::Relaxed) as usize).min(EXIT_MESSAGE_MAX);
        Some(ExitRecord {
            kind: self.u32_at(hdr::EXIT_KIND).load(Ordering::Relaxed),
            code: self.u32_at(hdr::EXIT_CODE).load(Ordering::Relaxed),
            signal: self.u32_at(hdr::EXIT_SIGNAL).load(Ordering::Relaxed),
            rip: self.u64_at(hdr::EXIT_RIP).load(Ordering::Relaxed),
            addr: self.u64_at(hdr::EXIT_ADDR).load(Ordering::Relaxed),
            message: (0..n).map(|i| self.u8_at(hdr::EXIT_MSG + i).load(Ordering::Relaxed)).collect(),
        })
    }

    /// Let the fault handler's fatal path write this ring's exit record
    /// instead of printing (the child, D66). The ring must live until the
    /// process exits, hence `'static`.
    pub fn install_fault_record(&'static self) {
        crate::signals::set_exit_record(self.host + hdr::EXIT_STATE as u64);
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        // SAFETY: the mapping was created by `Ring::map` and is owned by
        // this value; only atomics through `self` touched it.
        unsafe { munmap(self.host as *mut _, self.len) };
    }
}

/// Write a fault into the exit record whose state field is at `state`, from
/// the signal handler: plain atomic stores, async-signal-safe. `reason`
/// (M7: "in host code", "stack overflow", ...) goes in the message.
pub(crate) fn record_fault(state: u64, signal: u32, code: u32, rip: u64, addr: u64, reason: &[u8]) {
    let base = state - hdr::EXIT_STATE as u64;
    let u32_at = |o: usize| {
        // SAFETY: `state` was registered by `install_fault_record` from a
        // `'static` ring, so the header page is mapped for the rest of the
        // process; the offsets are aligned header fields.
        unsafe { AtomicU32::from_ptr((base + o as u64) as *mut u32) }
    };
    let u64_at = |o: usize| {
        // SAFETY: as above, 8-byte aligned fields.
        unsafe { AtomicU64::from_ptr((base + o as u64) as *mut u64) }
    };
    u32_at(hdr::EXIT_KIND).store(exit_kind::FAULT, Ordering::Relaxed);
    u32_at(hdr::EXIT_CODE).store(code, Ordering::Relaxed);
    u32_at(hdr::EXIT_SIGNAL).store(signal, Ordering::Relaxed);
    u64_at(hdr::EXIT_RIP).store(rip, Ordering::Relaxed);
    u64_at(hdr::EXIT_ADDR).store(addr, Ordering::Relaxed);
    let reason = &reason[..reason.len().min(EXIT_MESSAGE_MAX)];
    for (i, &b) in reason.iter().enumerate() {
        // SAFETY: as above; the message area lies in the header page.
        let byte = unsafe { core::sync::atomic::AtomicU8::from_ptr((base + (hdr::EXIT_MSG + i) as u64) as *mut u8) };
        byte.store(b, Ordering::Relaxed);
    }
    u32_at(hdr::EXIT_MSG_LEN).store(reason.len() as u32, Ordering::Relaxed);
    u32_at(hdr::EXIT_STATE).store(1, Ordering::Release);
}

/// The header's exit record (D66, D67).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitRecord {
    /// [`exit_kind`].
    pub kind: u32,
    /// The exit code the child reports.
    pub code: u32,
    /// For a fault: the signal, RIP and fault address.
    pub signal: u32,
    pub rip: u64,
    pub addr: u64,
    /// At most [`EXIT_MESSAGE_MAX`] bytes.
    pub message: Vec<u8>,
}

/// One thread's slot.
#[derive(Clone, Copy, Debug)]
pub struct Slot<'a> {
    ring: &'a Ring,
    base: usize,
}

fn futex(word: &AtomicU32, op: i64, val: u32, timeout: Option<Duration>) -> i64 {
    let ts = timeout.map(|d| Timespec { sec: d.as_secs() as i64, nsec: d.subsec_nanos() as i64 });
    let tp = ts.as_ref().map_or(core::ptr::null(), |t| t as *const Timespec);
    // SAFETY: `word` is a live, aligned 32-bit word in the shared mapping;
    // FUTEX_WAIT only reads it and sleeps, FUTEX_WAKE only wakes waiters,
    // and `tp` is NULL or points to a valid timespec for the call.
    unsafe { syscall(SYS_FUTEX, word.as_ptr(), op, val as i64, tp, 0u64, 0u32) }
}

impl Slot<'_> {
    fn word(&self, off: usize) -> &AtomicU32 {
        self.ring.u32_at(self.base + off)
    }

    /// The request counter (acquire).
    pub fn req_seq(&self) -> u32 {
        self.word(slot::REQ_SEQ).load(Ordering::Acquire)
    }

    /// The response counter (acquire).
    pub fn resp_seq(&self) -> u32 {
        self.word(slot::RESP_SEQ).load(Ordering::Acquire)
    }

    /// Set the request counter (release) and wake the slot's worker. The
    /// guest side posts calls this way; the broker uses it only to wake its
    /// own worker once the child is gone.
    pub fn store_req_seq(&self, seq: u32) {
        self.word(slot::REQ_SEQ).store(seq, Ordering::Release);
        futex(self.word(slot::REQ_SEQ), FUTEX_WAKE, i32::MAX as u32, None);
    }

    /// The guest side: write the call, then publish it as request `seq`.
    pub fn post_request(&self, call: &[u8; CALL_SIZE], seq: u32) {
        for (i, w) in call.chunks_exact(8).enumerate() {
            let v = u64::from_le_bytes(w.try_into().unwrap_or([0; 8]));
            self.ring.u64_at(self.base + slot::CALL + i * 8).store(v, Ordering::Relaxed);
        }
        self.store_req_seq(seq);
    }

    /// Sleep while the request counter is `seen` (or until `timeout`).
    /// Returns early on any wake; callers re-read the counter.
    pub fn wait_request(&self, seen: u32, timeout: Option<Duration>) {
        futex(self.word(slot::REQ_SEQ), FUTEX_WAIT, seen, timeout);
    }

    /// The broker side: copy the call out, once.
    pub fn read_call(&self) -> [u8; CALL_SIZE] {
        let mut out = [0u8; CALL_SIZE];
        for (i, w) in out.chunks_exact_mut(8).enumerate() {
            w.copy_from_slice(&self.ring.u64_at(self.base + slot::CALL + i * 8).load(Ordering::Relaxed).to_le_bytes());
        }
        out
    }

    /// The broker side: write the reply, then publish it as response `seq`
    /// and wake the calling thread.
    pub fn post_reply(&self, kind: u32, status: u32, seq: u32) {
        self.word(slot::KIND).store(kind, Ordering::Relaxed);
        self.word(slot::STATUS).store(status, Ordering::Relaxed);
        self.word(slot::RESP_SEQ).store(seq, Ordering::Release);
        futex(self.word(slot::RESP_SEQ), FUTEX_WAKE, i32::MAX as u32, None);
    }

    /// Sleep while the response counter is `seen`.
    pub fn wait_reply(&self, seen: u32, timeout: Option<Duration>) {
        futex(self.word(slot::RESP_SEQ), FUTEX_WAIT, seen, timeout);
    }

    /// The reply's kind and status (after the response counter moved).
    pub fn reply(&self) -> (u32, u32) {
        (self.word(slot::KIND).load(Ordering::Relaxed), self.word(slot::STATUS).load(Ordering::Relaxed))
    }

    /// The guest side: the slot's thread has ended and lets the slot go
    /// (D75). Nothing on that thread touches the slot afterwards.
    pub fn release(&self) {
        self.word(slot::REQ_SEQ).store(RELEASED, Ordering::Release);
    }

    /// The broker side, for a new thread: if the old one released the
    /// slot, reset both counters to `fresh` and return true.
    pub fn reset_if_released(&self, fresh: u32) -> bool {
        if self.req_seq() != RELEASED {
            return false;
        }
        self.word(slot::RESP_SEQ).store(fresh, Ordering::Relaxed);
        self.word(slot::REQ_SEQ).store(fresh, Ordering::Release);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reopen(r: &Ring) -> Ring {
        Ring::from_fd(r.fd().try_clone_to_owned().unwrap()).unwrap()
    }

    #[test]
    fn create_and_reopen() {
        let boot: Vec<u8> = (0..5000u32).map(|i| i as u8).collect();
        let r = Ring::create(&boot).unwrap();
        let other = reopen(&r);
        assert_eq!(other.bootstrap(), boot);
        assert_eq!(r.slot(SLOTS - 1).map(|s| s.base), Some(SLOTS as usize * PAGE));
        assert!(r.slot(SLOTS).is_none());
        let empty = Ring::create(&[]).unwrap();
        assert_eq!(reopen(&empty).bootstrap(), Vec::<u8>::new());
        assert!(Ring::create(&vec![0; MAX_BOOTSTRAP + 1]).is_err());
    }

    #[test]
    fn the_size_is_sealed() {
        let r = Ring::create(b"x").unwrap();
        // SAFETY: plain syscall on a descriptor `r` owns; it must fail.
        assert_ne!(unsafe { ftruncate(r.fd().as_raw_fd(), 0) }, 0, "cannot shrink");
        // SAFETY: as above.
        assert_ne!(unsafe { ftruncate(r.fd().as_raw_fd(), 1 << 30) }, 0, "cannot grow");
    }

    #[test]
    fn refuses_what_is_not_a_ring() {
        // An unsealed memfd of the right size, and a sealed one with a bad
        // header.
        // SAFETY: as in `Ring::create`.
        let fd = unsafe { memfd_create(c"t".as_ptr(), MFD_CLOEXEC | MFD_ALLOW_SEALING) };
        // SAFETY: just created, owned by nothing else.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        // SAFETY: plain syscall on our descriptor.
        assert_eq!(unsafe { ftruncate(fd.as_raw_fd(), fixed_len() as i64) }, 0);
        let dup = fd.try_clone().unwrap();
        assert!(Ring::from_fd(fd).unwrap_err().to_string().contains("sealed"));
        // SAFETY: plain fcntl on our descriptor.
        assert_eq!(unsafe { fcntl(dup.as_raw_fd(), F_ADD_SEALS, SEALS) }, 0);
        assert!(Ring::from_fd(dup).unwrap_err().to_string().contains("magic"));
    }

    #[test]
    fn a_call_and_its_reply_cross_between_mappings() {
        let broker = Ring::create(&[]).unwrap();
        let guest = reopen(&broker);
        let (b, g) = (broker.slot(3).unwrap(), guest.slot(3).unwrap());
        let mut call = [0u8; CALL_SIZE];
        call.iter_mut().enumerate().for_each(|(i, c)| *c = i as u8);
        g.post_request(&call, 1);
        assert_eq!(b.req_seq(), 1);
        assert_eq!(b.read_call(), call);
        b.post_reply(REPLY_EXIT, 0xC000_0005, 1);
        assert_eq!((g.resp_seq(), g.reply()), (1, (REPLY_EXIT, 0xC000_0005)));
        assert_eq!(broker.slot(2).unwrap().req_seq(), 0, "other slots are untouched");
    }

    #[test]
    fn a_released_slot_is_reset_for_a_new_thread() {
        let broker = Ring::create(&[]).unwrap();
        let guest = reopen(&broker);
        let (b, g) = (broker.slot(5).unwrap(), guest.slot(5).unwrap());
        g.post_request(&[0; CALL_SIZE], 1);
        b.post_reply(REPLY_EXIT_THREAD, 3, 1);
        assert!(!b.reset_if_released(0), "still in use");
        g.release();
        assert!(b.reset_if_released(0));
        assert_eq!((g.req_seq(), g.resp_seq()), (0, 0));
        assert!(!b.reset_if_released(0), "reset once");
    }

    #[test]
    fn waits_wake_across_threads() {
        let broker = std::sync::Arc::new(Ring::create(&[]).unwrap());
        let guest = reopen(&broker);
        let b2 = broker.clone();
        let t = std::thread::spawn(move || {
            let s = b2.slot(0).unwrap();
            while s.req_seq() == 0 {
                s.wait_request(0, Some(Duration::from_secs(5)));
            }
            s.post_reply(REPLY_RETURN, 7, 1);
        });
        let s = guest.slot(0).unwrap();
        s.post_request(&[0; CALL_SIZE], 1);
        while s.resp_seq() == 0 {
            s.wait_reply(0, Some(Duration::from_secs(5)));
        }
        assert_eq!(s.reply(), (REPLY_RETURN, 7));
        t.join().unwrap();
        // A wait on a value that already changed returns at once.
        s.wait_reply(0, None);
    }

    #[test]
    fn exit_records_round_trip_and_are_bounded() {
        let r = Ring::create(&[]).unwrap();
        assert_eq!(r.exit_record(), None);
        let rec = ExitRecord {
            kind: exit_kind::PANIC,
            code: 0xC000_00E5,
            signal: 0,
            rip: 1,
            addr: 2,
            message: vec![b'x'; EXIT_MESSAGE_MAX + 10],
        };
        r.write_exit_record(&rec);
        let got = reopen(&r).exit_record().unwrap();
        assert_eq!(got.message.len(), EXIT_MESSAGE_MAX);
        assert_eq!((got.kind, got.code, got.rip, got.addr), (exit_kind::PANIC, 0xC000_00E5, 1, 2));
        record_fault(r.host + hdr::EXIT_STATE as u64, 11, 0xC000_0005, 0x1400, 0, b"");
        let f = r.exit_record().unwrap();
        assert_eq!((f.kind, f.signal, f.code, f.rip, f.message.len()), (exit_kind::FAULT, 11, 0xC000_0005, 0x1400, 0));
    }
}
