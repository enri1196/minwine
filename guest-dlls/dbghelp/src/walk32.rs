//! One frame of `StackWalk64` for `IMAGE_FILE_MACHINE_I386` (D1137): the
//! chain of saved EBPs. A function compiled without a frame pointer is
//! skipped with its caller's frame (Windows reads its FPO data or PDB,
//! which minwine does not). Where the thread itself is, which can be anywhere
//! in a function, the instruction there tells whether its frame is not built
//! yet or already gone (D1193).

use guest_common::handle::HModule;
pub use nt_types::abi::Context32 as Context;
use nt_types::abi::StackFrame64;

use crate::address::Address;
use crate::imports;
use crate::ptr::{GuestPtr, Pod};

/// `IMAGE_FILE_MACHINE_I386`.
pub const MACHINE: u32 = 0x14c;

/// `FPO_DATA`, which is not read.
pub struct FunctionEntry;

/// A frame's two slots: the caller's EBP, then the return address.
const SLOT: u32 = size_of::<u32>() as u32;

/// What a frame shows of its context.
pub struct Registers {
    pub pc: Address,
    pub stack: Address,
    pub frame: Address,
}

/// The registers a `STACKFRAME64` gives, for a caller without a CONTEXT; `None`
/// if one is no address of the program.
pub fn from_frame(f: &StackFrame64) -> Option<Context> {
    let at = |offset| Address::new(offset).place().map(|p| p.arg());
    Some(Context {
        eip: at(f.addr_pc.offset)?,
        esp: at(f.addr_stack.offset)?,
        ebp: at(f.addr_frame.offset)?,
        ..Context::default()
    })
}

pub fn registers(c: &Context) -> Registers {
    let at = |r: u32| Address::new(r.into());
    Registers { pc: at(c.eip), stack: at(c.esp), frame: at(c.ebp) }
}

/// x86 code has no function table: NULL (its `FPO_DATA` is not read).
pub fn function_entry(_pc: Address) -> GuestPtr<FunctionEntry> {
    GuestPtr::null()
}

/// The value at `at`, `None` where it cannot be read.
fn value<T: Pod + Default>(at: u32) -> Option<T> {
    let mut out = T::default();
    imports::read_memory(GuestPtr::new(at.into()), GuestPtr::of(&mut out).cast(), size_of::<T>()).then_some(out)
}

/// Is `pc` in a module?
fn in_a_module(pc: u32) -> bool {
    let mut base = HModule::NULL;
    !imports::RtlPcToFileHeader(GuestPtr::new(pc.into()), GuestPtr::of(&mut base)).is_null()
}

/// The caller of the function a thread is in while EBP is still, or again,
/// the caller's: before `push ebp`, between it and `mov ebp, esp`, and at the
/// `ret`. `None` where the instruction is none of these, or what would be the
/// return address is not in a module: EBP is the function's own then.
fn without_frame(c: &Context) -> Option<Context> {
    let code = value::<[u8; 3]>;
    let pushed = match code(c.eip)? {
        // push ebp; mov edi, edi, push ebp; ret; ret n
        [0x55, ..] | [0x8B, 0xFF, 0x55] | [0xC3 | 0xC2, ..] => false,
        // mov ebp, esp, in its two encodings, right after push ebp
        [0x8B, 0xEC, _] | [0x89, 0xE5, _] => code(c.eip.wrapping_sub(1))?[0] == 0x55,
        _ => return None,
    };
    let (at, ebp) = if pushed { (c.esp.wrapping_add(SLOT), value(c.esp)?) } else { (c.esp, c.ebp) };
    let eip = value(at)?;
    in_a_module(eip).then_some(Context { eip, ebp, esp: at.wrapping_add(SLOT), ..*c })
}

/// Unwind `c` one frame; `first`: the thread is at this frame's instruction,
/// not in a call it made. The chain ends (EIP 0) at an EBP that is misaligned,
/// below the stack pointer or not readable, as the outermost frames' is.
pub fn unwind(c: &mut Context, first: bool) {
    if first && let Some(caller) = without_frame(c) {
        *c = caller;
        return;
    }
    let chained = c.ebp.is_multiple_of(SLOT) && c.ebp >= c.esp;
    if let Some([ebp, eip]) = if chained { value::<[u32; 2]>(c.ebp) } else { None } {
        c.esp = c.ebp.wrapping_add(2 * SLOT);
        (c.ebp, c.eip) = (ebp, eip);
    } else {
        c.eip = 0;
    }
}
