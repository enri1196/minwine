//! Host signals become guest exceptions (M7, D76), replacing the M2
//! stopgap (D38) for faults in guest code.
//!
//! SIGSEGV, SIGBUS, SIGILL, SIGFPE and SIGTRAP run [`on_fault`] on the
//! thread's alternate signal stack, with `SA_NODEFER`. A fault is the
//! guest's when the thread is armed with ntdll's `KiUserExceptionDispatcher`
//! ([`arm`]), runs guest code (not host Rust code, D75), its RIP lies in
//! the guest range (or is an instruction fetch below it: a guest call
//! through a NULL pointer, `guest_rip`), and it is not already delivering
//! one. Then the handler writes the exception frame on the guest stack
//! (`CONTEXT`, `EXCEPTION_RECORD`, machine frame:
//! `nt_types::abi::ExceptionFrame`, D698) and returns through
//! `sigreturn` to the dispatcher with RSP at the frame. Guest handlers
//! never run on the alternate stack.
//!
//! The one host-code exception is a guarded guest-copy fault (D92), recovered
//! before arming/parking checks. Nested SEH delivery is still always fatal.
//! Everything else is fatal, with the exception's code as the exit status:
//! a fault in host code, a fault while delivering (a bad guest stack), a
//! fault in the thread's guard page (stack overflow), `__fastfail`, and any
//! fault on a thread that is not armed. The handler then writes the
//! diagnostic to stderr and selects the optional terminal-status record
//! (D94). Publication and diagnostics are best effort.
//!
//! A thread asked to park (D72) that faults outside a guarded copy parks instead.
//!
//! The handler is async-signal-safe: no allocation and no locks; it reads
//! thread-locals, writes memory, and calls only `write(2)`, `_exit(2)`,
//! `tcsetattr(3)` (a console's armed terminal state, D652) and, for a
//! division fault, `arch_prctl(2)` (the GS base).
//!
//! `SIGWINCH` ([`watch_window_size`], D652 item 4) only signals an eventfd:
//! the console's watcher thread does the rest. So do `SIGINT` and `SIGHUP`
//! in a process attached to a console ([`watch_control`], D654 item 3),
//! which also note which came in an atomic.

use std::cell::Cell;
use std::io;
use std::marker::PhantomData;

use core::mem::{offset_of, size_of};

use nt_types::NtStatus;
use nt_types::abi::{Context, ExceptionFrame, ExceptionRecord, MachineFrame, Plain, XmmSaveArea32};
use nt_types::layout::{GUEST_END, GUEST_START};

use crate::mm::HostStack;

const SIGILL: i32 = 4;
const SIGTRAP: i32 = 5;
const SIGBUS: i32 = 7;
/// `si_code` of a `SIGBUS` for a page with no backing data.
const BUS_ADRERR: i32 = 2;
const SIGFPE: i32 = 8;
const SIGSEGV: i32 = 11;
const SA_SIGINFO: i32 = 0x4;
const SA_ONSTACK: i32 = 0x0800_0000;
const SA_NODEFER: i32 = 0x4000_0000;
const SS_DISABLE: i32 = 2;

pub const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
pub const STATUS_ILLEGAL_INSTRUCTION: u32 = 0xC000_001D;
pub const STATUS_INTEGER_DIVIDE_BY_ZERO: u32 = 0xC000_0094;

/// Size of the alternate signal stack.
pub const ALT_STACK_SIZE: u64 = 64 * 1024;

/// `siginfo_t` (x86-64): `si_code` and, for the fault signals, `si_addr`.
const SIGINFO_CODE: usize = 8;
const SIGINFO_ADDR: usize = 16;
/// `SI_KERNEL`: a general-protection fault, or `int3`.
const SI_KERNEL: i32 = 0x80;
/// `FPE_INTDIV`: `#DE`, raised by `div` and `idiv`.
const FPE_INTDIV: i32 = 1;
const TRAP_TRACE: i32 = 2;
const TRAP_HWBKPT: i32 = 4;

/// `ucontext_t` (x86-64, the kernel's and glibc's layout): `uc_mcontext`
/// starts with the general registers, in `REG_*` order, then the pointer
/// to the FXSAVE image.
const UC_GREGS: usize = 40;
const UC_FPSTATE: usize = UC_GREGS + 23 * 8;
/// `REG_*` indices.
mod reg {
    pub const R8: usize = 0;
    pub const R9: usize = 1;
    pub const R10: usize = 2;
    pub const R11: usize = 3;
    pub const R12: usize = 4;
    pub const R13: usize = 5;
    pub const R14: usize = 6;
    pub const R15: usize = 7;
    pub const RDI: usize = 8;
    pub const RSI: usize = 9;
    pub const RBP: usize = 10;
    pub const RBX: usize = 11;
    pub const RDX: usize = 12;
    pub const RAX: usize = 13;
    pub const RCX: usize = 14;
    pub const RSP: usize = 15;
    pub const RIP: usize = 16;
    pub const EFL: usize = 17;
    pub const ERR: usize = 19;
    pub const TRAPNO: usize = 20;
    pub const COUNT: usize = 23;
}
/// The general registers in encoding order (ModRM, SIB, REX; also the
/// `CONTEXT`'s order): RAX, RCX, RDX, RBX, RSP, RBP, RSI, RDI, R8 to R15.
const GPR: [usize; 16] = [
    reg::RAX,
    reg::RCX,
    reg::RDX,
    reg::RBX,
    reg::RSP,
    reg::RBP,
    reg::RSI,
    reg::RDI,
    reg::R8,
    reg::R9,
    reg::R10,
    reg::R11,
    reg::R12,
    reg::R13,
    reg::R14,
    reg::R15,
];
/// The page-fault vector, and the error code's write and instruction-fetch
/// bits.
const TRAP_PAGE_FAULT: u64 = 14;
const PF_WRITE: u64 = 0x2;
const PF_INSTR: u64 = 0x10;
/// The FXSAVE image's software area (`struct _fpx_sw_bytes`): its magic
/// says an XSAVE header follows the 512 bytes, whose first field is
/// `xstate_bv`.
const FP_SW_MAGIC: usize = 464;
const FP_XSTATE_MAGIC1: u32 = 0x4650_5853;
const XSAVE_XSTATE_BV: usize = 512;
/// The FXSAVE image (`XMM_SAVE_AREA32`'s layout).
const FXSAVE_SIZE: usize = size_of::<XmmSaveArea32>();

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
    fn write(fd: i32, buf: *const core::ffi::c_void, n: usize) -> isize;
    fn _exit(code: i32) -> !;
}

/// The first fault of a delivery, reported if delivering it faults.
#[derive(Clone, Copy, Debug)]
struct First {
    sig: i32,
    code: u32,
    rip: u64,
    addr: u64,
}

thread_local! {
    /// `KiUserExceptionDispatcher` (0: the thread is not armed).
    static DISPATCHER: Cell<u64> = const { Cell::new(0) };
    /// The guest stack's guard page, `[lo, hi)`.
    static GUARD: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    /// Set while the handler writes an exception frame.
    static DELIVERING: Cell<Option<First>> = const { Cell::new(None) };
    /// The thread owns a live alternate stack and all handlers are installed.
    static COPY_READY: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn copy_ready() -> bool {
    COPY_READY.with(Cell::get)
}

/// The current thread delivers faults in guest code to the guest. Dropping
/// it disarms the thread.
#[derive(Debug)]
pub struct Armed {
    _not_send: PhantomData<*const ()>,
}

/// Arm the current thread: guest faults resume at `dispatcher` (ntdll's
/// `KiUserExceptionDispatcher`); a fault in `[guard_lo, guard_hi)`, the
/// guest stack's guard page, is a stack overflow.
pub fn arm(dispatcher: u64, guard_lo: u64, guard_hi: u64) -> Armed {
    GUARD.with(|g| g.set((guard_lo, guard_hi)));
    DISPATCHER.with(|d| d.set(dispatcher));
    Armed { _not_send: PhantomData }
}

impl Drop for Armed {
    fn drop(&mut self) {
        DISPATCHER.with(|d| d.set(0));
        GUARD.with(|g| g.set((0, 0)));
    }
}

/// The exit status and a name for a fault signal on the fatal path when
/// nothing more is known (D38).
pub fn status_for(sig: i32) -> (u32, &'static str) {
    match sig {
        SIGSEGV => (STATUS_ACCESS_VIOLATION, "SIGSEGV"),
        SIGBUS => (STATUS_ACCESS_VIOLATION, "SIGBUS"),
        SIGILL => (STATUS_ILLEGAL_INSTRUCTION, "SIGILL"),
        SIGFPE => (STATUS_INTEGER_DIVIDE_BY_ZERO, "SIGFPE"),
        SIGTRAP => (NtStatus::BREAKPOINT.to_raw(), "SIGTRAP"),
        _ => (STATUS_ACCESS_VIOLATION, "signal"),
    }
}

/// A fixed-size line buffer, so the handler never allocates.
struct Line {
    buf: [u8; 224],
    len: usize,
}

impl Line {
    fn new() -> Line {
        Line { buf: [0; 224], len: 0 }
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

fn fault_line(sig: i32, code: u32, rip: u64, addr: u64, reason: &[u8]) -> Line {
    let mut l = Line::new();
    l.push(b"minwine: unhandled ");
    l.push(status_for(sig).1.as_bytes());
    l.push(b" at rip=");
    l.hex(rip, 1);
    l.push(b", fault address ");
    l.hex(addr, 1);
    if !reason.is_empty() {
        l.push(b" (");
        l.push(reason);
        l.push(b")");
    }
    l.push(b"; exiting with ");
    l.hex(code as u64, 8);
    l.push(b"\n");
    l
}

/// End the process with `code`, reporting the fault (async-signal-safe).
fn fatal(sig: i32, code: u32, rip: u64, addr: u64, reason: &[u8]) -> ! {
    // A console's terminal state goes back first (D652 item 1).
    crate::tty::restore_armed();
    let selected = crate::terminal::select(crate::terminal::Kind::Fault, code);
    let line = fault_line(sig, code, rip, addr, reason);
    let bytes = line.as_bytes();
    if !crate::terminal::diagnostic(bytes) {
        // SAFETY: `bytes` remains live and write is async-signal-safe.
        unsafe { write(2, bytes.as_ptr().cast(), bytes.len()) };
    }
    // SAFETY: _exit(2) is async-signal-safe and does not return.
    unsafe { _exit(selected as i32) }
}

/// What a fault becomes in the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Exception {
    code: u32,
    /// `ExceptionAddress`, and the `CONTEXT`'s RIP.
    address: u64,
    params: [u64; 3],
    nparams: u32,
    /// Clear the trap flag in the `CONTEXT` (single step).
    clear_tf: bool,
}

/// Does the instruction at `rip` need privilege (a general-protection
/// fault that Windows reports as `STATUS_PRIVILEGED_INSTRUCTION`)? `fetch`
/// reads one instruction byte.
fn is_privileged(rip: u64, mut fetch: impl FnMut(u64) -> u8) -> bool {
    // At most 14 prefix bytes: an instruction is at most 15 bytes long.
    let mut at = rip;
    let mut op = fetch(at);
    for _ in 0..14 {
        match op {
            0x26 | 0x2E | 0x36 | 0x3E | 0x64 | 0x65 | 0x66 | 0x67 | 0xF0 | 0xF2 | 0xF3 | 0x40..=0x4F => {
                at = at.wrapping_add(1);
                op = fetch(at);
            }
            _ => break,
        }
    }
    match op {
        // ins, outs, in, out, hlt, cli, sti.
        0x6C..=0x6F | 0xE4..=0xE7 | 0xEC..=0xEF | 0xF4 | 0xFA | 0xFB => true,
        0x0F => matches!(fetch(at.wrapping_add(1)), 0x00 | 0x01 | 0x06..=0x09 | 0x20..=0x23 | 0x30 | 0x32 | 0x35),
        _ => false,
    }
}

/// Is the instruction at `rip` `int 0x29` (`__fastfail`)?
fn is_fast_fail(rip: u64, mut fetch: impl FnMut(u64) -> u8) -> bool {
    fetch(rip) == 0xCD && fetch(rip.wrapping_add(1)) == 0x29
}

/// The next instruction byte at `*at`, or `None` at `end`.
fn next_byte(fetch: &mut impl FnMut(u64) -> u8, at: &mut u64, end: u64) -> Option<u8> {
    if *at == end {
        return None;
    }
    let b = fetch(*at);
    *at = at.wrapping_add(1);
    Some(b)
}

/// The divisor of the `div` or `idiv` (`F6 /6 /7`, `F7 /6 /7`) at RIP,
/// zero-extended from its operand size: a register, or memory in the guest
/// range. `None` when the instruction is something else or the operand is
/// out of reach (FS, GS without a base, outside the guest range). `fetch`
/// reads instruction bytes and the memory operand; `gs` is the GS base.
fn divisor(g: &[u64; reg::COUNT], gs: Option<u64>, mut fetch: impl FnMut(u64) -> u8) -> Option<u64> {
    let rip = g[reg::RIP];
    // An instruction is at most 15 bytes long.
    let end = rip.wrapping_add(15);
    let mut at = rip;
    let (mut op16, mut addr32, mut seg, mut rex) = (false, false, 0u8, 0u8);
    let op = loop {
        let b = next_byte(&mut fetch, &mut at, end)?;
        match b {
            0x40..=0x4F => {
                rex = b;
                continue;
            }
            0x66 => op16 = true,
            0x67 => addr32 = true,
            0x64 | 0x65 => seg = b,
            // ES, CS, SS and DS overrides are ignored in 64-bit mode.
            0x26 | 0x2E | 0x36 | 0x3E | 0xF0 | 0xF2 | 0xF3 => {}
            _ => break b,
        }
        // A REX prefix counts only right before the opcode.
        rex = 0;
    };
    let (rex_w, rex_x, rex_b) = (rex & 8 != 0, (rex & 2) << 2, (rex & 1) << 3);
    let size: u64 = match op {
        0xF6 => 1,
        0xF7 if rex_w => 8,
        0xF7 if op16 => 2,
        0xF7 => 4,
        _ => return None,
    };
    let modrm = next_byte(&mut fetch, &mut at, end)?;
    // The reg field is the opcode extension (REX.R does not apply): /6 div,
    // /7 idiv.
    if (modrm >> 3) & 7 < 6 {
        return None;
    }
    let (md, rm) = (modrm >> 6, modrm & 7);
    let value = if md == 3 {
        let r = usize::from(rm | rex_b);
        if size == 1 && rex == 0 && r >= 4 {
            // AH, CH, DH, BH; with any REX, SPL, BPL, SIL, DIL.
            g[GPR[r - 4]] >> 8
        } else {
            g[GPR[r]]
        }
    } else {
        let mut ea = 0u64;
        let mut disp_size = [0, 1, 4][usize::from(md)];
        let mut rip_relative = false;
        if rm == 4 {
            let sib = next_byte(&mut fetch, &mut at, end)?;
            let (scale, index, base) = (sib >> 6, (sib >> 3) & 7 | rex_x, sib & 7);
            if index != 4 {
                ea = g[GPR[usize::from(index)]] << scale;
            }
            if base == 5 && md == 0 {
                disp_size = 4;
            } else {
                ea = ea.wrapping_add(g[GPR[usize::from(base | rex_b)]]);
            }
        } else if rm == 5 && md == 0 {
            rip_relative = true;
            disp_size = 4;
        } else {
            ea = g[GPR[usize::from(rm | rex_b)]];
        }
        let mut disp = 0u64;
        for i in 0..disp_size {
            disp |= u64::from(next_byte(&mut fetch, &mut at, end)?) << (8 * i);
        }
        let disp = match disp_size {
            1 => disp as u8 as i8 as u64,
            4 => disp as u32 as i32 as u64,
            _ => 0,
        };
        ea = ea.wrapping_add(disp);
        if rip_relative {
            // No immediate follows, so `at` is the next instruction.
            ea = ea.wrapping_add(at);
        }
        if addr32 {
            ea &= 0xFFFF_FFFF;
        }
        match seg {
            0x64 => return None,
            0x65 => ea = ea.wrapping_add(gs?),
            _ => {}
        }
        if ea < GUEST_START || ea.checked_add(size)? > GUEST_END {
            return None;
        }
        (0..size).fold(0, |v, i| v | u64::from(fetch(ea + i)) << (8 * i))
    };
    Some(value & (u64::MAX >> (64 - 8 * size)))
}

/// The exception for a fault, or `None` for `__fastfail`, which no handler
/// may see. `fetch` reads instruction bytes (only for a general-protection
/// fault) and a `div`'s memory divisor; `gs` is the GS base (only needed
/// for `#DE`).
fn classify(
    sig: i32,
    si_code: i32,
    addr: u64,
    g: &[u64; reg::COUNT],
    gs: Option<u64>,
    fetch: impl FnMut(u64) -> u8,
) -> Option<Exception> {
    let rip = g[reg::RIP];
    let mut e = Exception { code: 0, address: rip, params: [0; 3], nparams: 0, clear_tf: false };
    match sig {
        SIGSEGV | SIGBUS if si_code == SI_KERNEL => {
            let mut fetch = fetch;
            if is_fast_fail(rip, &mut fetch) {
                return None;
            }
            if is_privileged(rip, &mut fetch) {
                e.code = NtStatus::PRIVILEGED_INSTRUCTION.to_raw();
            } else {
                e.code = STATUS_ACCESS_VIOLATION;
                e.params = [0, u64::MAX, 0];
                e.nparams = 2;
            }
        }
        SIGSEGV | SIGBUS => {
            let err = if g[reg::TRAPNO] == TRAP_PAGE_FAULT { g[reg::ERR] } else { 0 };
            let kind = if err & PF_INSTR != 0 {
                8
            } else if err & PF_WRITE != 0 {
                1
            } else {
                0
            };
            if sig == SIGBUS && si_code == BUS_ADRERR {
                // A mapped page the file no longer backs (truncated
                // outside minwine) or a memfd out of space: an I/O error in
                // a view (D170).
                e.code = NtStatus::IN_PAGE_ERROR.to_raw();
                e.params = [kind, addr, NtStatus::IO_DEVICE_ERROR.to_raw() as u64];
                e.nparams = 3;
            } else {
                e.code = STATUS_ACCESS_VIOLATION;
                e.params = [kind, addr, 0];
                e.nparams = 2;
            }
        }
        SIGILL => e.code = STATUS_ILLEGAL_INSTRUCTION,
        SIGFPE => {
            e.code = match si_code {
                // `#DE` is a zero divisor or a quotient too large for the
                // destination (`INT_MIN / -1`), which Linux does not tell
                // apart: the divisor does (D85).
                FPE_INTDIV => match divisor(g, gs, fetch) {
                    Some(d) if d != 0 => NtStatus::INTEGER_OVERFLOW,
                    _ => NtStatus::INTEGER_DIVIDE_BY_ZERO,
                },
                2 => NtStatus::INTEGER_OVERFLOW,
                3 => NtStatus::FLOAT_DIVIDE_BY_ZERO,
                4 => NtStatus::FLOAT_OVERFLOW,
                5 => NtStatus::FLOAT_UNDERFLOW,
                6 => NtStatus::FLOAT_INEXACT_RESULT,
                7 => NtStatus::FLOAT_INVALID_OPERATION,
                8 => NtStatus::ARRAY_BOUNDS_EXCEEDED,
                _ => NtStatus::INTEGER_DIVIDE_BY_ZERO,
            }
            .to_raw();
        }
        SIGTRAP if si_code == TRAP_TRACE || si_code == TRAP_HWBKPT => {
            e.code = NtStatus::SINGLE_STEP.to_raw();
            e.clear_tf = true;
        }
        _ => {
            // int3 (SI_KERNEL) and other breakpoints: Windows reports the
            // instruction's address, not the one after it.
            e.code = NtStatus::BREAKPOINT.to_raw();
            e.address = rip.wrapping_sub(1);
            e.nparams = 1;
        }
    }
    Some(e)
}

fn put16(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// The exception frame (D76, D698, `docs/abi.md`) for `e`, given the
/// faulting registers and the FXSAVE image, if any. Every byte no field
/// below sets is zero: the frame is written whole.
fn build_frame(e: &Exception, g: &[u64; reg::COUNT], fx: Option<&[u8; FXSAVE_SIZE]>) -> ExceptionFrame {
    let mut c = Context {
        context_flags: Context::ALL,
        seg_cs: Context::USER_CS,
        seg_ds: Context::USER_SS,
        seg_es: Context::USER_SS,
        seg_fs: 0x53,
        seg_gs: Context::USER_SS,
        seg_ss: Context::USER_SS,
        ..Context::default()
    };
    let mut eflags = g[reg::EFL] as u32;
    if e.clear_tf {
        eflags &= !Context::EFLAGS_TF;
    }
    c.eflags = eflags;
    // The general registers in Win64 order, which is the encoding's.
    for (n, r) in GPR.into_iter().enumerate() {
        c.set_reg(n, g[r]);
    }
    c.rip = e.address;
    match fx.and_then(|fx| XmmSaveArea32::read_from(fx)) {
        Some(save) => {
            // What the guest sees of the FXSAVE image: Windows'
            // `XMM_SAVE_AREA32` keeps the rest (Linux's software area)
            // reserved.
            c.flt_save = XmmSaveArea32 { reserved4: [0; 96], ..save };
            c.mx_csr = save.mx_csr;
        }
        None => {
            c.mx_csr = Context::DEFAULT_MXCSR;
            c.flt_save.control_word = Context::DEFAULT_FPU_CW;
            c.flt_save.mx_csr = Context::DEFAULT_MXCSR;
        }
    }

    let mut record = ExceptionRecord {
        exception_code: e.code,
        exception_address: e.address,
        number_parameters: e.nparams,
        ..ExceptionRecord::default()
    };
    record.exception_information[..3].copy_from_slice(&e.params);

    let machine_frame = MachineFrame {
        rip: e.address,
        seg_cs: Context::USER_CS as u64,
        eflags: eflags as u64,
        rsp: g[reg::RSP],
        seg_ss: Context::USER_SS as u64,
    };
    ExceptionFrame { context: c, record, machine_frame, ..ExceptionFrame::default() }
}

/// Is a fault at `rip` the guest's by where it happened? RIP in the guest
/// range (D76, D85 item 4), or an instruction fetch from below it: guest
/// code that called or jumped through a NULL or small pointer, as a
/// delay-load thunk does with a NULL resolution (M9 Task 41, native run r1
/// of m9_delayload_probe: `exc:0xc0000005`). Host code never runs there,
/// so such a fetch is never the runtime's; Windows raises an access
/// violation (an execute access) at that address.
fn guest_rip(sig: i32, rip: u64, addr: u64) -> bool {
    (GUEST_START..GUEST_END).contains(&rip) || sig == SIGSEGV && rip == addr && rip < GUEST_START
}

/// Where the frame goes below `rsp`: 16-byte aligned, inside the guest
/// range.
fn frame_address(rsp: u64) -> Option<u64> {
    let at = rsp.checked_sub(size_of::<ExceptionFrame>() as u64)? & !15;
    (at >= GUEST_START && rsp <= GUEST_END).then_some(at)
}

/// Read a `u64` at `p + off`.
fn read64(p: *const u8, off: usize) -> u64 {
    // SAFETY: callers pass the kernel's `siginfo_t` or `ucontext_t`, or the
    // FXSAVE image it points to, with an offset inside it.
    unsafe { p.wrapping_add(off).cast::<u64>().read_unaligned() }
}

/// Linux has no distinct si_code for an SSE denormal-operand exception.
/// Decode unmasked pending exceptions from the saved MXCSR, in architectural
/// priority order. Masked sticky flags must not change the delivered status.
fn simd_exception(mxcsr: u32) -> Option<NtStatus> {
    let pending = mxcsr & !(mxcsr >> 7) & 0x3f;
    [
        (0, NtStatus::FLOAT_INVALID_OPERATION),
        (2, NtStatus::FLOAT_DIVIDE_BY_ZERO),
        (1, NtStatus::FLOAT_DENORMAL_OPERAND),
        (3, NtStatus::FLOAT_OVERFLOW),
        (4, NtStatus::FLOAT_UNDERFLOW),
        (5, NtStatus::FLOAT_INEXACT_RESULT),
    ]
    .into_iter()
    .find_map(|(bit, status)| (pending & (1 << bit) != 0).then_some(status))
}

extern "C" fn on_fault(sig: i32, info: *mut core::ffi::c_void, uc: *mut core::ffi::c_void) {
    let info = info.cast::<u8>().cast_const();
    let uc = uc.cast::<u8>();
    let si_code = read64(info, SIGINFO_CODE) as i32;
    let addr = read64(info, SIGINFO_ADDR);
    let mut g = [0u64; reg::COUNT];
    for (i, r) in g.iter_mut().enumerate() {
        *r = read64(uc, UC_GREGS + 8 * i);
    }
    let rip = g[reg::RIP];

    if let Some(first) = DELIVERING.with(Cell::get) {
        fatal(first.sig, first.code, first.rip, first.addr, b"nested fault");
    }
    if let Some(recovery) = crate::guest_copy::recovery(sig, si_code, addr, rip, g[reg::RDI], g[reg::RSI], g[reg::RCX])
    {
        // SAFETY: the kernel supplied the writable register array; only RIP
        // changes. Sigreturn resumes the assembly recovery/return, so the
        // caller can clear active TLS and release locks before parking.
        unsafe { uc.wrapping_add(UC_GREGS + 8 * reg::RIP).cast::<u64>().write_unaligned(recovery) };
        return;
    }
    if crate::park::park_requested() {
        crate::park::park_now();
    }
    let (code, _) = status_for(sig);
    let dispatcher = DISPATCHER.with(Cell::get);
    if dispatcher == 0 {
        fatal(sig, code, rip, addr, b"");
    }
    if crate::park::in_host() || !guest_rip(sig, rip, addr) {
        fatal(sig, code, rip, addr, b"in host code");
    }
    if si_code <= 0 {
        // Sent with kill(2) or tgkill(2), not raised by an instruction.
        fatal(sig, code, rip, addr, b"not a fault");
    }
    let (guard_lo, guard_hi) = GUARD.with(Cell::get);
    let overflow = NtStatus::STACK_OVERFLOW.to_raw();
    if (sig == SIGSEGV || sig == SIGBUS) && (guard_lo..guard_hi).contains(&addr) {
        fatal(sig, overflow, rip, addr, b"stack overflow");
    }

    // From here a fault (reading the instruction, writing the frame) is a
    // nested one.
    DELIVERING.with(|d| d.set(Some(First { sig, code, rip, addr })));
    let fetch = |at: u64| {
        // SAFETY: the faulting instruction was fetched from `at`, or its
        // memory operand read from it (a guest address); if it is no longer
        // readable, the fault is a nested one and fatal.
        unsafe { (at as *const u8).read_volatile() }
    };
    let gs = if sig == SIGFPE && si_code == FPE_INTDIV { crate::thread::gs_base().ok() } else { None };
    let Some(mut e) = classify(sig, si_code, addr, &g, gs, fetch) else {
        fatal(sig, NtStatus::STACK_BUFFER_OVERRUN.to_raw(), rip, addr, b"fast fail");
    };
    let fpstate = read64(uc, UC_FPSTATE) as *mut u8;
    let fx = if fpstate.is_null() {
        None
    } else {
        // SAFETY: a non-null fpstate is the kernel's 512-byte FXSAVE image
        // in this live signal frame, as also used to build the guest CONTEXT.
        Some(unsafe { &*fpstate.cast::<[u8; FXSAVE_SIZE]>() })
    };
    if sig == SIGFPE
        && g[reg::TRAPNO] == 19
        && let Some(fx) = fx
    {
        let at = offset_of!(XmmSaveArea32, mx_csr);
        let mxcsr = u32::from_le_bytes(fx[at..at + 4].try_into().expect("FXSAVE MXCSR field"));
        if let Some(status) = simd_exception(mxcsr) {
            e.code = status.to_raw();
        }
    }
    DELIVERING.with(|d| d.set(Some(First { sig, code: e.code, rip, addr })));
    let rsp = g[reg::RSP];
    let Some(at) = frame_address(rsp) else {
        fatal(sig, e.code, rip, addr, b"bad stack");
    };
    if at < guard_hi && rsp > guard_lo {
        fatal(sig, overflow, rip, addr, b"stack overflow");
    }
    let mut frame = [0u8; size_of::<ExceptionFrame>()];
    build_frame(&e, &g, fx).write_to(&mut frame);
    // SAFETY: `at..at + SIZE` lies in the guest range, below the guest RSP
    // and above the guard page; if it is not writable, the fault is a nested
    // one and fatal. No host data lives there.
    unsafe { core::ptr::copy_nonoverlapping(frame.as_ptr(), at as *mut u8, frame.len()) };

    // Resume in the dispatcher, with a clean floating-point environment.
    let gregs = uc.wrapping_add(UC_GREGS).cast::<u64>();
    let set = |r: usize, v: u64| {
        // SAFETY: `gregs` is the kernel's register array in the
        // `ucontext_t`, which `sigreturn` restores; `r < COUNT`.
        unsafe { gregs.wrapping_add(r).write_unaligned(v) }
    };
    set(reg::RIP, dispatcher);
    set(reg::RSP, at);
    set(reg::EFL, g[reg::EFL] & !u64::from(Context::EFLAGS_TF | Context::EFLAGS_DF));
    if !fpstate.is_null() {
        // SAFETY: the FXSAVE image is writable kernel signal-frame memory
        // that `sigreturn` restores from.
        let fx = unsafe { &mut *fpstate.cast::<[u8; FXSAVE_SIZE]>() };
        put16(fx, offset_of!(XmmSaveArea32, control_word), Context::DEFAULT_FPU_CW);
        put32(fx, offset_of!(XmmSaveArea32, mx_csr), Context::DEFAULT_MXCSR);
        if read64(fpstate, FP_SW_MAGIC) as u32 == FP_XSTATE_MAGIC1 {
            // An XSAVE header follows: make XRSTOR load the x87 and SSE
            // state just written rather than their init state.
            let bv = fpstate.wrapping_add(XSAVE_XSTATE_BV).cast::<u64>();
            let v = read64(fpstate, XSAVE_XSTATE_BV) | 3;
            // SAFETY: the magic says the XSAVE header follows the 512
            // bytes, in the same signal frame.
            unsafe { bv.write_unaligned(v) };
        }
    }
    DELIVERING.with(|d| d.set(None));
}

/// The alternate signal stack of the current thread. Dropping it disables
/// the alternate stack before unmapping it.
#[derive(Debug)]
pub struct AltStack {
    /// Unmapped when this value drops, after `drop` has disabled it.
    _stack: HostStack,
    _not_send: PhantomData<*const ()>,
}

impl Drop for AltStack {
    fn drop(&mut self) {
        COPY_READY.with(|s| s.set(false));
        let ss = StackT { sp: core::ptr::null_mut(), flags: SS_DISABLE, size: 0 };
        // SAFETY: `ss` is a valid `stack_t`; disabling the alternate stack
        // has no other effect. The mapping is unmapped only afterwards.
        unsafe { sigaltstack(&ss, core::ptr::null_mut()) };
    }
}

/// Give the current thread an alternate signal stack and install the fault
/// handlers for the process. Keep the returned [`AltStack`] alive while
/// guest code or guarded guest-memory copies run on this thread. The guard
/// cannot be transferred to another thread, and nested installations fail.
pub fn install_fault_handlers() -> io::Result<AltStack> {
    if copy_ready() {
        return Err(io::Error::other("this thread already has fault handlers and an alternate stack"));
    }
    crate::guest_copy::prepare();
    DISPATCHER.with(|s| {
        let _ = s.get();
    });
    GUARD.with(|s| {
        let _ = s.get();
    });
    DELIVERING.with(|s| {
        let _ = s.get();
    });
    let stack = HostStack::new(ALT_STACK_SIZE)?;
    let ss = StackT { sp: stack.limit() as *mut _, flags: 0, size: (stack.top() - stack.limit()) as usize };
    // SAFETY: `ss` describes `stack`, a writable mapping owned by the
    // returned `AltStack`, which disables the alternate stack before the
    // mapping goes away.
    let r = unsafe { sigaltstack(&ss, core::ptr::null_mut()) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    let alt = AltStack { _stack: stack, _not_send: PhantomData };
    let handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void) = on_fault;
    let act = SigAction {
        handler: handler as usize,
        mask: [0; 16],
        flags: SA_SIGINFO | SA_ONSTACK | SA_NODEFER,
        restorer: 0,
    };
    for sig in [SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGTRAP] {
        // SAFETY: `act` is a valid `struct sigaction` whose handler is an
        // async-signal-safe `extern "C"` function with the SA_SIGINFO
        // signature.
        let r = unsafe { sigaction(sig, &act, core::ptr::null_mut()) };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    COPY_READY.with(|s| s.set(true));
    Ok(alt)
}

/// The eventfd `SIGWINCH` signals (-1: none).
static WINCH_FD: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);
const SIGWINCH: i32 = 28;
const SA_RESTART: i32 = 0x1000_0000;

unsafe extern "C" {
    fn __errno_location() -> *mut i32;
}

extern "C" fn on_winch(_sig: i32, _info: *mut core::ffi::c_void, _ctx: *mut core::ffi::c_void) {
    let fd = WINCH_FD.load(core::sync::atomic::Ordering::Acquire);
    if fd < 0 {
        return;
    }
    // SAFETY: __errno_location returns this thread's errno, always valid.
    let errno_at = unsafe { __errno_location() };
    // SAFETY: errno is this thread's; it is put back after the write, so
    // the interrupted code never sees the handler's.
    let errno = unsafe { *errno_at };
    let one = 1u64.to_ne_bytes();
    // SAFETY: write(2) is async-signal-safe; `one` is live.
    unsafe { write(fd, one.as_ptr().cast(), one.len()) };
    // SAFETY: as above.
    unsafe { *errno_at = errno };
}

/// A console attached to a terminal hears of its resizes (D651 item 7,
/// D652 item 4): `SIGWINCH` signals the eventfd `fd` (duplicated here and
/// kept), which the console's watcher waits on. The handler only writes
/// it (async-signal-safe), on the alternate stack where the thread has
/// one, and restarts what it interrupts. A second call replaces the
/// eventfd.
pub fn watch_window_size(fd: std::os::fd::BorrowedFd<'_>) -> io::Result<()> {
    use std::os::fd::IntoRawFd;
    let raw = fd.try_clone_to_owned()?.into_raw_fd();
    // A replaced eventfd stays open: a handler running now may still write
    // to it (only tests replace it).
    WINCH_FD.store(raw, core::sync::atomic::Ordering::Release);
    let handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void) = on_winch;
    let act = SigAction {
        handler: handler as usize,
        mask: [0; 16],
        flags: SA_SIGINFO | SA_ONSTACK | SA_RESTART,
        restorer: 0,
    };
    // SAFETY: `act` is a valid `struct sigaction` whose handler is an
    // async-signal-safe `extern "C"` function with the SA_SIGINFO signature.
    if unsafe { sigaction(SIGWINCH, &act, core::ptr::null_mut()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The eventfd `SIGINT` and `SIGHUP` signal (-1: none), and which of them
/// came since [`take_control_signals`] last looked (D654 item 3).
static CONTROL_FD: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);
static CONTROL_PENDING: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;

extern "C" fn on_control(sig: i32, _info: *mut core::ffi::c_void, _ctx: *mut core::ffi::c_void) {
    let bit = if sig == SIGINT { 1 } else { 2 };
    // A lock-free atomic: async-signal-safe.
    CONTROL_PENDING.fetch_or(bit, core::sync::atomic::Ordering::AcqRel);
    let fd = CONTROL_FD.load(core::sync::atomic::Ordering::Acquire);
    if fd < 0 {
        return;
    }
    // SAFETY: __errno_location returns this thread's errno, always valid.
    let errno_at = unsafe { __errno_location() };
    // SAFETY: errno is this thread's; it is put back after the write.
    let errno = unsafe { *errno_at };
    let one = 1u64.to_ne_bytes();
    // SAFETY: write(2) is async-signal-safe; `one` is live.
    unsafe { write(fd, one.as_ptr().cast(), one.len()) };
    // SAFETY: as above.
    unsafe { *errno_at = errno };
}

/// The control signals a process attached to a console caught (D654 item
/// 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControlSignals {
    /// `SIGINT`: the terminal's Ctrl-C while `ISIG` is on, or a `kill`.
    pub interrupt: bool,
    /// `SIGHUP`: the terminal hung up.
    pub hangup: bool,
}

/// A process attached to a console catches `SIGINT` and `SIGHUP` (D654
/// item 3): the handler only notes which came and signals the eventfd
/// `fd` (duplicated here and kept), which the console's watcher waits on;
/// the watcher raises the control event. Async-signal-safe: an atomic and
/// `write(2)`. Restarts what it interrupts. A process without a console
/// never calls this and keeps the default actions (a `SIGINT` death is
/// `STATUS_CONTROL_C_EXIT` to its parent, D280). A child starts with the
/// default actions (`CLONE_CLEAR_SIGHANDLER`) and installs its own when it
/// attaches. A second call replaces the eventfd.
pub fn watch_control(fd: std::os::fd::BorrowedFd<'_>) -> io::Result<()> {
    use std::os::fd::IntoRawFd;
    let raw = fd.try_clone_to_owned()?.into_raw_fd();
    // A replaced eventfd stays open: a handler running now may still write
    // to it (only tests replace it).
    CONTROL_FD.store(raw, core::sync::atomic::Ordering::Release);
    let handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void) = on_control;
    let act = SigAction {
        handler: handler as usize,
        mask: [0; 16],
        flags: SA_SIGINFO | SA_ONSTACK | SA_RESTART,
        restorer: 0,
    };
    for sig in [SIGINT, SIGHUP] {
        // SAFETY: `act` is a valid `struct sigaction` whose handler is an
        // async-signal-safe `extern "C"` function with the SA_SIGINFO
        // signature.
        if unsafe { sigaction(sig, &act, core::ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Which control signals came since the last look (and forget them).
pub fn take_control_signals() -> ControlSignals {
    let v = CONTROL_PENDING.swap(0, core::sync::atomic::Ordering::AcqRel);
    ControlSignals { interrupt: v & 1 != 0, hangup: v & 2 != 0 }
}

#[cfg(test)]
pub(crate) mod tests;
