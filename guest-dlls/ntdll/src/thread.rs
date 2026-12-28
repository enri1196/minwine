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
use nt_types::{Ptr, SPtr};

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
//
// x86 has its own, in except32.rs (D1131).
#[cfg(all(windows, not(target_arch = "x86")))]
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
// x86 has its own, in except32.rs (D1131).
#[cfg(all(windows, not(target_arch = "x86")))]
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
    let s = stubs::NtQueryInformationThread(
        nt_types::narrow(Handle::CURRENT_THREAD.0),
        th::AM_I_LAST_THREAD,
        nt_types::narrow(addr_of(&mut last)),
        4,
        0,
    );
    if s == 0 && last != 0 {
        crate::process::RtlExitUserProcess(nt_types::NtStatus(status));
    }
    // The FLS callbacks run before `DLL_THREAD_DETACH`, and the values
    // stay until after it (D783): a detach that sets a value, as a static
    // CRT's freeing its per-thread data does, finds the thread's array
    // instead of making a new one that no thread frees.
    let fls = || ptr::GuestPtr::new(nt_types::wide(field!(ptr::this_teb(), Teb.fls_data).read()));
    crate::fls::RtlProcessFlsData(fls(), crate::fls::FLS_RUN_CALLBACKS);
    stubs::LdrShutdownThread();
    crate::fls::RtlProcessFlsData(fls(), crate::fls::FLS_FREE);
    // The thread's activation stack and the frames left on it, after
    // `DLL_THREAD_DETACH`, which may still read the context (D685).
    crate::actctx::RtlFreeThreadActivationContextStack();
    // The thread's UI-language lists (D667 item 2), as Windows' thread
    // exit frees them.
    crate::uilang::RtlCleanUpTEBLangLists();
    // Its debug object, and with it what it debugs (D1326).
    crate::debug::thread_exits();
    // The thread's heap cache goes back to the heap (D393).
    crate::heap::cache_flush();
    stubs::NtTerminateThread(nt_types::narrow(Handle::CURRENT_THREAD.0), status);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `NTSTATUS NtCreateThread(PHANDLE ThreadHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, HANDLE ProcessHandle, PCLIENT_ID
/// ClientId, PCONTEXT ThreadContext, PINITIAL_TEB InitialTeb, BOOLEAN
/// CreateSuspended)` (D1010): the thread a caller set up the way
/// `CreateThread` did before `NtCreateThreadEx`, its context starting at
/// `RtlUserThreadStart` with the start routine in RCX and its parameter in
/// RDX. That thread is made as `RtlCreateUserThread` makes one, so the
/// runtime picks its stack: `InitialTeb`'s stack and the access mask are
/// not used. Another starting context is `STATUS_NOT_SUPPORTED`; a NULL
/// context or initial TEB is `STATUS_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateThread(
    handle: Ptr,
    _access: u32,
    _attributes: Ptr,
    process: SPtr,
    client_id: Ptr,
    context: Ptr,
    initial_teb: Ptr,
    suspended: u8,
) -> u32 {
    let _attributes = nt_types::wide(_attributes);
    let handle = nt_types::wide(handle);
    let process = nt_types::wide_s(process);
    let client_id = nt_types::wide(client_id);
    let context = nt_types::wide(context);
    let initial_teb = nt_types::wide(initial_teb);
    body_NtCreateThread(handle, _access, _attributes, process, client_id, context, initial_teb, suspended)
}

/// `NtCreateThread` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtCreateThread(
    handle: u64,
    _access: u32,
    _attributes: u64,
    process: u64,
    client_id: u64,
    context: u64,
    initial_teb: u64,
    suspended: u8,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtCreateThread(handle, _access, _attributes, process, client_id, context, initial_teb, suspended)
}

/// The body `NtCreateThread` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtCreateThread(
    handle: u64,
    _access: u32,
    _attributes: u64,
    process: u64,
    client_id: u64,
    context: u64,
    initial_teb: u64,
    suspended: u8,
) -> u32 {
    if context == 0 || initial_teb == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    // The x86 `CONTEXT` calls are not there yet (D1131).
    #[cfg(target_arch = "x86")]
    {
        let _ = (handle, process, client_id, suspended);
        NtStatus::NOT_SUPPORTED.to_raw()
    }
    #[cfg(not(target_arch = "x86"))]
    {
        let c = ptr::read_context(context);
        if c.rip != ptr::rtl_user_thread_start() {
            return NtStatus::NOT_SUPPORTED.to_raw();
        }
        if handle == 0 {
            return NtStatus::ACCESS_VIOLATION.to_raw();
        }
        RtlCreateUserThread(process, 0, suspended, 0, 0, 0, c.rcx, c.rdx, handle, client_id)
    }
}

/// `NTSTATUS NtCreateWorkerFactory(PHANDLE WorkerFactoryHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, HANDLE
/// CompletionPortHandle, HANDLE WorkerProcessHandle, PVOID StartRoutine,
/// PVOID StartParameter, ULONG MaxThreadCount, SIZE_T StackReserve, SIZE_T
/// StackCommit)` (D1010): there are no worker factory objects; the thread
/// pool runs on minwine's own (pool.rs). `STATUS_NOT_IMPLEMENTED`.
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateWorkerFactory(
    _handle: Ptr,
    _access: u32,
    _attributes: Ptr,
    _port: SPtr,
    _process: SPtr,
    _start: Ptr,
    _parameter: Ptr,
    _max_threads: u32,
    _reserve: Ptr,
    _commit: Ptr,
) -> u32 {
    let _handle = nt_types::wide(_handle);
    let _attributes = nt_types::wide(_attributes);
    let _port = nt_types::wide_s(_port);
    let _process = nt_types::wide_s(_process);
    let _start = nt_types::wide(_start);
    let _parameter = nt_types::wide(_parameter);
    let _reserve = nt_types::wide(_reserve);
    let _commit = nt_types::wide(_commit);
    body_NtCreateWorkerFactory(
        _handle,
        _access,
        _attributes,
        _port,
        _process,
        _start,
        _parameter,
        _max_threads,
        _reserve,
        _commit,
    )
}

/// `NtCreateWorkerFactory` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtCreateWorkerFactory(
    _handle: u64,
    _access: u32,
    _attributes: u64,
    _port: u64,
    _process: u64,
    _start: u64,
    _parameter: u64,
    _max_threads: u32,
    _reserve: u64,
    _commit: u64,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtCreateWorkerFactory(
        _handle,
        _access,
        _attributes,
        _port,
        _process,
        _start,
        _parameter,
        _max_threads,
        _reserve,
        _commit,
    )
}

/// The body `NtCreateWorkerFactory` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtCreateWorkerFactory(
    _handle: u64,
    _access: u32,
    _attributes: u64,
    _port: u64,
    _process: u64,
    _start: u64,
    _parameter: u64,
    _max_threads: u32,
    _reserve: u64,
    _commit: u64,
) -> u32 {
    NtStatus::NOT_IMPLEMENTED.to_raw()
}

/// `NTSTATUS DbgUiIssueRemoteBreakin(HANDLE Process)` (D1010): a thread in
/// `Process` that starts at `DbgUiRemoteBreakin`, with one page of stack
/// committed; its handle is closed. Only the current process has threads
/// here, so another process's handle fails as `NtCreateThreadEx` fails it.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiIssueRemoteBreakin(process: SPtr) -> u32 {
    let process = nt_types::wide_s(process);
    RtlCreateUserThread(
        nt_types::narrow(process),
        0,
        0,
        0,
        0,
        0x1000,
        nt_types::narrow(ptr::dbg_ui_remote_breakin()),
        0,
        0,
        0,
    )
}

/// `NTSTATUS RtlpQueryProcessDebugInformationRemote(PRTL_DEBUG_INFORMATION
/// Buffer)` (D1010): the start routine of the thread a debugger injects to
/// fill a debug-information buffer. minwine has no
/// `RtlQueryProcessDebugInformation`, so the thread ends with
/// `STATUS_NOT_IMPLEMENTED` and fills nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpQueryProcessDebugInformationRemote(_buffer: Ptr) -> ! {
    RtlExitUserThread(NtStatus::NOT_IMPLEMENTED.to_raw())
}

/// `NTSTATUS RtlCreateUserThread(HANDLE Process, PSECURITY_DESCRIPTOR ThreadSecurityDescriptor,
/// BOOLEAN CreateSuspended, ULONG ZeroBits, SIZE_T MaximumStackSize, SIZE_T CommittedStackSize,
/// PUSER_THREAD_START_ROUTINE StartAddress, PVOID Parameter, PHANDLE ThreadHandle,
/// PCLIENT_ID ClientId)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserThread(
    process: SPtr,
    _security: Ptr,
    suspended: u8,
    zero_bits: u32,
    max_stack: Ptr,
    commit_stack: Ptr,
    start: Ptr,
    parameter: Ptr,
    handle_out: Ptr,
    client_id: Ptr,
) -> u32 {
    let process = nt_types::wide_s(process);
    let _security = nt_types::wide(_security);
    let max_stack = nt_types::wide(max_stack);
    let commit_stack = nt_types::wide(commit_stack);
    let start = nt_types::wide(start);
    let parameter = nt_types::wide(parameter);
    let handle_out = nt_types::wide(handle_out);
    let client_id = nt_types::wide(client_id);
    // The caller's `CLIENT_ID` is filled in by the host (D689).
    let mut list = PsAttributeList {
        total_length: nt_types::narrow(size_of::<PsAttributeList<1>>() as u64),
        attributes: [PsAttribute {
            attribute: nt_types::narrow(th::ATTRIBUTE_CLIENT_ID),
            size: nt_types::narrow(nt_types::sync::CLIENT_ID_SIZE as u64),
            value: nt_types::narrow(client_id),
            return_length: 0,
        }],
    };
    let attributes = if client_id != 0 { addr_of(&mut list) } else { 0 };
    let mut h = 0u64;
    let flags = if suspended != 0 { th::CREATE_SUSPENDED } else { 0 };
    let s = stubs::NtCreateThreadEx(
        nt_types::narrow(addr_of(&mut h)),
        th::ALL_ACCESS,
        0,
        nt_types::narrow(process),
        nt_types::narrow(start),
        nt_types::narrow(parameter),
        flags,
        nt_types::narrow(zero_bits as u64),
        nt_types::narrow(commit_stack),
        nt_types::narrow(max_stack),
        nt_types::narrow(attributes),
    );
    if s != 0 {
        return s;
    }
    if handle_out != 0 {
        ptr::write_ptr(handle_out, h);
    } else {
        stubs::NtClose(nt_types::narrow(h));
    }
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlDelayExecution(BOOLEAN Alertable, PLARGE_INTEGER DelayInterval)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDelayExecution(alertable: u8, interval: Ptr) -> u32 {
    let interval = nt_types::wide(interval);
    stubs::NtDelayExecution(alertable, nt_types::narrow(interval))
}

/// `BOOLEAN RtlIsCurrentThreadAttachExempt(VOID)`: whether the thread was
/// created without thread notifications. Not recorded: FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCurrentThreadAttachExempt() -> u8 {
    0
}
