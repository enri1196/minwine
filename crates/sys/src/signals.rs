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
//! A hit of one of the thread's hardware breakpoints (D1656) is a SIGTRAP too,
//! and the guest's in guest code only: what minwine's own code does with a
//! watched address is the kernel's doing to the program, which Windows does not
//! report. [`breakpoint_hit`] tells the two apart; the second is never fatal.
//!
//! SIGSYS is a guest's raw `syscall` (D953): a thread that ran
//! [`dispatch_raw_syscalls`] has Syscall User Dispatch on for every address
//! below the host range, and [`on_sigsys`] resumes it in ntdll's
//! `minwine_raw_syscall`, writing no guest memory.
//!
//! The handler is async-signal-safe: no allocation and no locks; it reads
//! thread-locals, writes memory, and calls only `write(2)` (through
//! `rustix`), `_exit(2)`, `tcsetattr(3)` (a console's armed terminal state,
//! D652) and, for a division fault, `arch_prctl(2)` (the GS base). Signal
//! dispositions, the alternate stack and `_exit` are glibc's (`sigaction`,
//! `sigaltstack`, `_exit` through `libc`): `rustix` leaves them to the C
//! library (D724).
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
use nt_types::abi::{
    Context, Context32, ExceptionFrame, ExceptionRecord, ExceptionRecord32, MachineFrame, Plain, XmmSaveArea32,
};
use nt_types::layout::{GUEST_END, GUEST_START};

use crate::debug_registers::{DR6, DebugRegisters, SINGLE_STEP, TRAP_PERF, TRAP_PERF_FLAG_ASYNC};
use crate::mm::HostStack;

pub(crate) mod frame;

const SIGILL: i32 = libc::SIGILL;
const SIGTRAP: i32 = libc::SIGTRAP;
const SIGBUS: i32 = libc::SIGBUS;
/// `si_code` of a `SIGBUS` for a page with no backing data.
const BUS_ADRERR: i32 = 2;
const SIGFPE: i32 = libc::SIGFPE;
const SIGSEGV: i32 = libc::SIGSEGV;
const SIGSYS: i32 = libc::SIGSYS;

pub const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
pub const STATUS_ILLEGAL_INSTRUCTION: u32 = 0xC000_001D;
pub const STATUS_INTEGER_DIVIDE_BY_ZERO: u32 = 0xC000_0094;

/// Size of the alternate signal stack.
pub const ALT_STACK_SIZE: u64 = 64 * 1024;

/// `SI_KERNEL`: a general-protection fault, or `int3`.
const SI_KERNEL: i32 = 0x80;
/// `FPE_INTDIV`: `#DE`, raised by `div` and `idiv`.
const FPE_INTDIV: i32 = 1;
const TRAP_TRACE: i32 = 2;
const TRAP_HWBKPT: i32 = 4;

/// `ucontext_t` (x86-64): the kernel's `struct ucontext` and glibc's (the
/// `libc` crate's) agree up to `uc_sigmask`. `uc_mcontext` starts with the
/// general registers, in `REG_*` order, then the pointer to the FXSAVE
/// image. Before: the registers at 40 and the pointer at 40 + 23 * 8.
const _: () = {
    assert!(offset_of!(libc::ucontext_t, uc_mcontext.gregs) == 40);
    assert!(offset_of!(libc::ucontext_t, uc_mcontext.fpregs) == 40 + reg::COUNT * 8);
    // `siginfo_t`: `si_code` at 8 and `si_addr` at 16, in 128 bytes.
    assert!(offset_of!(libc::siginfo_t, si_code) == 8);
    assert!(size_of::<libc::siginfo_t>() == 128);
};
/// `REG_*` indices (the `libc` crate's).
mod reg {
    pub const R8: usize = libc::REG_R8 as usize;
    pub const R9: usize = libc::REG_R9 as usize;
    pub const R10: usize = libc::REG_R10 as usize;
    pub const R11: usize = libc::REG_R11 as usize;
    pub const R12: usize = libc::REG_R12 as usize;
    pub const R13: usize = libc::REG_R13 as usize;
    pub const R14: usize = libc::REG_R14 as usize;
    pub const R15: usize = libc::REG_R15 as usize;
    pub const RDI: usize = libc::REG_RDI as usize;
    pub const RSI: usize = libc::REG_RSI as usize;
    pub const RBP: usize = libc::REG_RBP as usize;
    pub const RBX: usize = libc::REG_RBX as usize;
    pub const RDX: usize = libc::REG_RDX as usize;
    pub const RAX: usize = libc::REG_RAX as usize;
    pub const RCX: usize = libc::REG_RCX as usize;
    pub const RSP: usize = libc::REG_RSP as usize;
    pub const RIP: usize = libc::REG_RIP as usize;
    pub const EFL: usize = libc::REG_EFL as usize;
    pub const ERR: usize = libc::REG_ERR as usize;
    pub const TRAPNO: usize = libc::REG_TRAPNO as usize;
    /// CS (bits 0 to 15), GS, FS and SS: CS 0x23 is 32-bit code (D1125).
    pub const CSGSFS: usize = libc::REG_CSGSFS as usize;
    /// `NGREG`: `uc_mcontext.gregs`' length (`on_fault` reads the array as
    /// `[greg_t; COUNT]`, so a different length fails the build).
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
/// `xfeatures` (XSTATE_BV).
const FP_XSTATE_MAGIC1: u32 = 0x4650_5853;
/// The FXSAVE image (`XMM_SAVE_AREA32`'s layout, glibc's `_libc_fpstate`).
const FXSAVE_SIZE: usize = size_of::<XmmSaveArea32>();
const _: () = assert!(size_of::<libc::_libc_fpstate>() == FXSAVE_SIZE);

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// The kernel's `struct _fpx_sw_bytes` (`asm/sigcontext.h`): the FXSAVE
    /// image's last 48 bytes in a signal frame, which the CPU leaves to
    /// software and glibc's `_libc_fpstate` keeps private. Read by address
    /// only, at the offsets this struct supplies.
    #[allow(dead_code)]
    #[repr(C)]
    struct FpxSwBytes {
        magic1: u32 = 0,
        extended_size: u32 = 4,
        xfeatures: u64 = 8,
        xstate_size: u32 = 16,
        padding: [u32; 7] = 20,
    }
}

nt_types::abi_struct! {
    #[layout(size = 520)]
    /// The kernel's `struct _xstate` (`asm/sigcontext.h`) when the software
    /// area's magic says it is one, up to the XSAVE header's first field:
    /// the FXSAVE image, then `xstate_hdr.xfeatures`. Before: the magic at
    /// 464 and the header at 512. Reached by address only.
    #[allow(dead_code)]
    #[repr(C)]
    struct XStateHead {
        fpstate: libc::_libc_fpstate = 0,
        xfeatures: u64 = 512,
    }
}

nt_types::abi_struct! {
    #[layout(size = 128)]
    /// The kernel's `siginfo_t` of a perf event's SIGTRAP
    /// (`asm-generic/siginfo.h`), whose fields the `libc` crate lacks.
    #[allow(dead_code)]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PerfInfo {
        head: [u64; 2] = 0,
        /// What the event watches.
        addr: u64 = 16,
        /// Its `sig_data`: the slot.
        data: u64 = 24,
        kind: u32 = 32,
        flags: u32 = 36,
        rest: [u64; 11] = 40,
    }
}

/// Where the software area starts: the FXSAVE image's last bytes.
const FP_SW_BYTES: usize = size_of::<libc::_libc_fpstate>() - size_of::<FpxSwBytes>();
const _: () = assert!(FP_SW_BYTES == 464);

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
    /// The host-extension call this thread runs, if any ([`in_host_call`]).
    static HOST_CALL: Cell<Option<(&'static str, &'static str)>> = const { Cell::new(None) };
    /// Set while the thread runs the fatal report ([`set_fatal_report`]).
    static REPORTING: Cell<bool> = const { Cell::new(false) };
}

/// The registers of a fault in guest code that ends the process (D843),
/// as [`set_fatal_report`]'s report gets them.
#[derive(Clone, Copy, Debug)]
pub struct FatalContext {
    /// RAX to R15 in the Win64 order (the `CONTEXT`'s): RAX, RCX, RDX,
    /// RBX, RSP, RBP, RSI, RDI, R8 to R15.
    pub gpr: [u64; 16],
    pub rip: u64,
    pub eflags: u64,
    /// The thread's GS base, its TEB (0 if unknown).
    pub teb: u64,
    /// 32-bit code faulted (CS 0x23, D1125).
    pub code32: bool,
}

/// The report of a fatal guest fault (D843).
static FATAL_REPORT: std::sync::OnceLock<fn(&FatalContext)> = std::sync::OnceLock::new();

/// Install `report`, which the fault handler calls once, after the fault's
/// own line, when a fault in guest code ends the process (`__fastfail`, a
/// stack overflow, a stack an exception frame does not fit on). It runs in
/// the handler, on the alternate signal stack: it must not allocate or
/// lock what the faulting thread may hold, reads guest memory only through
/// guarded copies (a fault in one is recovered as usual) and writes with
/// [`fatal_line`]. The first report installed stays.
pub fn set_fatal_report(report: fn(&FatalContext)) {
    let _ = FATAL_REPORT.set(report);
}

/// One more line of a fatal fault's report, written where the fault's own
/// line goes (async-signal-safe): `minwine: `, `text`, a newline.
pub fn fatal_line(text: &[u8]) {
    let mut l = Line::new();
    l.push(b"minwine: ");
    l.push(text);
    l.push(b"\n");
    write_diagnostic(l.as_bytes());
}

/// Write a fatal diagnostic: to the CLI's diagnostic fd when its reporting
/// is active, else with one raw write(2) to stderr. Async-signal-safe.
fn write_diagnostic(bytes: &[u8]) {
    if !crate::terminal::diagnostic(bytes) {
        let _ = rustix::io::write(rustix::stdio::stderr(), bytes);
    }
}

/// Run the fatal report (D843) for a guest fault with registers `g`, once
/// per thread.
fn report_guest_fault(g: &[u64; reg::COUNT]) {
    let Some(report) = FATAL_REPORT.get() else { return };
    if REPORTING.with(|r| r.replace(true)) {
        return;
    }
    // The delivery that failed, if any, is over: a fault in one of the
    // report's guarded reads is recovered, not a nested fault.
    DELIVERING.with(|d| d.set(None));
    let teb = crate::thread::gs_base().unwrap_or(0);
    let code32 = g[reg::CSGSFS] & 0xFFFF == u64::from(Context32::USER_CS);
    report(&FatalContext { gpr: GPR.map(|r| g[r]), rip: g[reg::RIP], eflags: g[reg::EFL], teb, code32 });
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
        SIGSYS => (NtStatus::INVALID_SYSTEM_SERVICE.to_raw(), "SIGSYS"),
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

/// The line written before [`fatal`]'s for a fault in host code during the
/// `vulkan-1.dll` command `name` (D761).
fn vulkan_line(name: &str) -> Line {
    let mut l = Line::new();
    l.push(b"minwine: fault in host code during vulkan-1.dll's ");
    l.push(name.as_bytes());
    l.push(b": the Vulkan driver was most likely given a bad pointer, which ends the process (D761)\n");
    l
}

/// The line naming the host-extension call a host fault happened in
/// (D761, D837): `owner`'s `name`, as [`in_host_call`] recorded them.
fn host_call_line(owner: &str, name: &str) -> Line {
    let mut l = Line::new();
    l.push(b"minwine: fault in host code during ");
    l.push(owner.as_bytes());
    l.push(b"'s ");
    l.push(name.as_bytes());
    l.push(b": the host library was most likely given a bad pointer, which ends the process (D761)\n");
    l
}

/// Runs `f`, a call into a host library on behalf of the guest (a host
/// extension's, D837), with `owner` (the guest DLL it serves) and `name`
/// (the function or method) recorded on the thread: a fault in host code
/// during it is reported with both before the process ends (D761).
pub fn in_host_call<R>(owner: &'static str, name: &'static str, f: impl FnOnce() -> R) -> R {
    let outer = HOST_CALL.with(|r| r.replace(Some((owner, name))));
    let result = f();
    HOST_CALL.with(|r| r.set(outer));
    result
}

/// What [`in_host_call`] records on this thread, if anything.
/// Async-signal-safe: a thread-local read.
pub fn host_call() -> Option<(&'static str, &'static str)> {
    HOST_CALL.with(Cell::get)
}

/// End the process with `code`, reporting the fault (async-signal-safe).
/// `guest` is the registers of a fault in guest code: the fatal report
/// (D843) follows the fault's line.
fn fatal(sig: i32, code: u32, rip: u64, addr: u64, reason: &[u8], guest: Option<&[u64; reg::COUNT]>) -> ! {
    // A console's terminal state goes back first (D652 item 1).
    crate::tty::restore_armed();
    let selected = crate::terminal::select(crate::terminal::Kind::Fault, code);
    write_diagnostic(fault_line(sig, code, rip, addr, reason).as_bytes());
    if let Some(g) = guest {
        report_guest_fault(g);
    }
    // SAFETY: _exit(2) is async-signal-safe and does not return.
    unsafe { libc::_exit(selected as i32) }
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
        // The trap flag goes whichever of the two raised it: they are one
        // vector, `#DB` [inferred: that Windows clears it for both].
        SIGTRAP if matches!(si_code, TRAP_TRACE | TRAP_HWBKPT | TRAP_PERF) => {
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

/// The exception frame (D76, D698, `docs/abi.md`) for `e`, given the
/// faulting registers, the FXSAVE image, if any, and the debug registers.
/// Every byte no field below sets is zero: the frame is written whole.
fn build_frame(e: &Exception, g: &[u64; reg::COUNT], fx: Option<&[u8; FXSAVE_SIZE]>, dr: [u64; 6]) -> ExceptionFrame {
    let mut c = context_of(g, fx);
    c.set_debug_registers(dr);
    if e.clear_tf {
        c.eflags &= !Context::EFLAGS_TF;
    }
    let eflags = c.eflags;
    c.rip = e.address;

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

/// The `CONTEXT` of code interrupted with registers `g` and the FXSAVE
/// image `fx`, if any. Every byte no field below sets is zero.
fn context_of(g: &[u64; reg::COUNT], fx: Option<&[u8; FXSAVE_SIZE]>) -> Context {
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
    c.eflags = g[reg::EFL] as u32;
    // The general registers in Win64 order, which is the encoding's.
    for (n, r) in GPR.into_iter().enumerate() {
        c.set_reg(n, g[r]);
    }
    c.rip = g[reg::RIP];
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
    c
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

/// The x86 exception frame (D1131): what the 32-bit
/// `KiUserExceptionDispatcher` finds at ESP. The pointers to the record and
/// the context, as its two stack arguments, then the `EXCEPTION_RECORD`
/// and the `CONTEXT` themselves.
const FRAME32_SIZE: usize = 8 + size_of::<ExceptionRecord32>() + size_of::<Context32>();

/// Where the x86 frame goes below `esp`: 16-byte aligned, inside the guest
/// range and below 4 GiB.
fn frame_address32(esp: u64) -> Option<u64> {
    let at = esp.checked_sub(FRAME32_SIZE as u64)? & !15;
    (at >= GUEST_START && esp <= u64::from(u32::MAX)).then_some(at)
}

/// The x86 exception frame for `e` at `at` (D1131), from the faulting
/// registers' low halves, the FXSAVE image, if any, and the debug registers.
fn build_frame32(
    e: &Exception,
    g: &[u64; reg::COUNT],
    fx: Option<&[u8; FXSAVE_SIZE]>,
    dr: [u64; 6],
    at: u32,
    out: &mut [u8],
) {
    // The same registers another thread is given of this one (D1190).
    let mut wide = context_of(g, fx).as_x86();
    wide.set_debug_registers(dr);
    let mut c = Context32::from_wide(&wide);
    c.eip = e.address as u32;
    if e.clear_tf {
        c.eflags &= !Context::EFLAGS_TF;
    }
    let mut record = ExceptionRecord32 {
        exception_code: e.code,
        exception_address: e.address as u32,
        number_parameters: e.nparams,
        ..ExceptionRecord32::default()
    };
    for (d, s) in record.exception_information.iter_mut().zip(e.params) {
        *d = s as u32;
    }
    let rec_at = at + 8;
    let ctx_at = rec_at + size_of::<ExceptionRecord32>() as u32;
    out[..4].copy_from_slice(&rec_at.to_le_bytes()); // byte-offset: EXCEPTION_POINTERS32's ExceptionRecord
    out[4..8].copy_from_slice(&ctx_at.to_le_bytes()); // byte-offset: EXCEPTION_POINTERS32's ContextRecord
    let rec_off = 8;
    let ctx_off = rec_off + size_of::<ExceptionRecord32>();
    record.write_to(&mut out[rec_off..ctx_off]);
    c.write_to(&mut out[ctx_off..]);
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

/// `Dr6` of the exception that a hardware breakpoint's signal at `rip` is to
/// the program (D1656). `None`: there is none to report. The thread ran the
/// host's code, the gate's assembly or ntdll's locks, or was writing an
/// exception's frame, and goes on.
fn breakpoint_hit(info: &PerfInfo, rip: u64, on_gate_page: bool) -> Option<u64> {
    let busy = info.flags & TRAP_PERF_FLAG_ASYNC != 0
        || DELIVERING.with(Cell::get).is_some()
        || DISPATCHER.with(Cell::get) == 0
        || crate::park::in_host();
    if busy || on_gate_page || !(GUEST_START..GUEST_END).contains(&rip) || crate::park::in_guest_lock() {
        return None;
    }
    crate::park::debug_registers()?.hit(info.data, info.addr)
}

/// The fault handler. The kernel hands it its signal frame's `siginfo_t`
/// and `ucontext_t`, and the FXSAVE image `uc_mcontext.fpregs` points to,
/// all written before the handler runs. It relies on that frame being this
/// thread's alone until `sigreturn` (a signal is delivered to one thread,
/// and nothing else knows the frame's address), so plain reads and writes
/// through the pointers race with nothing; it still forms no reference into
/// the frame: `siginfo_t` and the FXSAVE image are copied out, and the
/// registers and the image are read and written through raw pointers.
extern "C" fn on_fault(sig: i32, info: *mut core::ffi::c_void, uc: *mut core::ffi::c_void) {
    // SAFETY: `info` is the kernel's 128-byte `siginfo_t` for this signal
    // (SA_SIGINFO), readable and written before the handler ran; copied out.
    let info = unsafe { info.cast::<libc::siginfo_t>().read_unaligned() };
    let si_code = info.si_code;
    // SAFETY: a union read of the local copy: `si_addr` is the fault
    // signals' field, and any bits are a pointer value (for a signal sent
    // with kill(2), refused below, it is the sender's pid and uid).
    let addr = unsafe { info.si_addr() } as u64;
    let uc = uc.cast::<libc::ucontext_t>();
    // SAFETY: `uc` is the kernel's `ucontext_t` for this signal; the
    // projection stays inside its `uc_mcontext` and forms no reference.
    let gregs: *mut [libc::greg_t; reg::COUNT] = unsafe { &raw mut (*uc).uc_mcontext.gregs };
    // SAFETY: the kernel wrote the general registers before the handler ran.
    let g = unsafe { gregs.read_unaligned() }.map(|r| r as u64);
    let set = |r: usize, v: u64| {
        // SAFETY: `gregs` is the kernel's register array in the
        // `ucontext_t`, which `sigreturn` restores; `r < COUNT`.
        unsafe { gregs.cast::<u64>().wrapping_add(r).write_unaligned(v) }
    };
    let rip = g[reg::RIP];
    // The transition page's 64-bit half is the gate's, in the guest range
    // as it is (D1190).
    let on_gate_page = g[reg::CSGSFS] & 0xFFFF == u64::from(Context::USER_CS) && crate::wow64::on_page(rip);

    let mut dr6 = None;
    if sig == SIGTRAP && si_code == TRAP_PERF {
        // SAFETY: the same 128 bytes of the local copy, as the kernel laid
        // them out for this code; any bits are numbers.
        let info = unsafe { (&raw const info).cast::<PerfInfo>().read() };
        dr6 = breakpoint_hit(&info, rip, on_gate_page);
        // The kernel set RF where the thread is before the instruction, so
        // that it runs now.
        if dr6.is_none() {
            return;
        }
    }
    if let Some(first) = DELIVERING.with(Cell::get) {
        fatal(first.sig, first.code, first.rip, first.addr, b"nested fault", None);
    }
    if sig == SIGTRAP && si_code == TRAP_TRACE && (!(GUEST_START..GUEST_END).contains(&rip) || on_gate_page) {
        // The guest's trap flag in host code (D982): host code never sets
        // it, so the guest's single stepping reached host code. That is
        // never a host fault. The flag goes; a `call` into the gate resumes
        // in its stepped twin, whose return steps the guest again after the
        // call; anything else (a direct host call, a return into the host)
        // ends the guest's single stepping there.
        set(reg::EFL, g[reg::EFL] & !u64::from(Context::EFLAGS_TF));
        if rip == crate::gate::gate_entry_address() {
            set(reg::RIP, crate::gate::gate_entry_stepped_address());
        } else if let Some(stepped) = on_gate_page.then(|| crate::wow64::stepped_gate(rip)).flatten() {
            set(reg::RIP, stepped);
        } else if !STEP_DROPPED.swap(true, core::sync::atomic::Ordering::Relaxed) {
            write_diagnostic(
                b"minwine: a guest single step reached host code outside the gate; the step is dropped (D982)\n",
            );
        }
        return;
    }
    if let Some(recovery) = crate::guest_copy::recovery(sig, si_code, addr, rip, g[reg::RDI], g[reg::RSI], g[reg::RCX])
    {
        // Only RIP changes. Sigreturn resumes the assembly recovery/return,
        // so the caller can clear active TLS and release locks before
        // parking.
        set(reg::RIP, recovery);
        return;
    }
    if crate::park::park_requested() {
        crate::park::park_now();
    }
    let (code, _) = status_for(sig);
    let dispatcher = DISPATCHER.with(Cell::get);
    if dispatcher == 0 {
        fatal(sig, code, rip, addr, b"", None);
    }
    if crate::park::in_host() || !guest_rip(sig, rip, addr) {
        // Inside a Vulkan gate call this is, in all likelihood, a bad guest
        // pointer the driver was handed (D761): say which command first.
        // A direct call (D827) records its command in the TEB instead.
        if let Some(name) = crate::vulkan::running_command()
            .or_else(|| if crate::park::in_host() { None } else { crate::vulkan::direct_command() })
        {
            let line = vulkan_line(name);
            if !crate::terminal::diagnostic(line.as_bytes()) {
                // One raw write(2), as in `fatal`.
                let _ = rustix::io::write(rustix::stdio::stderr(), line.as_bytes());
            }
        }
        // Inside a host extension's call, the same for its function (D837).
        if let Some((owner, name)) = host_call() {
            let line = host_call_line(owner, name);
            if !crate::terminal::diagnostic(line.as_bytes()) {
                let _ = rustix::io::write(rustix::stdio::stderr(), line.as_bytes());
            }
        }
        fatal(sig, code, rip, addr, b"in host code", None);
    }
    if si_code <= 0 {
        // Sent with kill(2) or tgkill(2), not raised by an instruction.
        fatal(sig, code, rip, addr, b"not a fault", None);
    }
    let (guard_lo, guard_hi) = GUARD.with(Cell::get);
    let overflow = NtStatus::STACK_OVERFLOW.to_raw();
    if (sig == SIGSEGV || sig == SIGBUS) && (guard_lo..guard_hi).contains(&addr) {
        fatal(sig, overflow, rip, addr, b"stack overflow", Some(&g));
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
        fatal(sig, NtStatus::STACK_BUFFER_OVERRUN.to_raw(), rip, addr, b"fast fail", Some(&g));
    };
    // SAFETY: as for `gregs`.
    let fpregs = unsafe { &raw const (*uc).uc_mcontext.fpregs };
    // SAFETY: the kernel wrote the pointer before the handler ran.
    let fpstate = unsafe { fpregs.read_unaligned() }.cast::<u8>();
    let fx = if fpstate.is_null() {
        None
    } else {
        // SAFETY: a non-null fpstate is the kernel's 512-byte FXSAVE image
        // in this live signal frame; copied out to build the guest CONTEXT.
        Some(unsafe { fpstate.cast::<[u8; FXSAVE_SIZE]>().read_unaligned() })
    };
    if sig == SIGFPE
        && g[reg::TRAPNO] == 19
        && let Some(fx) = &fx
    {
        let at = offset_of!(XmmSaveArea32, mx_csr);
        let mxcsr = u32::from_le_bytes(fx[at..at + 4].try_into().expect("FXSAVE MXCSR field"));
        if let Some(status) = simd_exception(mxcsr) {
            e.code = status.to_raw();
        }
    }
    DELIVERING.with(|d| d.set(Some(First { sig, code: e.code, rip, addr })));
    let debug = crate::park::debug_registers();
    if sig == SIGTRAP && si_code == TRAP_TRACE {
        dr6 = Some(debug.map_or(SINGLE_STEP, DebugRegisters::stepped));
    }
    let mut dr = debug.map_or([0; 6], DebugRegisters::get);
    if let Some(dr6) = dr6 {
        dr[DR6] = dr6;
    }
    let rsp = g[reg::RSP];
    // 32-bit code (CS 0x23, D1125) gets the x86 frame (D1131).
    let code32 = g[reg::CSGSFS] & 0xFFFF == u64::from(Context32::USER_CS);
    let at = if code32 { frame_address32(rsp) } else { frame_address(rsp) };
    let Some(at) = at else {
        fatal(sig, e.code, rip, addr, b"bad stack", Some(&g));
    };
    if at < guard_hi && rsp > guard_lo {
        fatal(sig, overflow, rip, addr, b"stack overflow", Some(&g));
    }
    if code32 {
        let mut frame = [0u8; FRAME32_SIZE];
        build_frame32(&e, &g, fx.as_ref(), dr, at as u32, &mut frame);
        // SAFETY: as for the x64 frame below: `at..at + FRAME32_SIZE` lies
        // in the guest range below the guest ESP.
        unsafe { core::ptr::copy_nonoverlapping(frame.as_ptr(), at as *mut u8, frame.len()) };
    } else {
        let mut frame = [0u8; size_of::<ExceptionFrame>()];
        build_frame(&e, &g, fx.as_ref(), dr).write_to(&mut frame);
        // SAFETY: `at..at + SIZE` lies in the guest range, below the guest RSP
        // and above the guard page; if it is not writable, the fault is a nested
        // one and fatal. No host data lives there.
        unsafe { core::ptr::copy_nonoverlapping(frame.as_ptr(), at as *mut u8, frame.len()) };
    }

    // Resume in the dispatcher, with a clean floating-point environment.
    set(reg::RIP, dispatcher);
    set(reg::RSP, at);
    set(reg::EFL, g[reg::EFL] & !u64::from(Context::EFLAGS_TF | Context::EFLAGS_DF | Context::EFLAGS_RF));
    if !fpstate.is_null() {
        let cw = fpstate.wrapping_add(offset_of!(libc::_libc_fpstate, cwd)).cast::<u16>();
        // SAFETY: the FXSAVE image is writable kernel signal-frame memory
        // that `sigreturn` restores from.
        unsafe { cw.write_unaligned(Context::DEFAULT_FPU_CW) };
        let mxcsr = fpstate.wrapping_add(offset_of!(libc::_libc_fpstate, mxcsr)).cast::<u32>();
        // SAFETY: as for `cw`.
        unsafe { mxcsr.write_unaligned(Context::DEFAULT_MXCSR) };
        let magic = fpstate.wrapping_add(FP_SW_BYTES + offset_of!(FpxSwBytes, magic1)).cast::<u32>();
        // SAFETY: the software area is the image's last 48 bytes.
        if unsafe { magic.read_unaligned() } == FP_XSTATE_MAGIC1 {
            // An XSAVE header follows: make XRSTOR load the x87 and SSE
            // state just written rather than their init state.
            let bv = fpstate.wrapping_add(offset_of!(XStateHead, xfeatures)).cast::<u64>();
            // SAFETY: the magic says the XSAVE header follows the 512
            // bytes, in the same signal frame.
            let v = unsafe { bv.read_unaligned() } | 3;
            // SAFETY: as for the read.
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
        let ss = libc::stack_t { ss_sp: core::ptr::null_mut(), ss_flags: libc::SS_DISABLE, ss_size: 0 };
        // SAFETY: `ss` is a valid `stack_t`; disabling the alternate stack
        // has no other effect. The mapping is unmapped only afterwards.
        unsafe { libc::sigaltstack(&ss, core::ptr::null_mut()) };
    }
}

/// The park signal waits while the handler `act` installs runs (D1106): a
/// thread is stopped where the handler returns to, the guest's exception
/// dispatcher, never in the middle of writing a frame.
fn mask_park_signal(act: &mut libc::sigaction) {
    // SAFETY: `sa_mask` is a valid signal set (empty: all zero bytes), and
    // the signal number is in range; sigaddset only sets its bit.
    unsafe { libc::sigaddset(&mut act.sa_mask, crate::park::park_signal()) };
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
    let ss =
        libc::stack_t { ss_sp: stack.limit() as *mut _, ss_flags: 0, ss_size: (stack.top() - stack.limit()) as usize };
    // SAFETY: `ss` describes `stack`, a writable mapping owned by the
    // returned `AltStack`, which disables the alternate stack before the
    // mapping goes away.
    let r = unsafe { libc::sigaltstack(&ss, core::ptr::null_mut()) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    let alt = AltStack { _stack: stack, _not_send: PhantomData };
    let handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void) = on_fault;
    // SAFETY: all-zero bytes are a valid `struct sigaction`: no handler, an
    // empty mask, no flags, no restorer.
    let mut act: libc::sigaction = unsafe { std::mem::zeroed() };
    act.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_NODEFER;
    mask_park_signal(&mut act);
    for sig in [SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGTRAP] {
        // Behind the WoW64 prologue, which gives the handler the host's FS
        // base when 32-bit code was interrupted (D1125).
        act.sa_sigaction = crate::wow64::hook(sig, handler) as libc::sighandler_t;
        // SAFETY: `act` is a valid `struct sigaction` whose handler is the
        // WoW64 prologue in front of an async-signal-safe `extern "C"`
        // function with the SA_SIGINFO signature.
        let r = unsafe { libc::sigaction(sig, &act, core::ptr::null_mut()) };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    COPY_READY.with(|s| s.set(true));
    Ok(alt)
}

// ------------------------------------------------------------ raw syscalls

/// `prctl(PR_SET_SYSCALL_USER_DISPATCH, mode, offset, length, selector)`
/// and its modes (`linux/prctl.h`, Linux 5.11), and the `si_code` of the
/// SIGSYS it raises (`SYS_USER_DISPATCH`). The `libc` crate has them only
/// for Android.
const PR_SET_SYSCALL_USER_DISPATCH: i32 = 59;
const PR_SYS_DISPATCH_OFF: libc::c_ulong = 0;
const PR_SYS_DISPATCH_ON: libc::c_ulong = 1;
const SYS_USER_DISPATCH: i32 = 2;

/// The range whose `syscall` instructions always go to Linux: from the end
/// of the guest range to the top of a 57-bit address space. Every host
/// mapping lies there (the guest range is claimed below it, D26), so host
/// code, the C library's signal return included, is never trapped, and
/// no selector byte has to change at the gate (D953).
const HOST_SYSCALLS_START: u64 = GUEST_END;
const HOST_SYSCALLS_LEN: u64 = (1 << 57) - GUEST_END;

/// Where a guest's raw `syscall` resumes: ntdll's `minwine_raw_syscall`
/// (0: none). One ntdll serves every thread.
static RAW_SYSCALL_ENTRY: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Set once a guest single step that reached host code outside the gate has
/// been dropped and reported (D982).
static STEP_DROPPED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The SIGSYS handler's installation, once per process.
static SIGSYS_HANDLER: std::sync::OnceLock<Result<(), i32>> = std::sync::OnceLock::new();

/// Turn Syscall User Dispatch on or off for the calling thread.
fn set_syscall_dispatch(on: bool) -> io::Result<()> {
    let (mode, start, len) = if on {
        (PR_SYS_DISPATCH_ON, HOST_SYSCALLS_START as libc::c_ulong, HOST_SYSCALLS_LEN as libc::c_ulong)
    } else {
        (PR_SYS_DISPATCH_OFF, 0, 0)
    };
    // SAFETY: prctl(2) with integer arguments and no selector (NULL): it
    // changes how the kernel treats this thread's own `syscall`
    // instructions outside the host range, and reads or writes no memory.
    let r = unsafe { libc::prctl(PR_SET_SYSCALL_USER_DISPATCH, mode, start, len, 0 as libc::c_ulong) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Raw `syscall` instructions in guest code on this thread resume in the
/// guest (D953). Dropping it turns the dispatch off again.
#[derive(Debug)]
pub struct RawSyscalls {
    _not_send: PhantomData<*const ()>,
}

impl Drop for RawSyscalls {
    fn drop(&mut self) {
        let _ = set_syscall_dispatch(false);
    }
}

/// Dispatch this thread's raw `syscall` instructions in guest code (D953):
/// Syscall User Dispatch traps those outside the host range, and the
/// SIGSYS handler resumes the thread at `entry`, ntdll's
/// `minwine_raw_syscall`, as the CPU leaves a `syscall`: RCX the address
/// after the instruction, R11 the flags, RAX and the arguments as they
/// were. The handler writes no guest memory. Needs the thread's fault
/// handlers ([`install_fault_handlers`]) and Linux 5.11; an error leaves
/// raw syscalls going to Linux, as before.
pub fn dispatch_raw_syscalls(entry: u64) -> io::Result<RawSyscalls> {
    if !copy_ready() {
        return Err(io::Error::other("raw syscalls need the thread's fault handlers first"));
    }
    if !(GUEST_START..GUEST_END).contains(&entry) {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    let installed = SIGSYS_HANDLER.get_or_init(|| {
        let handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void) = on_sigsys;
        // SAFETY: all-zero bytes are a valid `struct sigaction`: no
        // handler, an empty mask, no flags, no restorer.
        let mut act: libc::sigaction = unsafe { std::mem::zeroed() };
        act.sa_sigaction = handler as libc::sighandler_t;
        act.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        mask_park_signal(&mut act);
        // SAFETY: `act` is a valid `struct sigaction` whose handler is an
        // async-signal-safe `extern "C"` function with the SA_SIGINFO
        // signature.
        let r = unsafe { libc::sigaction(SIGSYS, &act, core::ptr::null_mut()) };
        if r != 0 { Err(io::Error::last_os_error().raw_os_error().unwrap_or(libc::EINVAL)) } else { Ok(()) }
    });
    if let Err(e) = installed {
        return Err(io::Error::from_raw_os_error(*e));
    }
    RAW_SYSCALL_ENTRY.store(entry, core::sync::atomic::Ordering::Release);
    set_syscall_dispatch(true)?;
    Ok(RawSyscalls { _not_send: PhantomData })
}

/// Can this host dispatch raw syscalls (Syscall User Dispatch, Linux
/// 5.11)? Turned on and off again on a short-lived thread of its own, so
/// nothing is left behind (D226).
pub fn raw_syscall_dispatch_probe() -> io::Result<()> {
    std::thread::spawn(|| set_syscall_dispatch(true).and_then(|()| set_syscall_dispatch(false)))
        .join()
        .map_err(|_| io::Error::other("the probe thread panicked"))?
}

/// The SIGSYS handler (D953). A guest's raw `syscall` (Syscall User
/// Dispatch's `si_code`, RIP in the guest range, a thread that runs guest
/// code) resumes at ntdll's entry with RCX and R11 set as the CPU sets them
/// for a `syscall`; the kernel has put the number back in RAX. Anything
/// else ends the process, as a fault in host code does. Async-signal-safe:
/// it reads an atomic and the signal frame and writes the frame's
/// registers only.
extern "C" fn on_sigsys(sig: i32, info: *mut core::ffi::c_void, uc: *mut core::ffi::c_void) {
    // SAFETY: `info` is the kernel's 128-byte `siginfo_t` for this signal
    // (SA_SIGINFO), readable and written before the handler ran; copied out.
    let si_code = unsafe { info.cast::<libc::siginfo_t>().read_unaligned() }.si_code;
    let uc = uc.cast::<libc::ucontext_t>();
    // SAFETY: `uc` is the kernel's `ucontext_t` for this signal; the
    // projection stays inside its `uc_mcontext` and forms no reference.
    let gregs: *mut [libc::greg_t; reg::COUNT] = unsafe { &raw mut (*uc).uc_mcontext.gregs };
    // SAFETY: the kernel wrote the general registers before the handler ran.
    let g = unsafe { gregs.read_unaligned() }.map(|r| r as u64);
    let set = |r: usize, v: u64| {
        // SAFETY: `gregs` is the kernel's register array in the
        // `ucontext_t`, which `sigreturn` restores; `r < COUNT`.
        unsafe { gregs.cast::<u64>().wrapping_add(r).write_unaligned(v) }
    };
    let rip = g[reg::RIP];
    let entry = RAW_SYSCALL_ENTRY.load(core::sync::atomic::Ordering::Acquire);
    let reason: &[u8] = if si_code != SYS_USER_DISPATCH {
        b"not a raw syscall"
    } else if entry == 0 {
        b"raw syscall with no entry"
    } else if crate::park::in_host() || !(GUEST_START..GUEST_END).contains(&rip) {
        b"raw syscall in host code"
    } else {
        b""
    };
    if !reason.is_empty() {
        fatal(sig, status_for(sig).0, rip, rip, reason, None);
    }
    set(reg::RCX, rip);
    set(reg::R11, g[reg::EFL]);
    // The `syscall` masked TF, as Linux's flag mask does on entry: the
    // entry runs without it, R11 keeps it, and the entry's return sets it
    // again so that the step lands after the `syscall` (D982).
    set(reg::EFL, g[reg::EFL] & !u64::from(Context::EFLAGS_TF));
    set(reg::RIP, entry);
}

/// The eventfd `SIGWINCH` signals (-1: none).
static WINCH_FD: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);
const SIGWINCH: i32 = libc::SIGWINCH;

/// Signal the eventfd `fd` from a handler: one `write(2)` through `rustix`,
/// async-signal-safe. `rustix` makes the system call itself and never
/// touches `errno`, so the interrupted code's `errno` stays as it was.
fn signal_eventfd(fd: i32) {
    // SAFETY: `fd` is an eventfd this process duplicated and never closes
    // (a replaced one stays open).
    let fd = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) };
    let _ = rustix::io::write(fd, &1u64.to_ne_bytes());
}

/// Install `handler` for `sigs`, on the alternate stack where the thread
/// has one, restarting what it interrupts.
fn install_restarting(
    sigs: &[i32],
    handler: extern "C" fn(i32, *mut core::ffi::c_void, *mut core::ffi::c_void),
) -> io::Result<()> {
    // SAFETY: all-zero bytes are a valid `struct sigaction`: no handler, an
    // empty mask, no flags, no restorer.
    let mut act: libc::sigaction = unsafe { std::mem::zeroed() };
    act.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESTART;
    for &sig in sigs {
        // Behind the WoW64 prologue (D1125).
        act.sa_sigaction = crate::wow64::hook(sig, handler) as libc::sighandler_t;
        // SAFETY: `act` is a valid `struct sigaction` whose handler is the
        // WoW64 prologue in front of an async-signal-safe `extern "C"`
        // function with the SA_SIGINFO signature.
        if unsafe { libc::sigaction(sig, &act, core::ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

extern "C" fn on_winch(_sig: i32, _info: *mut core::ffi::c_void, _ctx: *mut core::ffi::c_void) {
    let fd = WINCH_FD.load(core::sync::atomic::Ordering::Acquire);
    if fd < 0 {
        return;
    }
    signal_eventfd(fd);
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
    install_restarting(&[SIGWINCH], on_winch)
}

/// The eventfd `SIGINT` and `SIGHUP` signal (-1: none), and which of them
/// came since [`take_control_signals`] last looked (D654 item 3).
static CONTROL_FD: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(-1);
static CONTROL_PENDING: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
const SIGHUP: i32 = libc::SIGHUP;
const SIGINT: i32 = libc::SIGINT;

extern "C" fn on_control(sig: i32, _info: *mut core::ffi::c_void, _ctx: *mut core::ffi::c_void) {
    let bit = if sig == SIGINT { 1 } else { 2 };
    // A lock-free atomic: async-signal-safe.
    CONTROL_PENDING.fetch_or(bit, core::sync::atomic::Ordering::AcqRel);
    let fd = CONTROL_FD.load(core::sync::atomic::Ordering::Acquire);
    if fd < 0 {
        return;
    }
    signal_eventfd(fd);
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
    install_restarting(&[SIGINT, SIGHUP], on_control)
}

/// Which control signals came since the last look (and forget them).
pub fn take_control_signals() -> ControlSignals {
    let v = CONTROL_PENDING.swap(0, core::sync::atomic::Ordering::AcqRel);
    ControlSignals { interrupt: v & 1 != 0, hangup: v & 2 != 0 }
}

#[cfg(test)]
pub(crate) mod tests;
