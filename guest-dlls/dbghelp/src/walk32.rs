//! One frame of `StackWalk64` for `IMAGE_FILE_MACHINE_I386` (D1137): the
//! chain of saved EBPs. A function compiled without a frame pointer is
//! skipped with its caller's frame (Windows reads its FPO data or PDB,
//! which minwine does not). Where the thread itself is, which can be anywhere
//! in a function, the instruction there tells whether its frame is not built
//! yet or already gone (D1193).

use guest_common::ptr::{self, GuestPtr};
pub use nt_types::abi::Context32 as Context;

use crate::imports;

/// `IMAGE_FILE_MACHINE_I386`.
pub const MACHINE: u32 = 0x14c;

/// A frame's two slots: the caller's EBP, then the return address.
const SLOT: u32 = size_of::<u32>() as u32;

/// What a frame shows of its context.
pub struct Registers {
    pub pc: u64,
    pub stack: u64,
    pub frame: u64,
}

/// The registers a `STACKFRAME64` gives, for a caller without a CONTEXT.
pub fn from_frame(own: &mut Context, pc: u64, stack: u64, frame: u64) -> bool {
    (own.eip, own.esp, own.ebp) = (pc as u32, stack as u32, frame as u32);
    true
}

pub fn registers(ctx: u64) -> Registers {
    let c = GuestPtr::<Context>::new(ctx).read();
    Registers { pc: c.eip.into(), stack: c.esp.into(), frame: c.ebp.into() }
}

/// x86 code has no function table: NULL (its `FPO_DATA` is not read).
pub fn function_entry(_pc: u64) -> u64 {
    0
}

/// `N` values at `at`, `None` where they cannot be read.
fn values<T: Copy + Default, const N: usize>(at: u32) -> Option<[T; N]> {
    let mut out = [T::default(); N];
    let size = size_of_val(&out) as u64;
    let current = u64::MAX; // NtCurrentProcess()
    let st = imports::NtReadVirtualMemory(current, at.into(), ptr::addr_of(&mut out), size, 0);
    nt_types::NtStatus(st).is_success().then_some(out)
}

/// Is `pc` in a module?
fn in_a_module(pc: u32) -> bool {
    let mut base = 0u64;
    imports::RtlPcToFileHeader(pc.into(), ptr::addr_of(&mut base));
    base != 0
}

/// The caller of the function a thread is in while EBP is still, or again,
/// the caller's: before `push ebp`, between it and `mov ebp, esp`, and at the
/// `ret`. `None` where the instruction is none of these, or what would be the
/// return address is not in a module: EBP is the function's own then.
fn without_frame(c: &Context) -> Option<Context> {
    let code = |at: u32| values::<u8, 3>(at);
    let pushed = match code(c.eip)? {
        // push ebp; mov edi, edi, push ebp; ret; ret n
        [0x55, ..] | [0x8B, 0xFF, 0x55] | [0xC3 | 0xC2, ..] => false,
        // mov ebp, esp, in its two encodings, right after push ebp
        [0x8B, 0xEC, _] | [0x89, 0xE5, _] => code(c.eip.wrapping_sub(1))?[0] == 0x55,
        _ => return None,
    };
    let (at, ebp) = if pushed { (c.esp.wrapping_add(SLOT), values::<u32, 1>(c.esp)?[0]) } else { (c.esp, c.ebp) };
    let [eip] = values::<u32, 1>(at)?;
    in_a_module(eip).then_some(Context { eip, ebp, esp: at.wrapping_add(SLOT), ..*c })
}

/// Unwind `ctx` (the program's CONTEXT) one frame; `first`: the thread is at
/// this frame's instruction, not in a call it made. The chain ends (EIP 0) at
/// an EBP that is misaligned, below the stack pointer or not readable, as the
/// outermost frames' is.
pub fn unwind(ctx: u64, first: bool) {
    let p = GuestPtr::<Context>::new(ctx);
    let mut c = p.read();
    if first && let Some(caller) = without_frame(&c) {
        p.write(caller);
        return;
    }
    let chained = c.ebp.is_multiple_of(SLOT) && c.ebp >= c.esp;
    if let Some([ebp, eip]) = if chained { values::<u32, 2>(c.ebp) } else { None } {
        c.esp = c.ebp.wrapping_add(2 * SLOT);
        (c.ebp, c.eip) = (ebp, eip);
    } else {
        c.eip = 0;
    }
    p.write(c);
}

/// The address `ctx`'s function returns to: one frame unwound on a copy.
pub fn return_address(ctx: u64, first: bool) -> u64 {
    let mut copy = GuestPtr::<Context>::new(ctx).read();
    unwind(ptr::addr_of(&mut copy), first);
    copy.eip.into()
}
