//! The gate (plan §4.2): the only way guest code enters host code.
//!
//! The gate page's entry slot holds the address of [`gate_entry`] (D32,
//! D39). An ntdll stub builds a `RawCall` on the guest stack and calls
//! through the slot with its address in RCX. `gate_entry`:
//!
//! 1. takes the thread's host gate stack from a thread-local slot and
//!    clears the slot, so a nested gate call fails instead of reusing the
//!    stack;
//! 2. switches to it, saves RDI, RSI and XMM6 to XMM15 there (callee-saved
//!    under Win64 but not under SysV), and the other callee-saved registers
//!    beside them, so that another thread can read the guest's registers at
//!    the call ([`GateFrame`], D1106), and calls the dispatcher;
//! 3. restores the first and the slot, switches back, sets again the flags of
//!    the program it took away (D1219) and returns the status in
//!    EAX, or, if the dispatcher asked the process to exit, leaves through
//!    the entry frame ([`crate::entry`]) without returning to guest code.
//!
//! Host Rust code therefore never runs on the guest stack. The dispatcher
//! runs inside `catch_unwind`: a panic is logged and terminates the guest
//! with `STATUS_INTERNAL_ERROR`, and unwinding never reaches guest frames.
//!
//! The dispatcher may call guest code itself with [`call_nested`] (M4:
//! `DllMain` and TLS callbacks from `LdrLoadDll`). That code runs on the
//! guest stack below the caller's frame, and the gate is re-armed below the
//! dispatcher's host frame, so its own gate calls work. Nesting is bounded
//! by [`MAX_NESTING`] and by the host stack left (D52).

use core::mem::{offset_of, size_of};
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use nt_types::abi::{Context, M128A, XmmSaveArea32};
use nt_types::layout::{GUEST_END, GUEST_START};

use crate::entry::{EntryError, GuestReturn, Win64CallFrame};
use crate::mm::HostStack;
use crate::park::{self, Leave, Place};

/// `STATUS_INTERNAL_ERROR`: a gate call on a thread without a gate, or a
/// panic in the dispatcher.
pub const STATUS_INTERNAL_ERROR: u32 = 0xC000_00E5;

/// What the dispatcher wants the gate to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateResult {
    /// Return this NTSTATUS to the guest.
    Return(u32),
    /// Exit the process with this code: control goes back to the frame of
    /// [`crate::entry::call_entry`], which returns
    /// [`crate::entry::GuestReturn::Exited`].
    Exit(u32),
    /// End the calling thread with this code (M6): the same way out, which
    /// returns [`crate::entry::GuestReturn::ThreadExited`].
    ExitThread(u32),
}

/// The dispatcher: given the guest address of a `RawCall`, handle it.
pub type Dispatch = Rc<dyn Fn(u64) -> GateResult>;

// The per-thread top of the host gate stack; 0 when the thread has no gate
// or a gate call is in progress.
core::arch::global_asm!(
    ".section .tbss,\"awT\",@nobits",
    ".p2align 3",
    ".globl minwine_gate_stack",
    ".hidden minwine_gate_stack",
    ".type minwine_gate_stack,@object",
    ".size minwine_gate_stack,8",
    "minwine_gate_stack:",
    ".zero 8",
    ".text",
    ".p2align 4",
    ".globl minwine_gate_set_stack",
    ".hidden minwine_gate_set_stack",
    ".type minwine_gate_set_stack,@function",
    "minwine_gate_set_stack:",
    "mov rax, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
    "mov qword ptr fs:[rax], rdi",
    "ret",
    ".size minwine_gate_set_stack, .-minwine_gate_set_stack",
);

unsafe extern "sysv64" {
    fn minwine_gate_set_stack(top: u64);
}

/// The flags a program may set that host code must not run with (D1219): AC,
/// with which its unaligned accesses fault, and NT, with which `iretq` does.
/// Nothing clears them when code enters the host other than by a system call.
pub(crate) const FOREIGN_FLAGS: u32 = 0x4_0000 | 0x4000;

/// A gate entry, `extern "win64" fn(call: *const RawCall) -> NTSTATUS`,
/// whose return to the guest is the instructions `$ret` (they end in `ret` or
/// jump to `6`), with RSP the guest's at the call and EDX its flags then.
macro_rules! gate_entry_fn {
    ($(#[$doc:meta])* $name:ident, $($ret:literal),+) => {
        $(#[$doc])*
        #[unsafe(naked)]
        pub extern "win64" fn $name(call: u64) -> u32 {
            // Entry: RCX = the RawCall's address, RSP = the guest stack.
            // Host stack layout from its top: the stack top (to restore the slot),
            // the guest RSP, its flags, eight bytes, RDI, RSI, RBX, RBP, R12 to
            // R15, then XMM6 to XMM15 (160 bytes): a `GateFrame`. The top is 16-byte aligned, so RSP is
            // 16-byte aligned at the `call`. SysV code keeps the six registers
            // from RBX on, so they are not loaded again.
            core::arch::naked_asm!(
                "mov rax, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
                "mov r10, qword ptr fs:[rax]",
                "test r10, r10",
                "jz 3f",
                "mov qword ptr fs:[rax], 0",
                "mov r11, rsp",
                "mov rsp, r10",
                "push r10",
                "push r11",
                "pushfq",
                "test dword ptr [rsp], {foreign}",
                "jnz 4f",
                "5:",
                "push r11",
                "push rdi",
                "push rsi",
                "push rbx",
                "push rbp",
                "push r12",
                "push r13",
                "push r14",
                "push r15",
                "sub rsp, 160",
                "movaps [rsp], xmm6",
                "movaps [rsp + 16], xmm7",
                "movaps [rsp + 32], xmm8",
                "movaps [rsp + 48], xmm9",
                "movaps [rsp + 64], xmm10",
                "movaps [rsp + 80], xmm11",
                "movaps [rsp + 96], xmm12",
                "movaps [rsp + 112], xmm13",
                "movaps [rsp + 128], xmm14",
                "movaps [rsp + 144], xmm15",
                "cld",
                "mov rdi, rcx",
                "mov rsi, rsp",
                "call {dispatch}",
                "movaps xmm6, [rsp]",
                "movaps xmm7, [rsp + 16]",
                "movaps xmm8, [rsp + 32]",
                "movaps xmm9, [rsp + 48]",
                "movaps xmm10, [rsp + 64]",
                "movaps xmm11, [rsp + 80]",
                "movaps xmm12, [rsp + 96]",
                "movaps xmm13, [rsp + 112]",
                "movaps xmm14, [rsp + 128]",
                "movaps xmm15, [rsp + 144]",
                "add rsp, 208",
                "pop rsi",
                "pop rdi",
                "pop r11",
                "pop rdx",
                "pop r11",
                "pop r10",
                "mov rcx, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
                "mov qword ptr fs:[rcx], r10",
                "bt rax, 32",
                "jc 2f",
                "mov rsp, r11",
                $($ret,)+
                // Exit: EAX holds the exit code, bit 33 marks a thread exit.
                "2:",
                "mov rdi, rax",
                "jmp minwine_exit_to_entry",
                // No gate on this thread, or a nested call.
                "3:",
                "mov eax, {internal_error}",
                "xor edx, edx",
                $($ret,)+
                "4:",
                "push 2",
                "popfq",
                "jmp 5b",
                // Set the flags in EDX, which take effect after the `ret`:
                // the word is in the eight bytes below the return address,
                // which the guest's `call` has left free (Win64 has no red
                // zone).
                "6:",
                "and edx, {foreign} | 0x100",
                "pushfq",
                "or dword ptr [rsp], edx",
                "popfq",
                "ret",
                foreign = const FOREIGN_FLAGS,
                dispatch = sym minwine_gate_dispatch,
                internal_error = const STATUS_INTERNAL_ERROR,
            )
        }
    };
}

gate_entry_fn!(
    /// The gate entry. Its address goes in the gate page's entry slot.
    gate_entry,
    "test edx, {foreign}",
    "jnz 6f",
    "ret"
);

gate_entry_fn!(
    /// The gate entry for `minwine_wow64_gate`, which gives EDX's flags back
    /// to the program itself.
    gate_entry_32,
    "ret"
);

gate_entry_fn!(
    /// The gate entry for a call made with the guest's trap flag set (D982).
    /// The single step of the guest's `call` would trap at `gate_entry`,
    /// in host code; the fault handler takes that trap, clears the flag and
    /// resumes here instead. The call runs as `gate_entry`'s does, and the
    /// return sets the flag again with `popfq` right before `ret`, so the
    /// guest's next single step is reported at the return address, the
    /// instruction after its `call`, with the status in RAX: the gate call
    /// steps as one instruction, as a `syscall` does on Windows.
    gate_entry_stepped,
    "or edx, 0x100",
    "jmp 6f"
);

/// What a gate entry leaves on the host stack, from the RSP it calls the
/// dispatcher with: the guest's registers at the call.
#[repr(C, align(16))]
struct GateFrame {
    xmm6_to_15: [M128A; 10],
    r15: u64,
    r14: u64,
    r13: u64,
    r12: u64,
    rbp: u64,
    rbx: u64,
    rsi: u64,
    rdi: u64,
    _pad: u64,
    /// The guest's flags at the call.
    flags: u64,
    /// The guest's RSP, where the `call` left the return address.
    guest_rsp: u64,
    /// The gate stack's top.
    stack_top: u64,
}

impl GateFrame {
    /// The flags the call leaves the guest with.
    fn eflags(&self) -> u32 {
        0x200 | Context::EFLAGS_RESERVED | self.flags as u32 & FOREIGN_FLAGS
    }
}

const _: () = {
    assert!(size_of::<GateFrame>() == 256);
    assert!(offset_of!(GateFrame, r15) == 160);
    assert!(offset_of!(GateFrame, rsi) == 208);
};

/// The address to store in the gate page's entry slot.
pub fn gate_entry_address() -> u64 {
    gate_entry as extern "win64" fn(u64) -> u32 as usize as u64
}

/// The address of [`gate_entry_stepped`].
pub(crate) fn gate_entry_stepped_address() -> u64 {
    gate_entry_stepped as extern "win64" fn(u64) -> u32 as usize as u64
}

thread_local! {
    static DISPATCH: RefCell<Option<Dispatch>> = const { RefCell::new(None) };
    /// The [`GateFrame`] of the gate call in progress (0 outside one).
    static FRAME: Cell<u64> = const { Cell::new(0) };
    /// Nested calls in progress ([`call_nested`]).
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    /// The lowest usable address of this thread's host gate stack.
    static HOST_LIMIT: Cell<u64> = const { Cell::new(0) };
}

/// Most nested calls into guest code at once ([`call_nested`]).
pub const MAX_NESTING: u32 = 16;

/// Host gate stack a nested call needs below the current frame: the
/// dispatcher and the loader run there again.
pub const NESTED_STACK_RESERVE: u64 = 48 * 1024;

/// Why [`call_nested`] refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NestError {
    /// Not called from inside a gate call on this thread.
    NotInGateCall,
    /// [`MAX_NESTING`] calls are in progress, or too little host gate stack
    /// is left.
    TooDeep,
    Entry(EntryError),
}

impl std::fmt::Display for NestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NestError::NotInGateCall => f.write_str("a nested guest call outside a gate call"),
            NestError::TooDeep => write!(f, "nested guest calls deeper than {MAX_NESTING} or out of host stack"),
            NestError::Entry(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for NestError {}

/// Is a gate call in progress on this thread (are we inside the
/// dispatcher)? Then guest code must be called with [`call_nested`].
pub fn in_gate_call() -> bool {
    frame_address() != 0
}

/// The address of the frame of the gate call in progress, 0 outside one: it
/// tells one call from another while both are in progress.
pub(crate) fn frame_address() -> u64 {
    FRAME.with(Cell::get)
}

/// The frame of the gate call in progress.
fn frame() -> Option<&'static GateFrame> {
    let at = frame_address();
    // SAFETY: a nonzero `FRAME` is the frame `gate_entry` built on this
    // thread's gate stack for a call that has not returned: the dispatcher
    // sets and resets it, and nothing writes the frame meanwhile. No caller
    // keeps the reference beyond its own frame.
    (at != 0).then(|| unsafe { &*(at as *const GateFrame) })
}

/// The gate stack's top, which the call in progress gives back.
pub(crate) fn frame_stack_top() -> u64 {
    frame().map_or(0, |f| f.stack_top)
}

/// The guest's registers at the gate call in progress (D1106), with `fx`
/// the thread's x87 and SSE state now: RIP is the address the call returns
/// to, RSP the stack pointer after the return. The registers Win64 lets a
/// call change (RAX, RCX, RDX, R8 to R11, XMM0 to XMM5) are gone, and read
/// as zero; the flags are those after a call, which gives back only the ones
/// of [`FOREIGN_FLAGS`].
pub(crate) fn call_context(fx: &XmmSaveArea32) -> Option<Context> {
    let f = frame()?;
    if park::runs_32() {
        return call_context_32(f, fx);
    }
    if !(GUEST_START..GUEST_END - 8).contains(&f.guest_rsp) {
        return None;
    }
    // SAFETY: the guest's `call` into the gate wrote its return address
    // there, in the guest range; it returns through it.
    let rip = unsafe { (f.guest_rsp as *const u64).read_volatile() };
    let mut save = XmmSaveArea32 { reserved4: [0; 96], ..*fx };
    save.xmm_registers[..6].fill(M128A::default());
    save.xmm_registers[6..].copy_from_slice(&f.xmm6_to_15);
    Some(Context {
        context_flags: Context::ALL | Context::SERVICE_ACTIVE,
        mx_csr: fx.mx_csr,
        seg_cs: Context::USER_CS,
        seg_ds: Context::USER_SS,
        seg_es: Context::USER_SS,
        seg_fs: 0x53,
        seg_gs: Context::USER_SS,
        seg_ss: Context::USER_SS,
        eflags: f.eflags(),
        rbx: f.rbx,
        rsp: f.guest_rsp + 8,
        rbp: f.rbp,
        rsi: f.rsi,
        rdi: f.rdi,
        r12: f.r12,
        r13: f.r13,
        r14: f.r14,
        r15: f.r15,
        rip,
        flt_save: save,
        ..Context::default()
    })
}

/// [`call_context`] of a call from 32-bit code (D1190), as `minwine_wow64_gate`
/// left it: R12 is the 32-bit ESP, which points at the return address, and
/// the program's MXCSR and x87 control word are above the return address
/// into that code. EAX, ECX, EDX and XMM0 to XMM5 read as zero.
fn call_context_32(f: &GateFrame, fx: &XmmSaveArea32) -> Option<Context> {
    let esp = u32::try_from(f.r12).ok().filter(|&sp| u64::from(sp) >= GUEST_START && sp < u32::MAX - 8)?;
    // SAFETY: the 32-bit `call` of the transition page wrote its return
    // address there, in the guest range; the gate returns through it.
    let eip = unsafe { (f.r12 as *const u32).read_volatile() };
    let saved = f.guest_rsp + 8;
    if !(GUEST_START..f.r12).contains(&saved) {
        return None;
    }
    // SAFETY: `minwine_wow64_gate` stored the two words there, below ESP,
    // and reloads them as the call returns.
    let [mx_csr, control] = unsafe { (saved as *const [u32; 2]).read_volatile() };
    let mut save = XmmSaveArea32 { control_word: control as u16, mx_csr, reserved4: [0; 96], ..*fx };
    save.xmm_registers[..6].fill(M128A::default());
    save.xmm_registers[6..8].copy_from_slice(&f.xmm6_to_15[..2]);
    let c = Context {
        context_flags: Context::SERVICE_ACTIVE,
        mx_csr,
        eflags: f.eflags(),
        rbx: f.rbx,
        rsp: u64::from(esp) + 4,
        rbp: f.rbp,
        rsi: f.rsi,
        rdi: f.rdi,
        rip: u64::from(eip),
        flt_save: save,
        ..Context::default()
    };
    Some(c.as_x86())
}

/// The gate call in progress will not return through [`gate_entry`]: put
/// back the stack slot and the outer call's frame as it would have.
pub(crate) fn abandon_call(stack_top: u64, outer: u64) {
    // SAFETY: `stack_top` is the value the call took from this thread's
    // slot; no gate call uses the stack any more once the caller, the
    // signal handler, has returned to guest code.
    unsafe { minwine_gate_set_stack(stack_top) };
    FRAME.with(|g| g.set(outer));
}

/// From inside the dispatcher, call guest code at `entry` as
/// `extern "win64" fn(a1, a2, a3) -> u32`, on the guest stack just below
/// the frame of the gate call in progress. The gate is re-armed for the
/// duration, so the guest code can make gate calls of its own. If it exits
/// the process, this returns [`GuestReturn::Exited`] and the dispatcher must
/// pass the exit on.
pub fn call_nested(entry: u64, args: [u64; 3]) -> Result<GuestReturn, NestError> {
    call_nested_frame(entry, &args.into())
}

/// Call an explicit Win64 frame on this registered thread's guest stack.
pub fn call_nested_frame(entry: u64, frame: &Win64CallFrame) -> Result<GuestReturn, NestError> {
    let Some(guest_rsp) = self::frame().map(|f| f.guest_rsp) else {
        return Err(NestError::NotInGateCall);
    };
    let depth = DEPTH.with(Cell::get);
    let marker = 0u8;
    let sp = &marker as *const u8 as u64;
    let limit = HOST_LIMIT.with(Cell::get);
    if depth >= MAX_NESTING || sp < limit || sp - limit < NESTED_STACK_RESERVE {
        return Err(NestError::TooDeep);
    }
    // Everything at or above the guest RSP is live (the stub's frame and
    // its RawCall); Win64 has no red zone, so the space below is free.
    let stack_top = guest_rsp & !15;
    crate::entry::check_frame(entry, stack_top, frame).map_err(NestError::Entry)?;
    DEPTH.with(|d| d.set(depth + 1));
    // SAFETY: `entry` and `stack_top` lie in the claimed guest range, the
    // stack is 16-byte aligned and below every live guest frame (clauses 1
    // and 2 of `call_entry`, as far as they can be checked; clause 3 is the
    // documented trust assumption). We run on the host gate stack inside a
    // gate call, with `NESTED_STACK_RESERVE` bytes left below this frame.
    let r = unsafe { crate::entry::call_entry_rearmed(entry, stack_top, frame) };
    DEPTH.with(|d| d.set(depth));
    Ok(r)
}

/// [`call_nested`] for 32-bit guest code (D1125): `entry` called with
/// `args` on the 32-bit stack just below the frame of the gate call in
/// progress, the gate re-armed for the duration.
pub fn call_nested32(entry: u32, args: &[u32]) -> Result<GuestReturn, NestError> {
    let Some(guest_rsp) = self::frame().map(|f| f.guest_rsp) else {
        return Err(NestError::NotInGateCall);
    };
    let depth = DEPTH.with(Cell::get);
    let marker = 0u8;
    let sp = &marker as *const u8 as u64;
    let limit = HOST_LIMIT.with(Cell::get);
    if depth >= MAX_NESTING || sp < limit || sp - limit < NESTED_STACK_RESERVE {
        return Err(NestError::TooDeep);
    }
    // The 32-bit caller's frame and its RawCall are at or above the stack
    // pointer the gate saw; the space below is free.
    let Ok(stack_top) = u32::try_from(guest_rsp & !15) else { return Err(NestError::NotInGateCall) };
    DEPTH.with(|d| d.set(depth + 1));
    let r = crate::wow64::call_entry32_rearmed(entry, stack_top, args);
    DEPTH.with(|d| d.set(depth));
    r.map_err(NestError::Entry)
}

/// Encode a result for the asm: bit 32 set means "leave", bit 33 "only
/// this thread".
fn encode(r: GateResult) -> u64 {
    match r {
        GateResult::Return(s) => s as u64,
        GateResult::Exit(code) => code as u64 | 1 << 32,
        GateResult::ExitThread(code) => code as u64 | 3 << 32,
    }
}

/// Called by [`gate_entry`] on the host gate stack, with the address of its
/// [`GateFrame`].
extern "sysv64" fn minwine_gate_dispatch(call: u64, frame: u64) -> u64 {
    let Some(f) = DISPATCH.with(|d| d.borrow().clone()) else {
        return STATUS_INTERNAL_ERROR as u64;
    };
    let outer = FRAME.with(|g| g.replace(frame));
    let was_host = park::set_in_host(true);
    let r = catch_unwind(AssertUnwindSafe(|| f(call))).unwrap_or_else(|_| {
        // The panic hook has printed the message. Guest code never
        // resumes after a panic (plan §4.2).
        eprintln!("minwine: internal error: a panic in the gate terminates the guest with 0xC00000E5");
        GateResult::Exit(crate::terminal::select(crate::terminal::Kind::Panic, STATUS_INTERNAL_ERROR))
    });
    // Nothing of this function's may be left to drop: the thread may go on
    // elsewhere from `leave`.
    drop(f);
    // The dispatcher holds nothing now: a thread asked to park, stop or end
    // does so here rather than going back to guest code (D72, D1106).
    let place = match r {
        GateResult::Return(status) => Place::Gate { status, outer },
        _ => Place::Exit,
    };
    let r = match park::leave(was_host, place) {
        Leave::End(code) => {
            park::set_in_host(was_host);
            GateResult::ExitThread(code)
        }
        _ => r,
    };
    FRAME.with(|g| g.set(outer));
    encode(r)
}

/// The current thread's gate. Dropping it removes the gate from the thread.
#[derive(Debug)]
pub struct GateGuard<'a> {
    // The stack must outlive the gate; the guard is not Send, like the
    // thread-local state it owns.
    _stack: PhantomData<&'a HostStack>,
    _not_send: PhantomData<*const ()>,
}

/// Give the current thread a gate: gate calls run `dispatch` on `stack`.
pub fn install<'a>(stack: &'a HostStack, dispatch: Dispatch) -> GateGuard<'a> {
    DISPATCH.with(|d| *d.borrow_mut() = Some(dispatch));
    HOST_LIMIT.with(|l| l.set(stack.limit()));
    // SAFETY: `stack` is a host stack mapping that outlives the returned
    // guard, which clears the slot again; storing its top in this thread's
    // slot only lets `gate_entry` on this thread switch to it.
    unsafe { minwine_gate_set_stack(stack.top()) };
    GateGuard { _stack: PhantomData, _not_send: PhantomData }
}

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: clearing the slot makes later gate calls on this thread
        // fail with STATUS_INTERNAL_ERROR instead of using the stack.
        unsafe { minwine_gate_set_stack(0) };
        DISPATCH.with(|d| *d.borrow_mut() = None);
        HOST_LIMIT.with(|l| l.set(0));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::entry::{GuestReturn, enter_guest};
    use crate::mm::{Prot, map_fixed_noreplace, protect, unmap};

    /// Guest code that loads RSI, RDI and XMM6 with known values, calls the
    /// gate with RCX unchanged (the RawCall address from the caller),
    /// checks the three registers survived, and returns the gate's EAX, or
    /// 0xBAD if a register was clobbered.
    fn caller(gate: u64) -> Vec<u8> {
        let mut c = vec![
            0x56, // push rsi
            0x57, // push rdi
            0x48, 0x83, 0xEC, 0x28, // sub rsp, 40
            0x48, 0xBE, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, // mov rsi, 0x1111..
            0x48, 0xBF, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, // mov rdi, 0x2222..
            0x48, 0xBA, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, // mov rdx, 0x3333..
            0x66, 0x48, 0x0F, 0x6E, 0xF2, // movq xmm6, rdx
            0x48, 0xB8, // mov rax, imm64
        ];
        c.extend(gate.to_le_bytes());
        c.extend([
            0xFF, 0xD0, // call rax
            0x48, 0xBA, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, // mov rdx, 0x1111..
            0x48, 0x39, 0xD6, // cmp rsi, rdx
            0x75, 0x23, // jne fail
            0x48, 0xBA, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, // mov rdx, 0x2222..
            0x48, 0x39, 0xD7, // cmp rdi, rdx
            0x75, 0x14, // jne fail
            0x66, 0x48, 0x0F, 0x7E, 0xF1, // movq rcx, xmm6
            0x48, 0xBA, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, // mov rdx, 0x3333..
            0x48, 0x39, 0xD1, // cmp rcx, rdx
            0x74, 0x05, // je ok
            0xB8, 0xAD, 0x0B, 0x00, 0x00, // fail: mov eax, 0xBAD
            0x48, 0x83, 0xC4, 0x28, // ok: add rsp, 40
            0x5F, // pop rdi
            0x5E, // pop rsi
            0xC3, // ret
        ]);
        c
    }

    /// Run `caller` at `at` on a fresh thread with `dispatch` as its gate
    /// (or no gate).
    fn run(at: u64, arg: u64, dispatch: Option<fn(u64) -> GateResult>) -> GuestReturn {
        crate::mm::tests::claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        crate::guest_copy::GuestAccess::new().unwrap().write(at, &caller(gate_entry_address())).unwrap();
        protect(at, 0x1000, Prot::RX).unwrap();
        let stack = at + 0x1_0000;
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        let r = std::thread::spawn(move || {
            let host = HostStack::new(256 * 1024).unwrap();
            let _gate = dispatch.map(|f| install(&host, Rc::new(f)));
            enter_guest(at, stack + 0x1_0000, [arg, 0, 0]).unwrap()
        })
        .join()
        .unwrap();
        unmap(at, 0x1000).unwrap();
        unmap(stack, 0x1_0000).unwrap();
        r
    }

    fn on_host_stack(call: u64) -> GateResult {
        // A local of the dispatcher lies outside the guest range: it runs
        // on the host gate stack, never on the guest stack.
        let local = 0u8;
        let at = &local as *const u8 as u64;
        let (_, end) = crate::mm::guest_range().unwrap();
        GateResult::Return(if at >= end { call as u32 ^ 0x5A5A } else { 1 })
    }

    #[test]
    fn dispatches_on_the_host_stack_and_preserves_win64_registers() {
        assert_eq!(run(0x2200_0000_0000, 0x1234, Some(on_host_stack)), GuestReturn::Returned(0x1234 ^ 0x5A5A));
    }

    /// The calling code's flags.
    pub(crate) fn flags() -> u32 {
        let f: u64;
        // SAFETY: pushes the flags and pops them into a register.
        unsafe { core::arch::asm!("pushfq", "pop {}", out(reg) f) };
        f as u32
    }

    /// The dispatcher of the two tests of AC and NT, in 64-bit and in 32-bit
    /// code: neither is set here, and another thread would read both.
    pub(crate) fn sees_no_foreign_flags(call: u64) -> GateResult {
        assert_eq!(flags() & FOREIGN_FLAGS, 0);
        let c = call_context(&crate::fp::save()).unwrap();
        assert_eq!(c.eflags & FOREIGN_FLAGS, call as u32);
        GateResult::Return(1)
    }

    #[test]
    fn host_code_never_runs_with_ac_or_nt_and_the_guest_keeps_them() {
        // `sub rsp, 40; pushfq; or [rsp], ecx; popfq; mov rax, gate; call rax;
        // pushfq; pop rax; add rsp, 40; ret`: it returns with the flags set.
        let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0x9C, 0x09, 0x0C, 0x24, 0x9D, 0x48, 0xB8];
        code.extend(gate_entry_address().to_le_bytes());
        code.extend([0xFF, 0xD0, 0x9C, 0x58, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
        crate::mm::tests::claim();
        let (at, stack) = (0x2200_0080_0000u64, 0x2200_0081_0000u64);
        let _alt = crate::signals::install_fault_handlers().unwrap();
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        crate::guest_copy::GuestAccess::new().unwrap().write(at, &code).unwrap();
        protect(at, 0x1000, Prot::RX).unwrap();
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        std::thread::spawn(move || {
            let host = HostStack::new(256 * 1024).unwrap();
            let _gate = install(&host, Rc::new(sees_no_foreign_flags));
            for set in [0, 0x4000, 0x4_0000, FOREIGN_FLAGS] {
                let Ok(GuestReturn::Returned(v)) = enter_guest(at, stack + 0x1_0000, [set.into(), 0, 0]) else {
                    panic!("the call returns");
                };
                assert_eq!(flags() & FOREIGN_FLAGS, 0, "nor after the guest code");
                assert_eq!(v as u32 & FOREIGN_FLAGS, set);
            }
        })
        .join()
        .unwrap();
        unmap(at, 0x1000).unwrap();
        unmap(stack, 0x1_0000).unwrap();
    }

    #[test]
    fn exit_leaves_through_the_entry_frame() {
        let r = run(0x2200_0010_0000, 0, Some(|_| GateResult::Exit(42)));
        assert_eq!(r, GuestReturn::Exited(42));
        let r = run(0x2200_0060_0000, 0, Some(|_| GateResult::ExitThread(0xC000_0005)));
        assert_eq!(r, GuestReturn::ThreadExited(0xC000_0005));
    }

    #[test]
    fn a_panic_terminates_with_internal_error() {
        let r = run(0x2200_0020_0000, 0, Some(|_| panic!("deliberate panic in a gate test")));
        assert_eq!(r, GuestReturn::Exited(STATUS_INTERNAL_ERROR));
    }

    #[test]
    fn a_thread_without_a_gate_gets_internal_error() {
        assert_eq!(run(0x2200_0030_0000, 0, None), GuestReturn::Returned(STATUS_INTERNAL_ERROR as u64));
    }

    const NEST_OUTER: u64 = 0x2200_0040_0000;
    const NEST_INNER: u64 = 0x2200_0050_0000;

    /// The outer guest call (RCX = 1) makes the dispatcher call the inner
    /// guest code nested (RCX = 2), which calls the gate again. With 3 the
    /// inner call exits the process from inside the nesting.
    fn nesting(call: u64) -> GateResult {
        match call {
            1 | 3 => match call_nested(NEST_INNER, [call + 1, 0, 0]).unwrap() {
                GuestReturn::Returned(v) => GateResult::Return(crate::entry::IntegerReturn(v + 100).u32()),
                GuestReturn::Exited(code) => GateResult::Exit(code),
                GuestReturn::ThreadExited(code) => GateResult::ExitThread(code),
            },
            2 => {
                assert_eq!(call_nested(NEST_INNER, [9, 0, 0]).unwrap(), GuestReturn::Returned(0x77));
                GateResult::Return(7)
            }
            4 => GateResult::Exit(0x55),
            9 => GateResult::Return(0x77),
            _ => GateResult::Return(0xBAD),
        }
    }

    fn run_nested(arg: u64) -> GuestReturn {
        crate::mm::tests::claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        for at in [NEST_OUTER, NEST_INNER] {
            map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
            crate::guest_copy::GuestAccess::new().unwrap().write(at, &caller(gate_entry_address())).unwrap();
            protect(at, 0x1000, Prot::RX).unwrap();
        }
        let stack = NEST_OUTER + 0x1_0000;
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        let r = std::thread::spawn(move || {
            let host = HostStack::new(256 * 1024).unwrap();
            let _gate = install(&host, Rc::new(nesting));
            assert_eq!(call_nested(NEST_INNER, [0; 3]), Err(NestError::NotInGateCall));
            enter_guest(NEST_OUTER, stack + 0x1_0000, [arg, 0, 0]).unwrap()
        })
        .join()
        .unwrap();
        for at in [NEST_OUTER, NEST_INNER] {
            unmap(at, 0x1000).unwrap();
        }
        unmap(stack, 0x1_0000).unwrap();
        r
    }

    #[test]
    fn nested_guest_calls_can_call_the_gate_and_exit() {
        // Outer: dispatcher(1) -> nested inner -> dispatcher(2) -> nested
        // inner -> dispatcher(9) = 0x77; 2 returns 7; 1 returns 107.
        assert_eq!(run_nested(1), GuestReturn::Returned(107));
        // An exit from the nested call leaves through both entry frames.
        assert_eq!(run_nested(3), GuestReturn::Exited(0x55));
    }

    /// Guest code that clobbers every SysV callee-saved register but RBP,
    /// then calls the gate, whose dispatcher exits.
    fn clobber_then_exit(gate: u64) -> Vec<u8> {
        let mut c = Vec::new();
        for (prefix, op) in [(0x48u8, 0xBBu8), (0x49, 0xBC), (0x49, 0xBD), (0x49, 0xBE), (0x49, 0xBF)] {
            c.extend([prefix, op]); // mov rbx/r12/r13/r14/r15, imm64
            c.extend(0xDEAD_0000_0000_0000u64.to_le_bytes());
        }
        c.extend([0x48, 0xB8]); // mov rax, gate
        c.extend(gate.to_le_bytes());
        c.extend([0xFF, 0xD0, 0xC3]); // call rax; ret
        c
    }

    #[test]
    fn an_exit_restores_the_hosts_callee_saved_registers() {
        crate::mm::tests::claim();
        let (at, stack) = (0x2200_0070_0000u64, 0x2200_0071_0000u64);
        let _alt = crate::signals::install_fault_handlers().unwrap();
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        crate::guest_copy::GuestAccess::new().unwrap().write(at, &clobber_then_exit(gate_entry_address())).unwrap();
        protect(at, 0x1000, Prot::RX).unwrap();
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        let regs = std::thread::spawn(move || {
            let host = HostStack::new(256 * 1024).unwrap();
            let _gate = install(&host, Rc::new(|_| GateResult::ExitThread(3)));
            let (r12, r13, r14, r15, ret): (u64, u64, u64, u64, u64);
            // SAFETY: calls `minwine_call_entry` as `call_entry` does, on an
            // aligned host stack, with the guest code and stack mapped
            // above; every register the call may change is an operand or
            // clobbered, and RBX is saved by hand (LLVM reserves it).
            unsafe {
                core::arch::asm!(
                    "push rbx",
                    "push rbp",
                    "mov rbp, rsp",
                    "and rsp, -16",
                    "mov rbx, 0x5151",
                    "call {f}",
                    "cmp rbx, 0x5151",
                    "jne 2f",
                    "mov rbx, 0",
                    "2:",
                    "mov rsp, rbp",
                    "pop rbp",
                    "mov rdx, rbx",
                    "pop rbx",
                    f = sym crate::entry::tests::call_entry_raw,
                    in("rdi") at,
                    in("rsi") stack + 0x1_0000,
                    inout("r12") 0x1212u64 => r12,
                    inout("r13") 0x1313u64 => r13,
                    inout("r14") 0x1414u64 => r14,
                    inout("r15") 0x1515u64 => r15,
                    out("rax") ret,
                    out("rdx") _,
                    clobber_abi("sysv64"),
                )
            };
            (r12, r13, r14, r15, ret)
        })
        .join()
        .unwrap();
        unmap(at, 0x1000).unwrap();
        unmap(stack, 0x1_0000).unwrap();
        assert_eq!(regs, (0x1212, 0x1313, 0x1414, 0x1515, 3 | 3 << 32), "RBX is checked in the asm");
    }

    #[test]
    fn the_guard_removes_the_gate() {
        // After the guard drops, the same thread has no gate any more.
        std::thread::spawn(|| {
            let host = HostStack::new(64 * 1024).unwrap();
            drop(install(&host, Rc::new(|_| GateResult::Return(0))));
            assert!(DISPATCH.with(|d| d.borrow().is_none()));
        })
        .join()
        .unwrap();
    }
}
