//! Threads in ntdll (M6, D71, D75): where every thread starts and how it
//! ends.
//!
//! - `RtlUserThreadStart` (assembly, with the `__except` that ends every
//!   thread, M7): the runtime enters every thread here, the main one
//!   included, with the start routine and its argument. kernel32's
//!   `BaseThreadInitThunk` calls the routine (D1642), and the routine's
//!   return value goes to [`RtlExitUserThread`].
//! - `minwine_call_from_host` (assembly, D1642): what every other call from
//!   the runtime into guest code goes through.
//! - [`RtlExitUserThread`]: the last thread ends the process
//!   (`RtlExitUserProcess`, with `DLL_PROCESS_DETACH`); any other runs its
//!   FLS callbacks, `LdrShutdownThread` (`DLL_THREAD_DETACH`, TLS), frees
//!   its FLS values (D783), `RtlFreeThreadActivationContextStack` (D685),
//!   `RtlCleanUpTEBLangLists` and `NtTerminateThread(-2)`.
//! - [`RtlCreateUserThread`]: over `NtCreateThreadEx`.
//! - `RtlUserFiberStart` (assembly, D795): where a fiber kernelbase made
//!   starts, with the same `__except` as a thread.

use core::ffi::c_void;
use core::mem::size_of;
use core::sync::atomic::{AtomicUsize, Ordering};

use guest_common::field;
use guest_common::handle::Handle;
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::Context;
#[cfg(target_arch = "x86")]
use nt_types::abi::Context32 as Context;
use nt_types::abi::{ClientId, ObjectAttributes, PsAttribute, PsAttributeList, Teb};
use nt_types::sync::thread as th;
use nt_types::{NtStatus, Ptr, narrow};

use crate::except::Code;
use crate::ownhandle::OwnedHandle;
use crate::ptr::{self, FnPtr, GuestPtr};
use crate::stubs;
use crate::userproc::InitialTeb;

/// `PUSER_THREAD_START_ROUTINE`.
pub(crate) type ThreadStart = extern "system" fn(parameter: GuestPtr<c_void>) -> NtStatus;

// `VOID RtlUserThreadStart(PTHREAD_START_ROUTINE Function, PVOID Parameter)`:
// have kernel32's `BaseThreadInitThunk` call the start routine and end the
// thread with its result ([`INIT_THUNK`]; without a kernel32 this does so
// itself), inside the `__except` that ends every thread (D79): its handler,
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
    mov rax, qword ptr [rip + {thunk}]
    test rax, rax
    jz 1f
    mov r8, rdx
    mov rdx, rcx
    xor ecx, ecx
    call rax
    ud2
1:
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
    thunk = sym INIT_THUNK,
    starting = sym crate::except::PROCESS_STARTING,
);

// `minwine_call_from_host`: minwine's private code, no Windows API (D1642).
// The runtime calls a function of the program's or of a DLL's from outside
// guest code (`sys::entry`), where Windows has ntdll call it: this makes the
// function's return address one in ntdll. The runtime jumps here with this
// frame made, the arguments in it and in the registers, and the function in RAX;
// the word above the frame, where a caller's address would be, is zero, which
// ends a walk of the stack. The gate page's second word is where the runtime
// goes on. The `nop` keeps the return address off the `jmp`, which an unwinder
// would take for the end of an epilogue.
#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine_call_from_host
    .def minwine_call_from_host; .scl 2; .type 32; .endef
    .p2align 4
minwine_call_from_host:
    .seh_proc minwine_call_from_host
    .seh_stackalloc {frame}
    .seh_endprologue
    call rax
    nop
    jmp qword ptr [{return_slot}]
    .seh_endproc

    .section .drectve,"yni"
    .ascii " -export:minwine_call_from_host"
"#,
    frame = const nt_types::layout::HOST_CALL_FRAME - 8,
    return_slot = const nt_types::layout::HOST_RETURN_SLOT,
);

/// kernel32's `BaseThreadInitThunk`, 0 while there is no kernel32.
pub(crate) static INIT_THUNK: AtomicUsize = AtomicUsize::new(0);

/// `VOID minwine_thread_init_thunk(PVOID Thunk)`: minwine's private export, no
/// Windows API (D1642). kernel32 gives its `BaseThreadInitThunk` when it is
/// loaded, for every thread that starts from then on, and NULL when it is
/// unloaded.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_thread_init_thunk(thunk: GuestPtr<Code>) {
    INIT_THUNK.store(thunk.addr() as usize, Ordering::Release); // raw-address: only the assembly calls it.
}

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
pub extern "system" fn RtlExitUserThread(status: NtStatus) -> ! {
    let mut last = 0u32;
    let out = GuestPtr::of(&mut last).cast();
    let s = stubs::NtQueryInformationThread(Handle::CURRENT_THREAD, th::AM_I_LAST_THREAD, out, 4, GuestPtr::null());
    if s == NtStatus::SUCCESS && last != 0 {
        crate::process::RtlExitUserProcess(status);
    }
    // The FLS callbacks run before `DLL_THREAD_DETACH`, and the values
    // stay until after it (D783): a detach that sets a value, as a static
    // CRT's freeing its per-thread data does, finds the thread's array
    // instead of making a new one that no thread frees.
    let fls = || GuestPtr::new(nt_types::wide(field!(ptr::this_teb(), Teb.fls_data).read())); // raw-address: the TEB's layout has numbers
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
    stubs::NtTerminateThread(Handle::CURRENT_THREAD, status);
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
    handle: GuestPtr<Handle>,
    _access: u32,
    _attributes: GuestPtr<ObjectAttributes>,
    process: Handle,
    client_id: GuestPtr<ClientId>,
    context: GuestPtr<Context>,
    initial_teb: GuestPtr<InitialTeb>,
    suspended: u8,
) -> NtStatus {
    create_from_context(handle, process, client_id, context, initial_teb, suspended)
}

/// `NtCreateThread` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtCreateThread(
    handle: GuestPtr<Handle>,
    _access: u32,
    _attributes: GuestPtr<ObjectAttributes>,
    process: Handle,
    client_id: GuestPtr<ClientId>,
    context: GuestPtr<Context>,
    initial_teb: GuestPtr<InitialTeb>,
    suspended: u8,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    create_from_context(handle, process, client_id, context, initial_teb, suspended)
}

/// What `NtCreateThread` and its raw entry do.
#[inline(always)]
fn create_from_context(
    handle: GuestPtr<Handle>,
    process: Handle,
    client_id: GuestPtr<ClientId>,
    context: GuestPtr<Context>,
    initial_teb: GuestPtr<InitialTeb>,
    suspended: u8,
) -> NtStatus {
    if context.is_null() || initial_teb.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    // The x86 `CONTEXT` calls are not there yet (D1131).
    #[cfg(target_arch = "x86")]
    {
        let _ = (handle, process, client_id, suspended);
        NtStatus::NOT_SUPPORTED
    }
    #[cfg(not(target_arch = "x86"))]
    {
        let c = context.read();
        let begin = ptr::rtl_user_thread_start().addr(); // raw-address: a register's value
        if c.rip != begin {
            return NtStatus::NOT_SUPPORTED;
        }
        if handle.is_null() {
            return NtStatus::ACCESS_VIOLATION;
        }
        let (start, parameter) = (FnPtr::new(c.rcx), GuestPtr::new(c.rdx)); // raw-address: registers
        RtlCreateUserThread(process, GuestPtr::null(), suspended, 0, 0, 0, start, parameter, handle, client_id)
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
    _handle: GuestPtr<Handle>,
    _access: u32,
    _attributes: GuestPtr<ObjectAttributes>,
    _port: Handle,
    _process: Handle,
    _start: FnPtr<ThreadStart>,
    _parameter: GuestPtr<c_void>,
    _max_threads: u32,
    _reserve: usize,
    _commit: usize,
) -> NtStatus {
    NtStatus::NOT_IMPLEMENTED
}

/// `NtCreateWorkerFactory` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtCreateWorkerFactory(
    _handle: GuestPtr<Handle>,
    _access: u32,
    _attributes: GuestPtr<ObjectAttributes>,
    _port: Handle,
    _process: Handle,
    _start: FnPtr<ThreadStart>,
    _parameter: GuestPtr<c_void>,
    _max_threads: u32,
    _reserve: usize,
    _commit: usize,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    NtStatus::NOT_IMPLEMENTED
}

/// `NTSTATUS DbgUiIssueRemoteBreakin(HANDLE Process)` (D1010): a thread in
/// `Process` that starts at `DbgUiRemoteBreakin`, with one page of stack
/// committed; its handle is closed. Only the current process has threads
/// here, so another process's handle fails as `NtCreateThreadEx` fails it.
#[unsafe(no_mangle)]
pub extern "system" fn DbgUiIssueRemoteBreakin(process: Handle) -> NtStatus {
    let start = ptr::dbg_ui_remote_breakin();
    let nothing = GuestPtr::null();
    RtlCreateUserThread(process, nothing, 0, 0, 0, 0x1000, start, nothing, GuestPtr::null(), GuestPtr::null())
}

/// `NTSTATUS RtlpQueryProcessDebugInformationRemote(PRTL_DEBUG_INFORMATION
/// Buffer)` (D1010): the start routine of the thread a debugger injects to
/// fill a debug-information buffer. minwine has no
/// `RtlQueryProcessDebugInformation`, so the thread ends with
/// `STATUS_NOT_IMPLEMENTED` and fills nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpQueryProcessDebugInformationRemote(_buffer: GuestPtr<c_void>) -> ! {
    RtlExitUserThread(NtStatus::NOT_IMPLEMENTED)
}

/// `NTSTATUS RtlCreateUserThread(HANDLE Process, PSECURITY_DESCRIPTOR ThreadSecurityDescriptor,
/// BOOLEAN CreateSuspended, ULONG ZeroBits, SIZE_T MaximumStackSize, SIZE_T CommittedStackSize,
/// PUSER_THREAD_START_ROUTINE StartAddress, PVOID Parameter, PHANDLE ThreadHandle,
/// PCLIENT_ID ClientId)`: without a place for the handle it is closed, and also if
/// that place cannot be written. The thread runs then all the same, and the ids come
/// after the handle (native runs A31 and A32).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlCreateUserThread(
    process: Handle,
    _security: GuestPtr<c_void>,
    suspended: u8,
    zero_bits: u32,
    max_stack: usize,
    commit_stack: usize,
    start: FnPtr<ThreadStart>,
    parameter: GuestPtr<c_void>,
    handle_out: GuestPtr<Handle>,
    client_id: GuestPtr<ClientId>,
) -> NtStatus {
    let mut ids = ClientId::default();
    let mut list = PsAttributeList {
        total_length: size_of::<PsAttributeList<1>>() as Ptr, // raw-address: a size, as wide as a pointer
        attributes: [PsAttribute {
            attribute: narrow(th::ATTRIBUTE_CLIENT_ID),
            size: size_of::<ClientId>() as Ptr, // raw-address: a size, as wide as a pointer
            value: GuestPtr::of(&mut ids).arg(),
            return_length: 0,
        }],
    };
    let flags = if suspended != 0 { th::CREATE_SUSPENDED } else { 0 };
    let thread = OwnedHandle::made(|out| {
        stubs::NtCreateThreadEx(
            out,
            th::ALL_ACCESS,
            GuestPtr::null(),
            process,
            start,
            parameter,
            flags,
            zero_bits as usize,
            commit_stack,
            max_stack,
            GuestPtr::of(&mut list),
        )
    });
    let thread = match thread {
        Ok(thread) => thread,
        Err(status) => return status,
    };
    if handle_out.is_null() {
        // Before the ids are written, which may raise.
        drop(thread);
    } else {
        let (thread, ()) = ptr::keeping(thread, |thread| handle_out.write(thread.get()));
        thread.into_raw();
    }
    if !client_id.is_null() {
        client_id.write(ids);
    }
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlDelayExecution(BOOLEAN Alertable, PLARGE_INTEGER DelayInterval)`: a bad
/// place raises here (native run A31), where `NtDelayExecution` has a status.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDelayExecution(alertable: u8, interval: GuestPtr<i64>) -> NtStatus {
    let mut interval = interval.read_once();
    stubs::NtDelayExecution(alertable, GuestPtr::of(&mut interval))
}

/// `BOOLEAN RtlIsCurrentThreadAttachExempt(VOID)`: whether the thread was
/// created without thread notifications. Not recorded: FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCurrentThreadAttachExempt() -> u8 {
    0
}
