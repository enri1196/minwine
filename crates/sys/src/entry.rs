//! Entering guest code: a Win64 call on the guest stack (plan §5 M2).

use core::sync::atomic::{AtomicU64, Ordering};
use std::fmt;

use nt_types::abi::Context;
use nt_types::layout::HOST_CALL_FRAME;

use crate::mm;
use crate::park::{self, Leave, Place};

// SysV bridge returns two independent words: full RAX and an exit kind in
// RDX. The entry-frame slot and gate stack nest as before (D230).
// Frame layout is asserted below. All stack arguments are copied below the
// live guest frame; shadow space and the pre-call RSP remain 16-byte aligned.
//
// The guest finds no host address in the call (D1642): the registers that no
// argument is in are zero, and the return address is
//
// - 0 for a thread's start ([`START`]), as nothing calls the code there;
// - ntdll's for any other call: `minwine_call_from_host`, which
//   `minwine_guest_caller` holds, is entered with its frame made and the
//   function in RAX, calls it, and leaves through the gate page to
//   `minwine_entry_return`. A zero is where its caller's address would be.
//
// Without an ntdll (this crate's tests) `minwine_guest_caller` is 0, and the
// code returns to `minwine_entry_return` itself.
core::arch::global_asm!(
    ".section .tbss,\"awT\",@nobits",
    ".p2align 3",
    ".globl minwine_entry_frame",
    ".hidden minwine_entry_frame",
    ".type minwine_entry_frame,@object",
    ".size minwine_entry_frame,8",
    "minwine_entry_frame:",
    ".zero 8",
    ".bss",
    ".p2align 3",
    ".globl minwine_guest_caller",
    ".hidden minwine_guest_caller",
    ".type minwine_guest_caller,@object",
    ".size minwine_guest_caller,8",
    "minwine_guest_caller:",
    ".zero 8",
    ".text",
    ".p2align 4",
    ".globl minwine_call_entry",
    ".hidden minwine_call_entry",
    ".type minwine_call_entry,@function",
    "minwine_call_entry:",
    ".cfi_startproc",
    "push rbp",
    ".cfi_def_cfa_offset 16",
    ".cfi_offset rbp, -16",
    "mov rbp, rsp",
    ".cfi_def_cfa_register rbp",
    "push rbx",
    ".cfi_offset rbx, -24",
    "push r12",
    ".cfi_offset r12, -32",
    "push r13",
    ".cfi_offset r13, -40",
    "push r14",
    ".cfi_offset r14, -48",
    "push r15",
    ".cfi_offset r15, -56",
    "mov rax, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "push qword ptr fs:[rax]",
    "mov r10, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
    "push qword ptr fs:[r10]",
    "mov qword ptr fs:[rax], rsp",
    "test ecx, {rearm}",
    "jz 3f",
    "lea r11, [rsp - 64]",
    "and r11, -16",
    "mov qword ptr fs:[r10], r11",
    "3:",
    "mov rax, rdi",
    "mov r10, rdx",
    "mov rsp, rsi",
    "mov r11, qword ptr [rip + minwine_guest_caller]",
    "test r11, r11",
    "jz 4f",
    "test ecx, {start}",
    "jz 4f",
    "sub rsp, 32",
    "push 0",
    "mov r11, rax",
    "xor eax, eax",
    "jmp 6f",
    "4:",
    "sub rsp, {frame}",
    "mov qword ptr [rsp + {frame} - 8], 0",
    "mov ecx, 4",
    "5:",
    "cmp rcx, [r10 + 160]",
    "jae 9f",
    "mov rdx, [r10 + rcx*8]",
    "mov [rsp + rcx*8], rdx",
    "inc rcx",
    "jmp 5b",
    "9:",
    "test r11, r11",
    "jnz 6f",
    "lea r11, [rip + minwine_entry_return]",
    "push r11",
    "mov r11, rax",
    // R11 is where to go, RAX the function to call there.
    "6:",
    "movq xmm0, [r10 + 128]",
    "movq xmm1, [r10 + 136]",
    "movq xmm2, [r10 + 144]",
    "movq xmm3, [r10 + 152]",
    "mov rcx, [r10]",
    "mov rdx, [r10 + 8]",
    "mov r8, [r10 + 16]",
    "mov r9, [r10 + 24]",
    "xor r10d, r10d",
    "xor ebx, ebx",
    "xor ebp, ebp",
    "xor esi, esi",
    "xor edi, edi",
    "xor r12d, r12d",
    "xor r13d, r13d",
    "xor r14d, r14d",
    "xor r15d, r15d",
    "xorps xmm4, xmm4",
    "xorps xmm5, xmm5",
    "xorps xmm6, xmm6",
    "xorps xmm7, xmm7",
    "xorps xmm8, xmm8",
    "xorps xmm9, xmm9",
    "xorps xmm10, xmm10",
    "xorps xmm11, xmm11",
    "xorps xmm12, xmm12",
    "xorps xmm13, xmm13",
    "xorps xmm14, xmm14",
    "xorps xmm15, xmm15",
    "jmp r11",
    // The function returned RAX. Only the entry-frame slot knows the host
    // stack.
    ".globl minwine_entry_return",
    ".hidden minwine_entry_return",
    "minwine_entry_return:",
    "mov rcx, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "mov rsp, qword ptr fs:[rcx]",
    "xor edx, edx",
    ".globl minwine_entry_epilogue",
    ".hidden minwine_entry_epilogue",
    "minwine_entry_epilogue:",
    ".cfi_def_cfa rsp, 72",
    // The guest may have left AC or NT set (`crate::gate::FOREIGN_FLAGS`).
    "pushfq",
    ".cfi_adjust_cfa_offset 8",
    "test dword ptr [rsp], {foreign}",
    "jnz 7f",
    "8:",
    "add rsp, 8",
    ".cfi_adjust_cfa_offset -8",
    "mov rcx, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
    "pop r10",
    ".cfi_adjust_cfa_offset -8",
    "mov qword ptr fs:[rcx], r10",
    "mov rcx, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "pop r10",
    ".cfi_adjust_cfa_offset -8",
    "mov qword ptr fs:[rcx], r10",
    "pop r15",
    ".cfi_adjust_cfa_offset -8",
    "pop r14",
    ".cfi_adjust_cfa_offset -8",
    "pop r13",
    ".cfi_adjust_cfa_offset -8",
    "pop r12",
    ".cfi_adjust_cfa_offset -8",
    "pop rbx",
    ".cfi_adjust_cfa_offset -8",
    "pop rbp",
    ".cfi_adjust_cfa_offset -8",
    "ret",
    ".cfi_def_cfa rsp, 80",
    "7:",
    "push 2",
    "popfq",
    "jmp 8b",
    ".cfi_endproc",
    ".size minwine_call_entry, .-minwine_call_entry",
    ".p2align 4",
    ".globl minwine_exit_to_entry",
    ".hidden minwine_exit_to_entry",
    ".type minwine_exit_to_entry,@function",
    "minwine_exit_to_entry:",
    "mov rcx, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "mov rax, qword ptr fs:[rcx]",
    "test rax, rax",
    "jz 2f",
    "mov rsp, rax",
    "mov rdx, rdi",
    "shr rdx, 32",
    "and edx, 3",
    "mov eax, edi",
    "cld",
    "jmp minwine_entry_epilogue",
    "2:",
    "ud2",
    ".size minwine_exit_to_entry, .-minwine_exit_to_entry",
    foreign = const crate::gate::FOREIGN_FLAGS,
    rearm = const REARM,
    start = const START,
    frame = const HOST_CALL_FRAME,
);

/// `minwine_call_entry`'s flags: the gate is to be re-armed below the caller's
/// frame.
const REARM: u64 = 1;
/// `minwine_call_entry`'s flags: the code is a thread's first, which nothing
/// calls.
const START: u64 = 2;

unsafe extern "sysv64" {
    fn minwine_call_entry(entry: u64, stack_top: u64, frame: &Win64CallFrame, flags: u64) -> RawReturn;
    fn minwine_exit_to_entry();
    fn minwine_entry_return();
    static minwine_guest_caller: AtomicU64;
}

/// Make every call into guest code from now on through `caller`, ntdll's
/// `minwine_call_from_host` (D1642).
pub fn set_guest_caller(caller: u64) {
    // SAFETY: the assembly above defines the word, zeroed and aligned, and
    // nothing in Rust has it other than as this atomic.
    let word = unsafe { &minwine_guest_caller };
    word.store(caller, Ordering::Release);
}

/// Where `minwine_call_from_host` goes once the guest code has returned: the
/// second word of the gate page (D1642).
pub fn return_address() -> u64 {
    minwine_entry_return as *const () as usize as u64
}

/// Bounded scalar Win64 arguments. Aggregate/hidden result arguments are
/// explicit guest pointers; COM `this` occupies an ordinary argument slot.
#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Win64CallFrame {
    slots: [u64; 16],
    fp: [u64; 4],
    count: u64,
}

impl Win64CallFrame {
    pub fn new(args: &[u64]) -> Result<Self, EntryError> {
        if args.len() > 16 {
            return Err(EntryError::TooManyArguments(args.len()));
        }
        let mut frame = Self { slots: [0; 16], fp: [0; 4], count: args.len() as u64 };
        frame.slots[..args.len()].copy_from_slice(args);
        Ok(frame)
    }

    /// FP bits use the positional XMM lane and duplicated GPR/stack slot,
    /// which also supports Win64 varargs. The consumer declares f32/f64 bits.
    pub fn with_float(mut self, position: usize, bits: u64) -> Result<Self, EntryError> {
        if position >= self.count as usize {
            return Err(EntryError::BadArgument(position));
        }
        self.slots[position] = bits;
        if position < 4 {
            self.fp[position] = bits;
        }
        Ok(self)
    }

    pub fn arguments(&self) -> &[u64] {
        &self.slots[..self.count as usize]
    }
}

impl From<[u64; 3]> for Win64CallFrame {
    fn from(args: [u64; 3]) -> Self {
        let mut slots = [0; 16];
        slots[..3].copy_from_slice(&args);
        Self { slots, fp: [0; 4], count: 3 }
    }
}

impl From<[u64; 4]> for Win64CallFrame {
    fn from(args: [u64; 4]) -> Self {
        let mut slots = [0; 16];
        slots[..4].copy_from_slice(&args);
        Self { slots, fp: [0; 4], count: 4 }
    }
}

const _: () = {
    assert!(core::mem::offset_of!(Win64CallFrame, fp) == 128);
    assert!(core::mem::offset_of!(Win64CallFrame, count) == 160);
};

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct RawReturn {
    pub(crate) value: u64,
    pub(crate) kind: u64,
}

/// Typed integer result conversions, only at a declared narrow ABI boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntegerReturn(pub u64);
impl IntegerReturn {
    pub fn u32(self) -> u32 {
        self.0 as u32
    }
    pub fn i32(self) -> i32 {
        self.0 as i32
    }
    pub fn pointer(self) -> u64 {
        self.0
    }
}

/// How a call into guest code ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestReturn {
    /// The guest function returned this full-width RAX value.
    Returned(u64),
    /// The process exits with this code: `NtTerminateProcess`, or a panic
    /// in the gate (plan §4.2). The guest frames were abandoned.
    Exited(u32),
    /// This thread ended with this code (`NtTerminateThread`, M6); the
    /// process goes on. The guest frames were abandoned.
    ThreadExited(u32),
}

impl GuestReturn {
    pub(crate) fn from_raw(v: RawReturn) -> GuestReturn {
        match v.kind {
            0 => GuestReturn::Returned(v.value),
            1 => GuestReturn::Exited(v.value as u32),
            _ => GuestReturn::ThreadExited(v.value as u32),
        }
    }
}

/// Run `f` (a call into guest code) with the thread marked as outside host
/// Rust code; a thread asked to park or stop does so first (D72), and one
/// that is to end does not call `f` (D1106). `None` if the thread's start
/// registers were changed ([`Place::Start`]).
pub(crate) fn in_guest(place: Place, f: impl FnOnce() -> RawReturn) -> Option<RawReturn> {
    let was_host = park::in_host();
    let r = match park::leave(false, place) {
        Leave::Go => Some(f()),
        Leave::End(code) => Some(RawReturn { value: u64::from(code), kind: 3 }),
        Leave::Changed => None,
    };
    park::set_in_host(was_host);
    r
}

/// The address of `minwine_exit_to_entry`, which ends the innermost call
/// into guest code: RDI is the code, with the kind in bits 32 and 33.
pub(crate) fn exit_address() -> u64 {
    minwine_exit_to_entry as *const () as usize as u64
}

/// Call guest code at `entry` with the declared Win64 scalar frame,
/// on the stack whose top is `stack_top`.
///
/// # Safety
///
/// This is the trust contract between the host and guest code:
///
/// 1. `entry` is the address of guest code, mapped executable inside the
///    claimed guest range ([`mm::claim_guest_range`]).
/// 2. `stack_top` is 16-byte aligned and is the top of committed, writable
///    guest memory inside the guest range, large enough for the guest's use.
///    No Rust object lives there.
/// 3. The guest code honours the Win64 ABI: it preserves RBX, RBP, RDI,
///    RSI, R12 to R15 and RSP, clears the direction flag, and returns with
///    `ret`, unless it leaves through the gate's exit path. It also leaves
///    host memory alone.
///
/// Clauses 1 and 2 can be checked, and [`enter_guest`] checks the address
/// ranges. Clause 3 cannot be: a guest that breaks it can corrupt this
/// process. Plan §2 (principle 1) accepts that. This runtime is not a sandbox (D89).
pub unsafe fn call_entry(entry: u64, stack_top: u64, frame: &Win64CallFrame) -> GuestReturn {
    // SAFETY: the caller upholds the contract above, which is exactly what
    // `minwine_call_entry` needs.
    let v = in_guest(Place::Enter, || unsafe { minwine_call_entry(entry, stack_top, frame, 0) });
    GuestReturn::from_raw(v.unwrap_or(RawReturn { value: 0, kind: 0 }))
}

/// [`call_entry`] from inside a gate call, with the gate re-armed below the
/// current host frame so the guest code can make gate calls of its own
/// (`crate::gate::call_nested`).
///
/// # Safety
///
/// As for [`call_entry`], and the caller runs on the host gate stack with
/// enough of it left below the current frame for the nested gate calls.
pub(crate) unsafe fn call_entry_rearmed(entry: u64, stack_top: u64, frame: &Win64CallFrame) -> GuestReturn {
    // SAFETY: the caller upholds the contract above.
    let v = in_guest(Place::Enter, || unsafe { minwine_call_entry(entry, stack_top, frame, REARM) });
    GuestReturn::from_raw(v.unwrap_or(RawReturn { value: 0, kind: 0 }))
}

/// Why [`enter_guest`] refused to enter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryError {
    /// No guest range has been claimed.
    NoGuestRange,
    /// `entry` is not inside the guest range.
    EntryOutsideGuest(u64),
    /// `stack_top` is unaligned or not inside the guest range.
    BadStack(u64),
    TooManyArguments(usize),
    BadArgument(usize),
}

impl fmt::Display for EntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntryError::TooManyArguments(n) => write!(f, "Win64 frame has {n} arguments; maximum is 16"),
            EntryError::BadArgument(n) => write!(f, "Win64 argument {n} is not declared"),
            EntryError::NoGuestRange => f.write_str("no guest address range has been claimed"),
            EntryError::EntryOutsideGuest(a) => write!(f, "entry point {a:#x} is outside the guest range"),
            EntryError::BadStack(a) => write!(f, "guest stack top {a:#x} is unaligned or outside the guest range"),
        }
    }
}

impl std::error::Error for EntryError {}

/// The address clauses of [`call_entry`]'s contract: `entry` and the stack
/// (with its 32 bytes of shadow space) lie in the claimed guest range, and
/// the stack top is 16-byte aligned.
pub(crate) fn check_entry(entry: u64, stack_top: u64) -> Result<(), EntryError> {
    let (start, end) = mm::guest_range().ok_or(EntryError::NoGuestRange)?;
    if !(start..end).contains(&entry) {
        return Err(EntryError::EntryOutsideGuest(entry));
    }
    if !stack_top.is_multiple_of(16) || stack_top > end || stack_top < start + 32 {
        return Err(EntryError::BadStack(stack_top));
    }
    Ok(())
}

/// [`check_entry`], and the stack has room for the call's frame and the
/// return address below it.
pub(crate) fn check_frame(entry: u64, stack_top: u64) -> Result<(), EntryError> {
    check_entry(entry, stack_top)?;
    let (start, _) = mm::guest_range().ok_or(EntryError::NoGuestRange)?;
    if stack_top < start + HOST_CALL_FRAME + 8 {
        return Err(EntryError::BadStack(stack_top));
    }
    Ok(())
}

/// Check the address clauses of [`call_entry`]'s contract, then call it.
///
/// A guest page that is unmapped or has the wrong protection faults inside
/// the guest, and the fault handlers ([`crate::signals`]) report it. So
/// checking that both addresses lie in the guest range is enough to keep
/// guest execution away from host memory. The ABI clause remains a trust
/// assumption (see [`call_entry`]).
pub fn enter_guest(entry: u64, stack_top: u64, args: [u64; 3]) -> Result<GuestReturn, EntryError> {
    enter_frame(entry, stack_top, &args.into())
}

/// How [`enter_start`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartReturn {
    Ended(GuestReturn),
    /// Another thread changed these parts of the registers the thread
    /// starts with (D1106): nothing ran; the caller starts it with them.
    Changed(Box<Context>, u32),
}

impl StartReturn {
    /// The end of an entry at [`Place::Start`], which gave `v`.
    pub(crate) fn of(v: Option<RawReturn>) -> StartReturn {
        match (v, park::take_start_change()) {
            (None, Some((c, flags))) => StartReturn::Changed(Box::new(c), flags),
            (v, _) => StartReturn::Ended(GuestReturn::from_raw(v.unwrap_or(RawReturn { value: 0, kind: 0 }))),
        }
    }
}

/// [`enter_guest`] for a thread's own code, which starts with the registers
/// of [`crate::park::ParkState::set_start`].
pub fn enter_start(entry: u64, stack_top: u64, args: [u64; 3]) -> Result<StartReturn, EntryError> {
    let frame = args.into();
    check_frame(entry, stack_top)?;
    // SAFETY: as in `enter_frame`.
    let v = in_guest(Place::Start, || unsafe { minwine_call_entry(entry, stack_top, &frame, START) });
    Ok(StartReturn::of(v))
}

/// Enter guest code with an explicit scalar Win64 call frame.
pub fn enter_frame(entry: u64, stack_top: u64, frame: &Win64CallFrame) -> Result<GuestReturn, EntryError> {
    check_frame(entry, stack_top)?;
    // SAFETY: `entry` and `stack_top` lie in the claimed guest range, where
    // no Rust object lives, and the stack is 16-byte aligned (clauses 1 and
    // 2, as far as they can be checked; a bad mapping faults in the guest).
    // Clause 3 is the documented trust assumption of plan §2.
    Ok(unsafe { call_entry(entry, stack_top, frame) })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mm::{Prot, map_fixed_noreplace, protect, unmap};

    /// `minwine_call_entry(entry, stack_top, 0, 0, 0, 0)` for a test that
    /// calls it from inline assembly to watch the callee-saved registers.
    pub(crate) extern "sysv64" fn call_entry_raw(entry: u64, stack_top: u64) -> u64 {
        // SAFETY: the calling test maps `entry` and the stack in the guest
        // range and installs a gate for the guest's call.
        let r = unsafe { minwine_call_entry(entry, stack_top, &[0; 3].into(), 0) };
        r.value | r.kind << 32
    }

    /// Map `code` executable at `at` and a 64 KiB stack after it, run it on
    /// a fresh thread (GS is per thread) with GS at `gs`, and return the
    /// result.
    fn run(at: u64, code: &[u8], gs: u64, arg: u64) -> u32 {
        match run_with(at, code, gs, arg) {
            GuestReturn::Returned(v) => v as u32,
            other => panic!("{other:?}"),
        }
    }

    pub(crate) fn run_with(at: u64, code: &[u8], gs: u64, arg: u64) -> GuestReturn {
        crate::mm::tests::claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        crate::guest_copy::GuestAccess::new().unwrap().write(at, code).unwrap();
        protect(at, 0x1000, Prot::RX).unwrap();
        let stack = at + 0x1_0000;
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        let r = std::thread::spawn(move || {
            crate::thread::set_gs_base(gs).unwrap();
            enter_guest(at, stack + 0x1_0000, [arg, 0, 0]).unwrap()
        })
        .join()
        .unwrap();
        unmap(at, 0x1000).unwrap();
        unmap(stack, 0x1_0000).unwrap();
        r
    }

    #[test]
    fn explicit_frame_four_and_stack_slots_keep_full_width() {
        crate::mm::tests::claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let (at, stack) = (0x2100_0090_0000, 0x2100_0091_0000);
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        // Return argument 4, 5 and 16; also FP lanes 0 and 3 (MOVQ).
        let fixtures: &[(&[u8], usize)] = &[
            (&[0x4c, 0x89, 0xc8, 0xc3], 3),
            (&[0x48, 0x8b, 0x44, 0x24, 0x28, 0xc3], 4),
            (&[0x48, 0x8b, 0x84, 0x24, 0x80, 0, 0, 0, 0xc3], 15),
            (&[0x66, 0x48, 0x0f, 0x7e, 0xc0, 0xc3], 0),
            (&[0x66, 0x48, 0x0f, 0x7e, 0xd8, 0xc3], 3),
        ];
        for (i, (code, _)) in fixtures.iter().enumerate() {
            crate::guest_copy::GuestAccess::new().unwrap().write(at + i as u64 * 32, code).unwrap();
        }
        protect(at, 0x1000, Prot::RX).unwrap();
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        std::thread::spawn(move || {
            for bits in [u64::MAX, 0x8000_0003_0000_0000, 0x1234_5678_9abc_def0] {
                for (i, (_, position)) in fixtures.iter().enumerate() {
                    let mut args = [0; 16];
                    args[*position] = bits;
                    let frame = Win64CallFrame::new(&args).unwrap().with_float(*position, bits).unwrap();
                    assert_eq!(
                        enter_frame(at + i as u64 * 32, stack + 0x1_0000, &frame),
                        Ok(GuestReturn::Returned(bits))
                    );
                }
            }
        })
        .join()
        .unwrap();
        unmap(at, 0x1000).unwrap();
        unmap(stack, 0x1_0000).unwrap();
        assert!(matches!(Win64CallFrame::new(&[0; 17]), Err(EntryError::TooManyArguments(17))));
        assert!(matches!(Win64CallFrame::new(&[]).unwrap().with_float(0, 0), Err(EntryError::BadArgument(0))));
    }

    #[test]
    fn passes_the_argument_in_rcx_and_returns_eax() {
        // mov eax, ecx; ret
        assert_eq!(run(0x2100_0000_0000, &[0x89, 0xC8, 0xC3], 0, 0x1234_5678), 0x1234_5678);
    }

    #[test]
    fn passes_three_arguments() {
        // lea rax, [rcx + rdx*2]; add rax, r8; ret
        let code = [0x48, 0x8D, 0x04, 0x51, 0x4C, 0x01, 0xC0, 0xC3];
        crate::mm::tests::claim();
        let (at, stack) = (0x2100_0040_0000, 0x2100_0041_0000);
        let _alt = crate::signals::install_fault_handlers().unwrap();
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        crate::guest_copy::GuestAccess::new().unwrap().write(at, &code).unwrap();
        protect(at, 0x1000, Prot::RX).unwrap();
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        let r = std::thread::spawn(move || enter_guest(at, stack + 0x1_0000, [100, 10, 1]).unwrap()).join().unwrap();
        assert_eq!(r, GuestReturn::Returned(121));
        unmap(at, 0x1000).unwrap();
        unmap(stack, 0x1_0000).unwrap();
    }

    #[test]
    fn stack_is_win64_aligned_with_shadow_space() {
        // At entry RSP + 8 is 16-byte aligned, and the 32 bytes above the
        // return address (the shadow space) are writable:
        //   mov [rsp+8], rcx; mov [rsp+32], rcx   (home slots 1 and 4)
        //   lea rax, [rsp+8]; and eax, 15; ret
        let code = [
            0x48, 0x89, 0x4C, 0x24, 0x08, 0x48, 0x89, 0x4C, 0x24, 0x20, 0x48, 0x8D, 0x44, 0x24, 0x08, 0x83, 0xE0, 0x0F,
            0xC3,
        ];
        assert_eq!(run(0x2100_0010_0000, &code, 0, 7), 0);
    }

    #[test]
    fn guest_reads_gs() {
        crate::mm::tests::claim();
        let teb = 0x2100_0020_0000;
        map_fixed_noreplace(teb, 0x1000, Prot::RW).unwrap();
        {
            let _alt = crate::signals::install_fault_handlers().unwrap();
            crate::guest_copy::GuestAccess::new().unwrap().write(teb + 0x30, &0xABCD_u64.to_le_bytes()).unwrap();
        }
        // mov rax, gs:[0x30]; ret
        let code = [0x65, 0x48, 0x8B, 0x04, 0x25, 0x30, 0x00, 0x00, 0x00, 0xC3];
        assert_eq!(run(0x2100_0030_0000, &code, teb, 0), 0xABCD);
        unmap(teb, 0x1000).unwrap();
    }

    /// Code that ORs every register no argument is in to RAX, which it first
    /// loads with the word at RSP + `at`, and leaves RAX 0 only if all are 0.
    fn anything_left(at: u32) -> Vec<u8> {
        // mov rax, [rsp + at]
        let mut c = vec![0x48, 0x8B, 0x84, 0x24];
        c.extend(at.to_le_bytes());
        // or rax, rbx / rbp / rsi / rdi / r10 / r12 / r13 / r14 / r15
        for modrm in [0xD8, 0xE8, 0xF0, 0xF8] {
            c.extend([0x48, 0x09, modrm]);
        }
        for modrm in [0xD0, 0xE0, 0xE8, 0xF0, 0xF8] {
            c.extend([0x4C, 0x09, modrm]);
        }
        // For XMM4 to XMM15: movq rdx, xmmN; or rax, rdx
        for n in 4..16u8 {
            c.extend([0x66, if n < 8 { 0x48 } else { 0x4C }, 0x0F, 0x7E, 0xC2 | (n & 7) << 3, 0x48, 0x09, 0xD0]);
        }
        // neg rax; sbb eax, eax
        c.extend([0x48, 0xF7, 0xD8, 0x19, 0xC0]);
        c
    }

    /// D1642. In a process of its own: the caller is the whole process's.
    #[test]
    fn guest_code_finds_no_host_address_where_it_starts() {
        const CHILD: &str = "MINWINE_ENTRY_TEST";
        if std::env::var_os(CHILD).is_none() {
            let forks = crate::test_forks::spawning();
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "entry::tests::guest_code_finds_no_host_address_where_it_starts"])
                .env(CHILD, "1")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            drop(forks);
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success(), "{output:?}");
            return;
        }
        // mov r11, address; jmp r11
        let jump = |to: u64| [&[0x49, 0xBB][..], &to.to_le_bytes(), &[0x41, 0xFF, 0xE3]].concat();
        crate::mm::tests::claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let (at, stack) = (0x2100_00A0_0000, 0x2100_00A1_0000);
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        // call rax; nop; then on to the host.
        let caller = [&[0xFF, 0xD0, 0x90][..], &jump(return_address())].concat();
        // A thread's start: 0 is the return address. It ends without a return.
        let start = [anything_left(0), vec![0x89, 0xC7], jump(exit_address())].concat();
        // A call: 0 is the return address of the caller's frame.
        let called = [anything_left(HOST_CALL_FRAME as u32), vec![0xC3]].concat();
        // mov rax, [rsp]; ret
        let returns_to = [0x48, 0x8B, 0x04, 0x24, 0xC3];
        for (i, code) in [&caller[..], &start, &called, &returns_to].into_iter().enumerate() {
            assert!(code.len() <= 0x200);
            crate::guest_copy::GuestAccess::new().unwrap().write(at + i as u64 * 0x200, code).unwrap();
        }
        protect(at, 0x1000, Prot::RX).unwrap();
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        set_guest_caller(at);
        std::thread::spawn(move || {
            let top = stack + 0x1_0000;
            let ended = GuestReturn::Returned(0);
            assert_eq!(enter_start(at + 0x200, top, [1, 2, 3]), Ok(StartReturn::Ended(ended)));
            assert_eq!(enter_guest(at + 0x400, top, [1, 2, 3]), Ok(ended));
            assert_eq!(enter_guest(at + 0x600, top, [0; 3]), Ok(GuestReturn::Returned(at + 2)), "in the caller");
        })
        .join()
        .unwrap();
        unmap(stack, 0x1_0000).unwrap();
    }

    #[test]
    fn refuses_addresses_outside_the_guest_range() {
        crate::mm::tests::claim();
        let host = refuses_addresses_outside_the_guest_range as *const () as u64;
        let a = [0; 3];
        assert_eq!(enter_guest(host, 0x2000_0000_0000, a), Err(EntryError::EntryOutsideGuest(host)));
        assert_eq!(enter_guest(0x2000_0000_0000, 0x2000_0000_0008, a), Err(EntryError::BadStack(0x2000_0000_0008)));
        assert_eq!(enter_guest(0x2000_0000_0000, 0x4000_0000_0010, a), Err(EntryError::BadStack(0x4000_0000_0010)));
        assert_eq!(enter_guest(0x2000_0000_0000, 0x1_0010, a), Err(EntryError::BadStack(0x1_0010)));
    }
}
