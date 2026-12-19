//! Threads in ntdll (M6, D71, D75): where every thread starts and how it
//! ends.
//!
//! - `RtlUserThreadStart` (assembly, with the `__except` that ends every
//!   thread, M7): the runtime enters every thread here, the main one
//!   included, with the start routine and its argument. The routine's
//!   return value goes to [`RtlExitUserThread`].
//! - [`RtlExitUserThread`]: the last thread ends the process
//!   (`RtlExitUserProcess`, with `DLL_PROCESS_DETACH`); any other runs its
//!   FLS callbacks, `LdrShutdownThread` (`DLL_THREAD_DETACH`, TLS), frees
//!   its FLS values (D783), `RtlFreeThreadActivationContextStack` (D685),
//!   `RtlCleanUpTEBLangLists` and `NtTerminateThread(-2)`.
//! - [`RtlCreateUserThread`]: over `NtCreateThreadEx`.
//! - `RtlUserFiberStart` (assembly, D795): where a fiber kernelbase made
//!   starts, with the same `__except` as a thread.

use core::mem::size_of;

use guest_common::field;
use nt_types::abi::{PsAttribute, PsAttributeList, Teb};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};

use crate::ptr::{self, addr_of};
use crate::stubs;

// `VOID RtlUserThreadStart(PTHREAD_START_ROUTINE Function, PVOID Parameter)`:
// call the start routine and end the thread with its result, inside the
// `__except` that ends every thread (D79): its handler,
// `except::thread_start_handler`, ends the process from the search phase,
// so nothing is unwound (D84).
//
// It takes the stack as it finds it (D792): the runtime enters it by a
// call (RSP 8 below a 16-byte boundary), but a program that set a
// not-yet-started thread's context may give any RSP; Windows' alignment
// for that context is inferred, not observed. RBP keeps the entry RSP,
// so the unwind information holds whatever the `and` drops.
//
// The first thread to get here ends the process's start-up for the
// function lookup (`except::PROCESS_STARTING`, D981): the main thread comes
// here once the loader has initialized every module and run the exe's TLS
// callbacks, and no other thread runs guest code before the loader lock
// is free.
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl RtlUserThreadStart
    .def RtlUserThreadStart; .scl 2; .type 32; .endef
    .p2align 4
RtlUserThreadStart:
    .seh_proc RtlUserThreadStart
    .seh_handler {handler}, @except
    push rbp
    .seh_pushreg rbp
    mov rbp, rsp
    .seh_setframe rbp, 0
    .seh_endprologue
    mov byte ptr [rip + {starting}], 0
    and rsp, -16
    sub rsp, 0x20
    mov rax, rcx
    mov rcx, rdx
    call rax
    mov ecx, eax
    call {exit_thread}
    ud2
    .seh_endproc

    // rustc exports only Rust items (D12).
    .section .drectve,"yni"
    .ascii " -export:RtlUserThreadStart"
"#,
    handler = sym crate::except::thread_start_handler,
    exit_thread = sym RtlExitUserThread,
    starting = sym crate::except::PROCESS_STARTING,
);

// `RtlUserFiberStart`: where a fiber that kernelbase's `CreateFiberEx`
// made starts, the first time `SwitchToFiber` switches to it (D795). The
// name is Windows' ntdll export; its interface there is not documented
// and not observed, so the entry is minwine's own: `SwitchToFiber` jumps
// here with RSP 8 below a 16-byte boundary (as after a call, the "return
// address" a zero at the top of the fiber's stack), R12 the start routine
// and R13 its parameter. The frame has `RtlUserThreadStart`'s `__except`
// (D79), so an exception no handler on the fiber takes reaches the
// unhandled-exception filter as on a thread's own stack. A start routine
// that returns ends the thread (Learn, "Fibers": "If your fiber function
// returns, the thread running the fiber exits."), with exit code 0
// whatever the routine left in RAX (native run 48656215886, D799: a
// routine returning 0x77 ended its thread with 0).
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl RtlUserFiberStart
    .def RtlUserFiberStart; .scl 2; .type 32; .endef
    .p2align 4
RtlUserFiberStart:
    .seh_proc RtlUserFiberStart
    .seh_handler {handler}, @except
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rcx, r13
    call r12
    xor ecx, ecx
    call {exit_thread}
    ud2
    .seh_endproc

    // rustc exports only Rust items (D12).
    .section .drectve,"yni"
    .ascii " -export:RtlUserFiberStart"
"#,
    handler = sym crate::except::thread_start_handler,
    exit_thread = sym RtlExitUserThread,
);

/// `VOID RtlExitUserThread(NTSTATUS ExitStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlExitUserThread(status: u32) -> ! {
    let mut last = 0u32;
    let s = stubs::NtQueryInformationThread(Handle::CURRENT_THREAD.0, th::AM_I_LAST_THREAD, addr_of(&mut last), 4, 0);
    if s == 0 && last != 0 {
        crate::process::RtlExitUserProcess(status);
    }
    // The FLS callbacks run before `DLL_THREAD_DETACH`, and the values
    // stay until after it (D783): a detach that sets a value, as a static
    // CRT's freeing its per-thread data does, finds the thread's array
    // instead of making a new one that no thread frees.
    let fls = field!(ptr::this_teb(), Teb.fls_data);
    crate::fls::RtlProcessFlsData(fls.read(), crate::fls::FLS_RUN_CALLBACKS);
    stubs::LdrShutdownThread();
    crate::fls::RtlProcessFlsData(fls.read(), crate::fls::FLS_FREE);
    // The thread's activation stack and the frames left on it, after
    // `DLL_THREAD_DETACH`, which may still read the context (D685).
    crate::actctx::RtlFreeThreadActivationContextStack();
    // The thread's UI-language lists (D667 item 2), as Windows' thread
    // exit frees them.
    crate::uilang::RtlCleanUpTEBLangLists();
    // The thread's heap cache goes back to the heap (D393).
    crate::heap::cache_flush();
    stubs::NtTerminateThread(Handle::CURRENT_THREAD.0, status);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `NTSTATUS RtlCreateUserThread(HANDLE Process, PSECURITY_DESCRIPTOR ThreadSecurityDescriptor,
/// BOOLEAN CreateSuspended, ULONG ZeroBits, SIZE_T MaximumStackSize, SIZE_T CommittedStackSize,
/// PUSER_THREAD_START_ROUTINE StartAddress, PVOID Parameter, PHANDLE ThreadHandle,
/// PCLIENT_ID ClientId)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserThread(
    process: u64,
    _security: u64,
    suspended: u8,
    zero_bits: u32,
    max_stack: u64,
    commit_stack: u64,
    start: u64,
    parameter: u64,
    handle_out: u64,
    client_id: u64,
) -> u32 {
    // The caller's `CLIENT_ID` is filled in by the host (D689).
    let mut list = PsAttributeList {
        total_length: size_of::<PsAttributeList<1>>() as u64,
        attributes: [PsAttribute {
            attribute: th::ATTRIBUTE_CLIENT_ID,
            size: nt_types::sync::CLIENT_ID_SIZE as u64,
            value: client_id,
            return_length: 0,
        }],
    };
    let attributes = if client_id != 0 { addr_of(&mut list) } else { 0 };
    let mut h = 0u64;
    let flags = if suspended != 0 { th::CREATE_SUSPENDED } else { 0 };
    let s = stubs::NtCreateThreadEx(
        addr_of(&mut h),
        th::ALL_ACCESS,
        0,
        process,
        start,
        parameter,
        flags,
        zero_bits as u64,
        commit_stack,
        max_stack,
        attributes,
    );
    if s != 0 {
        return s;
    }
    if handle_out != 0 {
        ptr::write_u64(handle_out, h);
    } else {
        stubs::NtClose(h);
    }
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlDelayExecution(BOOLEAN Alertable, PLARGE_INTEGER DelayInterval)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDelayExecution(alertable: u8, interval: u64) -> u32 {
    stubs::NtDelayExecution(alertable, interval)
}

/// `BOOLEAN RtlIsCurrentThreadAttachExempt(VOID)`: whether the thread was
/// created without thread notifications. Not recorded: FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCurrentThreadAttachExempt() -> u8 {
    0
}
