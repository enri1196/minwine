//! One frame of `StackWalk64` on x64 (D774): the unwind data, found by ntdll
//! and followed here, in any thread's stack (D1358). ntdll's own
//! `RtlVirtualUnwind` reads the calling thread's alone. The 32-bit
//! dbghelp.dll's is `walk32.rs`.

use core::ops::Range;

use guest_common::field;
use guest_common::handle::HModule;
pub use nt_types::abi::Context;
pub use nt_types::abi::RuntimeFunction as FunctionEntry;
use nt_types::abi::{StackFrame64, Teb};
use nt_types::wide;
use pe_core::image::{ImageNtHeaders64, ImageOptionalHeader64};
use rtl::unwind::{self, Memory, UNW_FLAG_NHANDLER};

use crate::address::Address;
use crate::imports;
use crate::ptr::{GuestPtr, read_bytes_into, start_of_mut, this_teb};

/// `IMAGE_FILE_MACHINE_AMD64`.
pub const MACHINE: u32 = 0x8664;

/// What a frame shows of its context.
pub struct Registers {
    pub pc: Address,
    pub stack: Address,
    pub frame: Address,
}

/// x64's walk needs the CONTEXT (Learn): there is none to make.
pub fn from_frame(_frame: &StackFrame64) -> Option<Context> {
    None
}

pub fn registers(c: &Context) -> Registers {
    Registers { pc: Address::new(c.rip), stack: Address::new(c.rsp), frame: Address::new(c.rbp) }
}

/// The `RUNTIME_FUNCTION` covering `pc`, or NULL, and its image.
fn lookup(pc: GuestPtr<u8>) -> (GuestPtr<FunctionEntry>, HModule) {
    let mut image = HModule::NULL;
    let function = imports::RtlLookupFunctionEntry(pc, GuestPtr::of(&mut image), 0);
    (function, image)
}

/// The `RUNTIME_FUNCTION` covering `pc`, or NULL.
pub fn function_entry(pc: Address) -> GuestPtr<FunctionEntry> {
    pc.place().map_or(GuestPtr::null(), |pc| lookup(pc).0)
}

/// The program's memory, as the unwinder reads it: a read that fails ends the
/// walk. What is known to be there is read directly, the rest with a system
/// call for each read ([`imports::read_memory`]).
struct Program {
    /// The calling thread's stack, down to its lowest committed page.
    stack: Range<u64>,
    /// The image of the function; empty for a function that is in none.
    image: Range<u64>,
}

impl Program {
    fn around(pc: GuestPtr<u8>) -> Program {
        let teb = this_teb();
        let stack = wide(field!(teb, Teb.stack_limit).read())..wide(field!(teb, Teb.stack_base).read());
        let mut image = HModule::NULL;
        imports::RtlPcToFileHeader(pc, GuestPtr::of(&mut image));
        let headers = if image.is_null() { GuestPtr::null() } else { imports::RtlImageNtHeader(image) };
        let size = if headers.is_null() {
            0
        } else {
            field!(field!(headers, ImageNtHeaders64.optional_header), ImageOptionalHeader64.size_of_image).read()
        };
        Program { stack, image: image.wide()..image.wide() + u64::from(size) }
    }
}

impl Memory for Program {
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        let Some(end) = at.checked_add(out.len() as u64) else { return false };
        let from = GuestPtr::new(at);
        if [&self.stack, &self.image].iter().any(|known| at >= known.start && end <= known.end) {
            read_bytes_into(from, out);
            return true;
        }
        imports::read_memory(from, start_of_mut(out), out.len())
    }

    fn write(&mut self, _at: u64, _bytes: &[u8]) -> bool {
        false
    }
}

/// Unwind `c` one frame: through its function's unwind data, or as a leaf (the
/// return address at RSP). `first`: the thread is at this frame's instruction,
/// not in a call it made. Where that cannot be read the stack ends (RIP 0).
pub fn unwind(c: &mut Context, _first: bool) {
    let pc = GuestPtr::new(c.rip);
    let (function, image) = lookup(pc);
    let memory = Program::around(pc);
    let done = if function.is_null() {
        unwind::read_u64(&memory, c.rsp).map(|caller| {
            c.rip = caller;
            c.rsp = c.rsp.wrapping_add(8);
        })
    } else {
        unwind::read_value(&memory, function.addr())
            .and_then(|f| unwind::virtual_unwind(&memory, UNW_FLAG_NHANDLER, image.wide(), c.rip, f, c, None))
            .map(drop)
    };
    if done.is_err() {
        c.rip = 0;
    }
}
