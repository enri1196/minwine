//! Fault-handling stopgap until M7 (plan §5 M2).
//!
//! SIGSEGV/SIGBUS, SIGILL and SIGFPE run a handler on an alternate signal
//! stack. It logs the signal, RIP and the fault address to stderr, then
//! exits the process with the matching NTSTATUS: `0xC0000005`,
//! `0xC000001D` or `0xC0000094`. M7 replaces this with translation into SEH
//! exceptions.
//!
//! The handler is async-signal-safe: no allocation and no locks, only
//! `write(2)` and `_exit(2)`.
//!
//! In the guest child (M5) there is no stderr: the handler stores the
//! signal, RIP, fault address and exit code in the ring's exit record
//! instead, with plain atomic stores, and the broker prints the message
//! (D66, [`set_exit_record`]).

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::mm::HostStack;

const SIGILL: i32 = 4;
const SIGBUS: i32 = 7;
const SIGFPE: i32 = 8;
const SIGSEGV: i32 = 11;
const SA_SIGINFO: i32 = 0x4;
const SA_ONSTACK: i32 = 0x0800_0000;
const SS_DISABLE: i32 = 2;

pub const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
pub const STATUS_ILLEGAL_INSTRUCTION: u32 = 0xC000_001D;
pub const STATUS_INTEGER_DIVIDE_BY_ZERO: u32 = 0xC000_0094;

/// Size of the alternate signal stack.
pub const ALT_STACK_SIZE: u64 = 64 * 1024;

/// `si_addr` in `siginfo_t` for the fault signals (x86-64).
const SIGINFO_ADDR: usize = 16;
/// `uc_mcontext.gregs[REG_RIP]` in glibc's `ucontext_t` (x86-64): the
/// context starts at 40, and `REG_RIP` is register 16.
const UCONTEXT_RIP: usize = 40 + 16 * 8;

/// glibc's `struct sigaction` on x86-64.
#[repr(C)]
struct SigAction {
    handler: usize,
    mask: [u64; 16],
    flags: i32,
    restorer: usize,
}

/// `stack_t`.
#[repr(C)]
struct StackT {
    sp: *mut core::ffi::c_void,
    flags: i32,
    size: usize,
}

unsafe extern "C" {
    fn sigaction(sig: i32, act: *const SigAction, old: *mut SigAction) -> i32;
    fn sigaltstack(ss: *const StackT, old: *mut StackT) -> i32;
    fn write(fd: i32, buf: *const u8, n: usize) -> isize;
    fn _exit(code: i32) -> !;
}

/// The exit record the handler fills instead of printing (0: none).
static EXIT_RECORD: AtomicU64 = AtomicU64::new(0);

/// Make the handler write faults to the exit record at `state` (the
/// guest child). Only `crate::ring::Ring::install_fault_record` calls
/// this, with a ring that lives for the rest of the process.
pub(crate) fn set_exit_record(state: u64) {
    EXIT_RECORD.store(state, Ordering::Release);
}

/// The exit status and a name for a fault signal.
pub fn status_for(sig: i32) -> (u32, &'static str) {
    match sig {
        SIGSEGV => (STATUS_ACCESS_VIOLATION, "SIGSEGV"),
        SIGBUS => (STATUS_ACCESS_VIOLATION, "SIGBUS"),
        SIGILL => (STATUS_ILLEGAL_INSTRUCTION, "SIGILL"),
        SIGFPE => (STATUS_INTEGER_DIVIDE_BY_ZERO, "SIGFPE"),
        _ => (STATUS_ACCESS_VIOLATION, "signal"),
    }
}

/// A fixed-size line buffer, so the handler never allocates.
struct Line {
    buf: [u8; 160],
    len: usize,
}

impl Line {
    fn new() -> Line {
        Line { buf: [0; 160], len: 0 }
    }

    fn push(&mut self, s: &[u8]) {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s[..n]);
        self.len += n;
    }

    fn hex(&mut self, v: u64, min_digits: usize) {
        let mut digits = [0u8; 16];
        let mut n = 0;
        let mut v = v;
        while v != 0 || n < min_digits.max(1) {
            digits[15 - n] = b"0123456789ABCDEF"[(v & 0xF) as usize];
            v >>= 4;
            n += 1;
        }
        self.push(b"0x");
        self.push(&digits[16 - n..]);
    }

    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

/// The message the handler prints: the broker prints the same for a
/// fault in the exit record.
pub fn fault_line_text(sig: i32, rip: u64, addr: u64) -> String {
    String::from_utf8_lossy(fault_line(sig, rip, addr).as_bytes()).into_owned()
}

/// The message the handler prints.
fn fault_line(sig: i32, rip: u64, addr: u64) -> Line {
    let (status, name) = status_for(sig);
    let mut l = Line::new();
    l.push(b"minwine: unhandled ");
    l.push(name.as_bytes());
    l.push(b" at rip=");
    l.hex(rip, 1);
    l.push(b", fault address ");
    l.hex(addr, 1);
    l.push(b"; exiting with ");
    l.hex(status as u64, 8);
    l.push(b"\n");
    l
}

extern "C" fn on_fault(sig: i32, info: *mut core::ffi::c_void, ctx: *mut core::ffi::c_void) {
    let addr_p = info.cast::<u8>().wrapping_add(SIGINFO_ADDR).cast::<u64>();
    // SAFETY: the kernel passes a valid `siginfo_t` to an SA_SIGINFO handler,
    // and `si_addr` is at this offset for the fault signals.
    let addr = unsafe { addr_p.read_unaligned() };
    let rip_p = ctx.cast::<u8>().wrapping_add(UCONTEXT_RIP).cast::<u64>();
    // SAFETY: the kernel passes a valid `ucontext_t` to an SA_SIGINFO
    // handler; the saved RIP is at this offset in glibc's layout.
    let rip = unsafe { rip_p.read_unaligned() };
    let record = EXIT_RECORD.load(Ordering::Acquire);
    if record != 0 {
        crate::ring::record_fault(record, sig as u32, status_for(sig).0, rip, addr);
        // SAFETY: _exit(2) is async-signal-safe and does not return.
        unsafe { _exit(status_for(sig).0 as i32) }
    }
    let line = fault_line(sig, rip, addr);
    let bytes = line.as_bytes();
    // SAFETY: `bytes` is a valid buffer of `bytes.len()` bytes; write(2) is
    // async-signal-safe. A short or failed write is ignored: we exit anyway.
    unsafe { write(2, bytes.as_ptr(), bytes.len()) };
    // SAFETY: _exit(2) is async-signal-safe and does not return.
    unsafe { _exit(status_for(sig).0 as i32) }
}

/// The alternate signal stack of the current thread. Dropping it disables
/// the alternate stack before unmapping it.
#[derive(Debug)]
pub struct AltStack {
    /// Unmapped when this value drops, after `drop` has disabled it.
    _stack: HostStack,
}

impl Drop for AltStack {
    fn drop(&mut self) {
        let ss = StackT { sp: core::ptr::null_mut(), flags: SS_DISABLE, size: 0 };
        // SAFETY: `ss` is a valid `stack_t`; disabling the alternate stack
        // has no other effect. The mapping is unmapped only afterwards.
        unsafe { sigaltstack(&ss, core::ptr::null_mut()) };
    }
}

/// Give the current thread an alternate signal stack and install the fault
/// handlers for the process. Keep the returned [`AltStack`] alive while
/// guest code runs on this thread.
pub fn install_fault_handlers() -> io::Result<AltStack> {
    let stack = HostStack::new(ALT_STACK_SIZE)?;
    let ss = StackT { sp: stack.limit() as *mut _, flags: 0, size: (stack.top() - stack.limit()) as usize };
    // SAFETY: `ss` describes `stack`, a writable mapping owned by the
    // returned `AltStack`, which disables the alternate stack before the
    // mapping goes away.
    let r = unsafe { sigaltstack(&ss, core::ptr::null_mut()) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    let alt = AltStack { _stack: stack };
    let handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void) = on_fault;
    let act = SigAction { handler: handler as usize, mask: [0; 16], flags: SA_SIGINFO | SA_ONSTACK, restorer: 0 };
    for sig in [SIGSEGV, SIGBUS, SIGILL, SIGFPE] {
        // SAFETY: `act` is a valid `struct sigaction` whose handler is an
        // async-signal-safe `extern "C"` function with the SA_SIGINFO
        // signature.
        let r = unsafe { sigaction(sig, &act, core::ptr::null_mut()) };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(alt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses() {
        assert_eq!(status_for(SIGSEGV).0, 0xC000_0005);
        assert_eq!(status_for(SIGBUS).0, 0xC000_0005);
        assert_eq!(status_for(SIGILL).0, 0xC000_001D);
        assert_eq!(status_for(SIGFPE).0, 0xC000_0094);
    }

    #[test]
    fn fault_line_format() {
        let l = fault_line(SIGSEGV, 0x1_4000_1000, 0);
        assert_eq!(
            std::str::from_utf8(l.as_bytes()).unwrap(),
            "minwine: unhandled SIGSEGV at rip=0x140001000, fault address 0x0; exiting with 0xC0000005\n"
        );
        let l = fault_line(SIGFPE, u64::MAX, u64::MAX);
        assert_eq!(
            std::str::from_utf8(l.as_bytes()).unwrap(),
            "minwine: unhandled SIGFPE at rip=0xFFFFFFFFFFFFFFFF, fault address 0xFFFFFFFFFFFFFFFF; \
             exiting with 0xC0000094\n"
        );
    }
}
