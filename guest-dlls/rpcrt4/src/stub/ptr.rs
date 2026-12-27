//! The stub interpreter's assembly (D967) and the one `unsafe` call into it.
//!
//! - `NdrClientCall2` and `NdrClientCall3` are variadic: their entry stubs
//!   store the register arguments into the caller's home slots, so the
//!   procedure's arguments lie in memory in order, and jump to the Rust
//!   halves with the address of the first one (the stub's argument area,
//!   whose offsets the format strings give). A float argument of a
//!   variadic call is also in its integer register (Win64), so the slots
//!   hold every argument.
//! - `minwine_rpc_invoke` calls a routine with an argument area as its
//!   arguments (the first four also in XMM0 to XMM3, for float
//!   parameters) inside a frame whose exception handler catches every
//!   exception: the handler unwinds to the frame and the call returns the
//!   exception code (the server's guard around a manager routine and a
//!   dispatch function, D967).

use guest_common::field;
use nt_types::abi::ExceptionRecord;

use super::abi::*;
use crate::imports;
use crate::ptr::{GuestPtr, GuestSlice, Pod};

// SAFETY: a `#[repr(transparent)]` pointer-sized integer: no padding, and any
// bits are a value.
unsafe impl Pod for DispatchRoutine {}
// SAFETY: as above.
unsafe impl Pod for ManagerRoutine {}
// SAFETY: as above.
unsafe impl Pod for Allocate {}
// SAFETY: as above.
unsafe impl Pod for Free {}

// The impls below: each type is `#[repr(C)]` with only integer, pointer-sized,
// and byte-array fields, every padding byte of its C layout spelled as a `_pad`
// field (abi.rs asserts the sizes and offsets).

// SAFETY: as above, no padding, and every bit pattern of each field is a
// value.
unsafe impl Pod for RpcDispatchTable {}
// SAFETY: as above.
unsafe impl Pod for MidlStubDesc {}
// SAFETY: as above.
unsafe impl Pod for MidlServerInfo {}
// SAFETY: as above.
unsafe impl Pod for MidlSyntaxInfo {}
// SAFETY: as above.
unsafe impl Pod for MidlStublessProxyInfo {}
// SAFETY: as above.
unsafe impl Pod for RpcMessage {}
// SAFETY: as above.
unsafe impl Pod for RpcCallAttributesV3 {}

/// What [`invoke`] returns.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Invoked {
    pub rax: u64,
    pub xmm0: u64,
    /// The exception code, when the call raised one.
    pub code: u32,
}

#[cfg(windows)]
core::arch::global_asm!(
    // The two assembly exports (exports.def lists them).
    ".section .drectve,\"yni\"",
    ".ascii \" -export:NdrClientCall2 -export:NdrClientCall3\"",
    ".text",
    ".globl NdrClientCall2",
    ".def NdrClientCall2; .scl 2; .type 32; .endef",
    ".seh_proc NdrClientCall2",
    "NdrClientCall2:",
    "mov [rsp + 24], r8",
    "mov [rsp + 32], r9",
    "sub rsp, 40",
    ".seh_stackalloc 40",
    ".seh_endprologue",
    "lea r8, [rsp + 64]",
    "call {client2}",
    "add rsp, 40",
    "ret",
    ".seh_endproc",
    ".globl NdrClientCall3",
    ".def NdrClientCall3; .scl 2; .type 32; .endef",
    ".seh_proc NdrClientCall3",
    "NdrClientCall3:",
    "mov [rsp + 32], r9",
    "sub rsp, 40",
    ".seh_stackalloc 40",
    ".seh_endprologue",
    "lea r9, [rsp + 72]",
    "call {client3}",
    "add rsp, 40",
    "ret",
    ".seh_endproc",
    ".globl minwine_rpc_invoke",
    ".def minwine_rpc_invoke; .scl 2; .type 32; .endef",
    ".seh_proc minwine_rpc_invoke",
    "minwine_rpc_invoke:",
    "push rbp",
    ".seh_pushreg rbp",
    "push rsi",
    ".seh_pushreg rsi",
    "push rdi",
    ".seh_pushreg rdi",
    "push rbx",
    ".seh_pushreg rbx",
    "mov rbp, rsp",
    ".seh_setframe rbp, 0",
    ".seh_endprologue",
    // The result's address, in our caller's home slot for R9.
    "mov [rbp + 64], r9",
    "mov r10, rcx",
    // Room for max(count, 4) slots, RSP 16-aligned at the call.
    "mov rax, r8",
    "cmp rax, 4",
    "jae 2f",
    "mov eax, 4",
    "2:",
    "lea rax, [rax * 8 + 15]",
    "and rax, -16",
    "sub rsp, 8",
    "sub rsp, rax",
    "mov rsi, rdx",
    "mov rcx, r8",
    "mov rdi, rsp",
    "cld",
    "rep movsq",
    "mov rcx, [rsp]",
    "mov rdx, [rsp + 8]",
    "mov r8, [rsp + 16]",
    "mov r9, [rsp + 24]",
    "movq xmm0, rcx",
    "movq xmm1, rdx",
    "movq xmm2, r8",
    "movq xmm3, r9",
    "call r10",
    "mov r9, [rbp + 64]",
    "mov [r9], rax",
    "movq [r9 + 8], xmm0",
    "xor eax, eax",
    "3:",
    "lea rsp, [rbp]",
    "pop rbx",
    "pop rdi",
    "pop rsi",
    "pop rbp",
    "ret",
    // The handler unwinds to here with the exception code in EAX.
    ".globl minwine_rpc_invoke_fault",
    "minwine_rpc_invoke_fault:",
    "mov r9, [rbp + 64]",
    "mov [r9 + 16], eax",
    "mov eax, 1",
    "jmp 3b",
    ".seh_handler {handler}, @except",
    ".seh_endproc",
    client2 = sym crate::stub::client_call2,
    client3 = sym crate::stub::client_call3,
    handler = sym guard_handler,
);

unsafe extern "system" {
    fn minwine_rpc_invoke(routine: u64, args: u64, count: u64, out: *mut Invoked) -> u32;
    fn minwine_rpc_invoke_fault();
}

/// `EXCEPTION_RECORD.ExceptionFlags`: unwinding, exit unwind.
const EXCEPTION_UNWINDING: u32 = 0x2;
const EXCEPTION_EXIT_UNWIND: u32 = 0x4;
/// `ExceptionContinueSearch`.
const CONTINUE_SEARCH: u32 = 1;

/// The handler of `minwine_rpc_invoke`'s frame: any exception unwinds to
/// the frame, which returns its code.
#[cfg_attr(not(windows), allow(dead_code))] // named by the assembly, which is Windows-only
extern "system" fn guard_handler(record: GuestPtr<ExceptionRecord>, frame: u64, context: u64, _dc: u64) -> u32 {
    let code = field!(record, ExceptionRecord.exception_code).read();
    let flags = field!(record, ExceptionRecord.exception_flags).read();
    if flags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND) != 0 {
        return CONTINUE_SEARCH;
    }
    let target = minwine_rpc_invoke_fault as unsafe extern "system" fn() as usize as u64;
    imports::RtlUnwindEx(frame, target, record, u64::from(code), context, 0);
    CONTINUE_SEARCH
}

/// Call the code at `routine` with the slots `args` as its arguments; `Err`
/// with the exception code if the call raised one. The types of abi.rs call
/// it: each knows its arguments.
pub fn invoke(routine: u64, args: GuestSlice<u64>) -> Result<Invoked, u32> {
    let mut out = Invoked::default();
    // SAFETY: `minwine_rpc_invoke` copies the slots `args` onto
    // its own stack, calls `routine` with the Win64 convention, restores
    // every register the convention keeps, and writes only `out`, which
    // lives across the call; an exception in the routine unwinds to its
    // frame through `guard_handler`. The routine and the argument area are
    // the program's, called under the guest-pointer contract (D14), as
    // Windows' runtime calls a stub.
    let faulted = unsafe { minwine_rpc_invoke(routine, args.ptr().addr(), args.len() as u64, &mut out) };
    if faulted != 0 { Err(out.code) } else { Ok(out) }
}
