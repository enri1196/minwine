//! One frame of `StackWalk64` for `IMAGE_FILE_MACHINE_I386` (D1119): the
//! chain of saved EBPs. A function compiled without a frame pointer is
//! skipped with its caller's frame (Windows reads its FPO data or PDB,
//! which minwine does not).

use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::Context32;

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

pub fn registers(ctx: u64) -> Registers {
    let c = GuestPtr::<Context32>::new(ctx).read();
    Registers { pc: c.eip.into(), stack: c.esp.into(), frame: c.ebp.into() }
}

/// x86 code has no function table: NULL (its `FPO_DATA` is not read).
pub fn function_entry(_pc: u64) -> u64 {
    0
}

/// The two slots at `ebp`, `None` where they cannot be read.
fn slots(ebp: u32) -> Option<[u32; 2]> {
    let mut out = [0u32; 2];
    let size = size_of_val(&out) as u64;
    let current = u64::MAX; // NtCurrentProcess()
    let st = imports::NtReadVirtualMemory(current, ebp.into(), ptr::addr_of(&mut out), size, 0);
    nt_types::NtStatus(st).is_success().then_some(out)
}

/// Unwind `ctx` (the program's CONTEXT) one frame. The chain ends (EIP 0)
/// at an EBP that is misaligned, below the stack pointer or not readable, as
/// the outermost frames' is.
pub fn unwind(ctx: u64) {
    let p = GuestPtr::<Context32>::new(ctx);
    let mut c = p.read();
    let saved = if c.ebp.is_multiple_of(SLOT) && c.ebp >= c.esp { slots(c.ebp) } else { None };
    if let Some([ebp, eip]) = saved {
        c.esp = c.ebp.wrapping_add(2 * SLOT);
        (c.ebp, c.eip) = (ebp, eip);
    } else {
        c.eip = 0;
    }
    p.write(c);
}

/// The address `ctx`'s function returns to: one frame unwound on a copy.
pub fn return_address(ctx: u64) -> u64 {
    let mut copy = GuestPtr::<Context32>::new(ctx).read();
    unwind(ptr::addr_of(&mut copy));
    copy.eip.into()
}
