//! One frame of `StackWalk64` on x64 (D774): the unwind data, through
//! ntdll. The 32-bit dbghelp.dll's is `walk32.rs`.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
pub use nt_types::abi::Context;

use crate::imports;

/// `IMAGE_FILE_MACHINE_AMD64`.
pub const MACHINE: u32 = 0x8664;

/// What a frame shows of its context.
pub struct Registers {
    pub pc: u64,
    pub stack: u64,
    pub frame: u64,
}

/// x64's walk needs the CONTEXT (Learn): there is none to make.
pub fn from_frame(_own: &mut Context, _pc: u64, _stack: u64, _frame: u64) -> bool {
    false
}

pub fn registers(ctx: u64) -> Registers {
    let c = GuestPtr::<Context>::new(ctx);
    Registers {
        pc: field!(c, Context.rip).read(),
        stack: field!(c, Context.rsp).read(),
        frame: field!(c, Context.rbp).read(),
    }
}

/// The `RUNTIME_FUNCTION` covering `pc`, or NULL.
pub fn function_entry(pc: u64) -> u64 {
    let mut base = 0u64;
    imports::RtlLookupFunctionEntry(pc, addr_of(&mut base), 0)
}

/// Unwind `ctx` (the program's CONTEXT) one frame: through its function's
/// unwind data, or as a leaf (the return address at RSP). `first`: the
/// thread is at this frame's instruction, not in a call it made.
pub fn unwind(ctx: u64, _first: bool) {
    let c = GuestPtr::<Context>::new(ctx);
    let pc = field!(c, Context.rip).read();
    let mut base = 0u64;
    let function = imports::RtlLookupFunctionEntry(pc, addr_of(&mut base), 0);
    if function == 0 {
        let rsp = field!(c, Context.rsp).read();
        field!(c, Context.rip).write(ptr::read_u64(rsp));
        field!(c, Context.rsp).write(rsp.wrapping_add(8));
        return;
    }
    let (mut data, mut frame) = (0u64, 0u64);
    imports::RtlVirtualUnwind(0, base, pc, function, ctx, addr_of(&mut data), addr_of(&mut frame), 0);
}

/// The address `ctx`'s function returns to: one frame unwound on a copy.
pub fn return_address(ctx: u64, first: bool) -> u64 {
    let mut copy = Context::default();
    ptr::copy(addr_of(&mut copy), ctx, size_of::<Context>() as u64);
    unwind(addr_of(&mut copy), first);
    copy.rip
}
