//! Syscall stubs (plan §4.1). Each builds a [`RawCall`] with its arguments
//! and calls through the gate page; none issues a `syscall` instruction.
//! The `Zw*` names are aliases of the `Nt*` ones (`exports.def`).
//!
//! Argument types are the Win64 register widths: pointers and handles are
//! `u64` (guest pointers are numbers, plan §4.3), `ULONG` is `u32`,
//! `NTSTATUS` is returned as `u32`. The decoder truncates `ULONG`s again,
//! since the upper halves of their registers are undefined.

use guest_common::field;
use guest_common::ptr::{addr_of, gate_call};
use nt_types::abi::{ExceptionRecord, UserApcRecord, disposition as disp};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::ptr::{GuestPtr, call_user_apc, read_u32};

fn call(nr: Sysno, args: &[u64]) -> u32 {
    // Through the instrumentation callback, when one is set (D990).
    crate::icb::after_call(nr, gate_call(&RawCall::new(nr, args)).to_raw())
}

// `minwine_call_user_apc(ApcRoutine, ApcArgument1, ApcArgument2,
// ApcArgument3)`: the APC dispatch frame (D249, D251). It calls the routine
// with its three arguments. Its unwind information names an unwind handler
// only, `user_apc_unwind_handler`, so the search phase passes it by and an
// unwind that leaves an APC through it delivers the APCs still queued.
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine_call_user_apc
    .def minwine_call_user_apc; .scl 2; .type 32; .endef
    .p2align 4
minwine_call_user_apc:
    .seh_proc minwine_call_user_apc
    .seh_handler {unwound}, @unwind
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
    mov rcx, rdx
    mov rdx, r8
    mov r8, r9
    call rax
    nop
    add rsp, 0x28
    ret
    .seh_endproc
"#,
    unwound = sym user_apc_unwind_handler,
);

/// The user APCs of an alertable call (D249): the gate call has ended with
/// them still queued; take each, oldest first, with `MinwineNextUserApc` and
/// call `ApcRoutine(ApcArgument1, ApcArgument2, ApcArgument3)` here, on this
/// thread's stack, until none is left, including those queued meanwhile.
/// Only guest frames lie between an APC and the caller of the wait, so an
/// exception the APC does not handle unwinds this loop to a handler around
/// the wait, as on Windows. Each routine runs in `minwine_call_user_apc`'s
/// frame, whose unwind handler delivers the APCs still queued during that
/// unwind, before the handler around the wait runs (D251).
fn deliver_user_apcs() {
    call(Sysno::MinwineUserApcFrame, &[APC_FRAME_ENTER]);
    run_user_apcs();
    call(Sysno::MinwineUserApcFrame, &[APC_FRAME_LEAVE]);
}

/// `MinwineUserApcFrame(Action)` (D252): the number of APC dispatch frames on
/// this thread's stack. `ENTER` when a frame starts, `LEAVE` when it ends (in
/// its unwind handler, if an unwind ends it), and `QUERY`, which returns
/// `STATUS_SUCCESS` while a frame is on the stack.
const APC_FRAME_LEAVE: u64 = 0;
const APC_FRAME_ENTER: u64 = 1;
const APC_FRAME_QUERY: u64 = 2;

/// Take each queued user APC, oldest first, and call it in its own dispatch
/// frame, until none is left (D249, D251, D252).
pub(crate) fn run_user_apcs() {
    let mut apc = UserApcRecord::default();
    while call(Sysno::MinwineNextUserApc, &[addr_of(&mut apc)]) == NtStatus::SUCCESS.to_raw() {
        // A call into user code (D81): nothing here is held across it.
        call_user_apc(apc.routine, apc.context, apc.argument1, apc.argument2);
    }
}

/// Is an APC dispatch frame on this thread's stack (D252)? True when an
/// exception an APC did not handle is passing the search phase: the frame has
/// not been unwound, so its queued APCs have not run.
#[cfg_attr(not(windows), allow(dead_code))] // called from the exception dispatcher, which is Windows-only
pub(crate) fn user_apc_frame_active() -> bool {
    call(Sysno::MinwineUserApcFrame, &[APC_FRAME_QUERY]) == NtStatus::SUCCESS.to_raw()
}

/// The handler of `minwine_call_user_apc`'s frame (D251): an unwind passes
/// the frame, so an exception or a `longjmp` leaves an APC for a frame
/// outside the delivery loop. The APCs still queued run now, after the
/// raising APC's own termination handlers and before the target frame's
/// handler, as the native Windows run r5 showed; then the frame is left and
/// the unwind goes on. The search phase does not call it (the frame's handler
/// is `@unwind` only). With no handler anywhere nothing is unwound (D84), and
/// the queued APCs run from the thread-start handler instead (D252).
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn user_apc_unwind_handler(record: u64, _frame: u64, _context: u64, _dc: u64) -> u32 {
    let flags = field!(GuestPtr::<ExceptionRecord>::new(record), ExceptionRecord.exception_flags).read();
    if flags & ExceptionRecord::UNWIND != 0 {
        run_user_apcs();
        call(Sysno::MinwineUserApcFrame, &[APC_FRAME_LEAVE]);
    }
    disp::CONTINUE_SEARCH
}

/// An alertable wait or delay that returned `STATUS_USER_APC` calls the
/// APCs before it returns (D245, D249).
fn after_wait(status: u32) -> u32 {
    if status == NtStatus::USER_APC.to_raw() {
        deliver_user_apcs();
    }
    status
}

/// `NtGetContextThread`/`NtSetContextThread` on another thread (D792):
/// the broker answers for a thread that has not started yet.
pub(crate) fn context_thread(nr: Sysno, thread: u64, context: u64) -> u32 {
    call(nr, &[thread, context])
}

/// `MinwineLog(Message, Length)`: one diagnostic line, which the broker
/// prints as `minwine[guest]: ...` (D66).
pub(crate) fn minwine_log(msg: &[u8]) {
    call(Sysno::MinwineLog, &[msg.as_ptr() as u64, msg.len() as u64]);
}

/// `NTSTATUS NtRaiseHardError(NTSTATUS ErrorStatus, ULONG NumberOfParameters,
/// ULONG UnicodeStringParameterMask, PULONG_PTR Parameters, ULONG
/// ValidResponseOptions, PULONG Response)` (D998): minwine has no hard-error
/// handler, the process that shows these errors on Windows, so the call
/// fails visibly. It logs the error status and returns
/// `STATUS_NOT_IMPLEMENTED`, and `Response` is not written. The export exists
/// because God of War Ragnarok's PS PC SDK packer looks it up among ntdll's
/// exports and reads its code.
#[unsafe(no_mangle)]
pub extern "system" fn NtRaiseHardError(
    status: u32,
    _count: u32,
    _mask: u32,
    _params: u64,
    _options: u32,
    _response: u64,
) -> u32 {
    body_NtRaiseHardError(status, _count, _mask, _params, _options, _response)
}

/// `NtRaiseHardError` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtRaiseHardError(
    status: u32,
    _count: u32,
    _mask: u32,
    _params: u64,
    _options: u32,
    _response: u64,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtRaiseHardError(status, _count, _mask, _params, _options, _response)
}

/// The body `NtRaiseHardError` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtRaiseHardError(
    status: u32,
    _count: u32,
    _mask: u32,
    _params: u64,
    _options: u32,
    _response: u64,
) -> u32 {
    let mut line = *b"NtRaiseHardError(0x00000000): no hard-error handler (D998); STATUS_NOT_IMPLEMENTED";
    for (i, d) in line[19..27].iter_mut().enumerate() {
        *d = b"0123456789ABCDEF"[(status >> (28 - 4 * i) & 0xF) as usize];
    }
    minwine_log(&line);
    NtStatus::NOT_IMPLEMENTED.to_raw()
}

/// `NTSTATUS NtTerminateProcess(HANDLE ProcessHandle, NTSTATUS ExitStatus)`.
/// Ending this process with a non-zero status under `MINWINE_EXIT_STACK=1`
/// logs the caller's stack first (D853); another process's end does not.
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateProcess(process: u64, exit_status: u32) -> u32 {
    body_NtTerminateProcess(process, exit_status)
}

/// `NtTerminateProcess` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtTerminateProcess(process: u64, exit_status: u32) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtTerminateProcess(process, exit_status)
}

/// The body `NtTerminateProcess` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtTerminateProcess(process: u64, exit_status: u32) -> u32 {
    if crate::except::exit_stack_wanted(exit_status) && crate::except::is_this_process(process) {
        crate::except::log_exit_stack(exit_status);
    }
    call(Sysno::NtTerminateProcess, &[process, exit_status as u64])
}

/// `NTSTATUS NtWriteFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID Buffer, ULONG Length,
/// PLARGE_INTEGER ByteOffset, PULONG Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWriteFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    buffer: u64,
    length: u32,
    byte_offset: u64,
    key: u64,
) -> u32 {
    let args = [file, event, apc_routine, apc_context, io_status, buffer, length as u64, byte_offset, key];
    call(Sysno::NtWriteFile, &args)
}

/// `NTSTATUS NtReadFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID Buffer, ULONG Length,
/// PLARGE_INTEGER ByteOffset, PULONG Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReadFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    buffer: u64,
    length: u32,
    byte_offset: u64,
    key: u64,
) -> u32 {
    let args = [file, event, apc_routine, apc_context, io_status, buffer, length as u64, byte_offset, key];
    call(Sysno::NtReadFile, &args)
}

/// `NTSTATUS NtCreateFile(PHANDLE FileHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK IoStatusBlock,
/// PLARGE_INTEGER AllocationSize, ULONG FileAttributes, ULONG ShareAccess,
/// ULONG CreateDisposition, ULONG CreateOptions, PVOID EaBuffer, ULONG EaLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateFile(
    handle: u64,
    access: u32,
    object_attributes: u64,
    io_status: u64,
    allocation_size: u64,
    file_attributes: u32,
    share_access: u32,
    disposition: u32,
    options: u32,
    ea_buffer: u64,
    ea_length: u32,
) -> u32 {
    let args = [
        handle,
        access as u64,
        object_attributes,
        io_status,
        allocation_size,
        file_attributes as u64,
        share_access as u64,
        disposition as u64,
        options as u64,
        ea_buffer,
        ea_length as u64,
    ];
    call(Sysno::NtCreateFile, &args)
}

/// `NTSTATUS NtOpenFile(PHANDLE FileHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK IoStatusBlock,
/// ULONG ShareAccess, ULONG OpenOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenFile(
    handle: u64,
    access: u32,
    object_attributes: u64,
    io_status: u64,
    share_access: u32,
    options: u32,
) -> u32 {
    call(Sysno::NtOpenFile, &[handle, access as u64, object_attributes, io_status, share_access as u64, options as u64])
}

/// `NTSTATUS NtClose(HANDLE Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtClose(handle: u64) -> u32 {
    call(Sysno::NtClose, &[handle])
}

/// `NTSTATUS NtQueryInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FileInformation, ULONG Length, FILE_INFORMATION_CLASS FileInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationFile(file: u64, io_status: u64, info: u64, length: u32, class: u32) -> u32 {
    call(Sysno::NtQueryInformationFile, &[file, io_status, info, length as u64, class as u64])
}

/// `NTSTATUS NtSetInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FileInformation, ULONG Length, FILE_INFORMATION_CLASS FileInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationFile(file: u64, io_status: u64, info: u64, length: u32, class: u32) -> u32 {
    call(Sysno::NtSetInformationFile, &[file, io_status, info, length as u64, class as u64])
}

/// `NTSTATUS NtQueryInformationProcess(HANDLE ProcessHandle, PROCESSINFOCLASS
/// ProcessInformationClass, PVOID ProcessInformation, ULONG ProcessInformationLength,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationProcess(process: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryInformationProcess, &[process, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtQuerySystemInformation(SYSTEM_INFORMATION_CLASS SystemInformationClass,
/// PVOID SystemInformation, ULONG SystemInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemInformation(class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQuerySystemInformation, &[class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtQuerySystemInformationEx(SYSTEM_INFORMATION_CLASS SystemInformationClass,
/// PVOID InputBuffer, ULONG InputBufferLength, PVOID SystemInformation, ULONG
/// SystemInformationLength, PULONG ReturnLength)` (D777)
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemInformationEx(
    class: u32,
    input: u64,
    input_length: u32,
    info: u64,
    length: u32,
    ret: u64,
) -> u32 {
    call(Sysno::NtQuerySystemInformationEx, &[class as u64, input, input_length as u64, info, length as u64, ret])
}

/// `NTSTATUS NtAllocateVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// ULONG_PTR ZeroBits, PSIZE_T RegionSize, ULONG AllocationType, ULONG Protect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateVirtualMemory(
    process: u64,
    base: u64,
    zero_bits: u64,
    size: u64,
    allocation_type: u32,
    protect: u32,
) -> u32 {
    call(Sysno::NtAllocateVirtualMemory, &[process, base, zero_bits, size, allocation_type as u64, protect as u64])
}

/// `NTSTATUS NtAllocateVirtualMemoryEx(HANDLE ProcessHandle, PVOID
/// *BaseAddress, PSIZE_T RegionSize, ULONG AllocationType, ULONG
/// PageProtection, PMEM_EXTENDED_PARAMETER ExtendedParameters, ULONG
/// ExtendedParameterCount)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateVirtualMemoryEx(
    process: u64,
    base: u64,
    size: u64,
    allocation_type: u32,
    protect: u32,
    parameters: u64,
    count: u32,
) -> u32 {
    body_NtAllocateVirtualMemoryEx(process, base, size, allocation_type, protect, parameters, count)
}

/// `NtAllocateVirtualMemoryEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtAllocateVirtualMemoryEx(
    process: u64,
    base: u64,
    size: u64,
    allocation_type: u32,
    protect: u32,
    parameters: u64,
    count: u32,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtAllocateVirtualMemoryEx(process, base, size, allocation_type, protect, parameters, count)
}

/// The body `NtAllocateVirtualMemoryEx` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtAllocateVirtualMemoryEx(
    process: u64,
    base: u64,
    size: u64,
    allocation_type: u32,
    protect: u32,
    parameters: u64,
    count: u32,
) -> u32 {
    call(
        Sysno::NtAllocateVirtualMemoryEx,
        &[process, base, size, allocation_type as u64, protect as u64, parameters, count as u64],
    )
}

/// `NTSTATUS NtFreeVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG FreeType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFreeVirtualMemory(process: u64, base: u64, size: u64, free_type: u32) -> u32 {
    call(Sysno::NtFreeVirtualMemory, &[process, base, size, free_type as u64])
}

/// `NTSTATUS NtProtectVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG NewProtect, PULONG OldProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtProtectVirtualMemory(process: u64, base: u64, size: u64, new: u32, old: u64) -> u32 {
    call(Sysno::NtProtectVirtualMemory, &[process, base, size, new as u64, old])
}

/// `NTSTATUS NtGetWriteWatch(HANDLE ProcessHandle, ULONG Flags, PVOID
/// BaseAddress, SIZE_T RegionSize, PVOID *UserAddressArray, PULONG_PTR
/// EntriesInUserAddressArray, PULONG Granularity)` (D730)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetWriteWatch(
    process: u64,
    flags: u32,
    base: u64,
    size: u64,
    addresses: u64,
    count: u64,
    granularity: u64,
) -> u32 {
    call(Sysno::NtGetWriteWatch, &[process, flags as u64, base, size, addresses, count, granularity])
}

/// `NTSTATUS NtResetWriteWatch(HANDLE ProcessHandle, PVOID BaseAddress,
/// SIZE_T RegionSize)` (D730)
#[unsafe(no_mangle)]
pub extern "system" fn NtResetWriteWatch(process: u64, base: u64, size: u64) -> u32 {
    call(Sysno::NtResetWriteWatch, &[process, base, size])
}

/// `NTSTATUS NtQueryVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// MEMORY_INFORMATION_CLASS MemoryInformationClass, PVOID MemoryInformation,
/// SIZE_T MemoryInformationLength, PSIZE_T ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryVirtualMemory(
    process: u64,
    address: u64,
    class: u32,
    info: u64,
    length: u64,
    ret: u64,
) -> u32 {
    call(Sysno::NtQueryVirtualMemory, &[process, address, class as u64, info, length, ret])
}

/// `NTSTATUS LdrLoadDll(PWSTR DllPath, PULONG DllCharacteristics,
/// PUNICODE_STRING DllName, PVOID *DllHandle)`: a `Local` call into the
/// runtime's loader (D46). Without a `DllPath`, the DLL directory of
/// `SetDllDirectory` goes as the search path string (D908).
#[unsafe(no_mangle)]
pub extern "system" fn LdrLoadDll(path: u64, characteristics: u64, name: u64, handle: u64) -> u32 {
    if path == 0 {
        match crate::dlldir::search_path() {
            Ok(Some(dirs)) => return call(Sysno::LdrLoadDll, &[dirs.as_ptr() as u64, characteristics, name, handle]),
            Ok(None) => {}
            Err(s) => return s.to_raw(),
        }
    }
    call(Sysno::LdrLoadDll, &[path, characteristics, name, handle])
}

/// `NTSTATUS LdrGetDllHandle(PWSTR DllPath, PULONG DllCharacteristics,
/// PUNICODE_STRING DllName, PVOID *DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllHandle(path: u64, characteristics: u64, name: u64, handle: u64) -> u32 {
    call(Sysno::LdrGetDllHandle, &[path, characteristics, name, handle])
}

/// `NTSTATUS LdrGetProcedureAddress(PVOID DllHandle, PANSI_STRING ProcedureName,
/// ULONG ProcedureNumber, PVOID *ProcedureAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetProcedureAddress(module: u64, name: u64, ordinal: u32, address: u64) -> u32 {
    call(Sysno::LdrGetProcedureAddress, &[module, name, ordinal as u64, address])
}

// ------------------------------------------------------------ M4

/// `NTSTATUS LdrUnloadDll(PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnloadDll(handle: u64) -> u32 {
    let s = call(Sysno::LdrUnloadDll, &[handle]);
    // The satellites of a module that is gone go with it (D668 item 3).
    crate::resource::after_unload();
    s
}

/// `NTSTATUS LdrShutdownProcess(VOID)`: the `DLL_PROCESS_DETACH`
/// notifications of process exit (`RtlExitUserProcess`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrShutdownProcess() -> u32 {
    call(Sysno::LdrShutdownProcess, &[])
}

/// `NTSTATUS LdrAddRefDll(ULONG Flags, PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrAddRefDll(flags: u32, handle: u64) -> u32 {
    call(Sysno::LdrAddRefDll, &[flags as u64, handle])
}

/// `NTSTATUS LdrDisableThreadCalloutsForDll(PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrDisableThreadCalloutsForDll(handle: u64) -> u32 {
    call(Sysno::LdrDisableThreadCalloutsForDll, &[handle])
}

/// `NTSTATUS NtQuerySystemTime(PLARGE_INTEGER SystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemTime(time: u64) -> u32 {
    call(Sysno::NtQuerySystemTime, &[time])
}

/// `NTSTATUS NtQueryPerformanceCounter(PLARGE_INTEGER PerformanceCounter,
/// PLARGE_INTEGER PerformanceFrequency)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryPerformanceCounter(counter: u64, frequency: u64) -> u32 {
    call(Sysno::NtQueryPerformanceCounter, &[counter, frequency])
}

/// `NTSTATUS NtFlushInstructionCache(HANDLE ProcessHandle, PVOID BaseAddress, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushInstructionCache(process: u64, base: u64, length: u64) -> u32 {
    call(Sysno::NtFlushInstructionCache, &[process, base, length])
}

/// `NTSTATUS NtQueryAttributesFile(POBJECT_ATTRIBUTES ObjectAttributes,
/// PFILE_BASIC_INFORMATION FileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryAttributesFile(object_attributes: u64, info: u64) -> u32 {
    call(Sysno::NtQueryAttributesFile, &[object_attributes, info])
}

/// `NTSTATUS NtQueryFullAttributesFile(POBJECT_ATTRIBUTES ObjectAttributes,
/// PFILE_NETWORK_OPEN_INFORMATION FileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryFullAttributesFile(object_attributes: u64, info: u64) -> u32 {
    call(Sysno::NtQueryFullAttributesFile, &[object_attributes, info])
}

/// `NTSTATUS NtQueryDirectoryFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID FileInformation, ULONG Length,
/// FILE_INFORMATION_CLASS FileInformationClass, BOOLEAN ReturnSingleEntry,
/// PUNICODE_STRING FileName, BOOLEAN RestartScan)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDirectoryFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    info: u64,
    length: u32,
    class: u32,
    single_entry: u8,
    file_name: u64,
    restart_scan: u8,
) -> u32 {
    let args = [
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        info,
        length as u64,
        class as u64,
        single_entry as u64,
        file_name,
        restart_scan as u64,
    ];
    call(Sysno::NtQueryDirectoryFile, &args)
}

/// `NTSTATUS NtQueryDirectoryFileEx(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID FileInformation, ULONG Length,
/// FILE_INFORMATION_CLASS FileInformationClass, ULONG QueryFlags, PUNICODE_STRING FileName)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDirectoryFileEx(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    info: u64,
    length: u32,
    class: u32,
    flags: u32,
    file_name: u64,
) -> u32 {
    body_NtQueryDirectoryFileEx(file, event, apc_routine, apc_context, io_status, info, length, class, flags, file_name)
}

/// `NtQueryDirectoryFileEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtQueryDirectoryFileEx(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    info: u64,
    length: u32,
    class: u32,
    flags: u32,
    file_name: u64,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtQueryDirectoryFileEx(file, event, apc_routine, apc_context, io_status, info, length, class, flags, file_name)
}

/// The body `NtQueryDirectoryFileEx` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtQueryDirectoryFileEx(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    info: u64,
    length: u32,
    class: u32,
    flags: u32,
    file_name: u64,
) -> u32 {
    let args =
        [file, event, apc_routine, apc_context, io_status, info, length as u64, class as u64, flags as u64, file_name];
    call(Sysno::NtQueryDirectoryFileEx, &args)
}

/// `NTSTATUS NtDeleteFile(POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeleteFile(object_attributes: u64) -> u32 {
    call(Sysno::NtDeleteFile, &[object_attributes])
}

/// `NTSTATUS NtFlushBuffersFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushBuffersFile(file: u64, io_status: u64) -> u32 {
    call(Sysno::NtFlushBuffersFile, &[file, io_status])
}

/// `NTSTATUS NtCancelIoFileEx(HANDLE FileHandle, PIO_STATUS_BLOCK IoRequestToCancel,
/// PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelIoFileEx(file: u64, request: u64, io_status: u64) -> u32 {
    call(Sysno::NtCancelIoFileEx, &[file, request, io_status])
}

/// `NTSTATUS NtCancelIoFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock)`
/// (D261): the calling thread's requests on the file.
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelIoFile(file: u64, io_status: u64) -> u32 {
    call(Sysno::NtCancelIoFile, &[file, io_status])
}

/// `NTSTATUS NtCancelSynchronousIoFile(HANDLE ThreadHandle,
/// PIO_STATUS_BLOCK IoRequestToCancel, PIO_STATUS_BLOCK IoStatusBlock)`
/// (D362): the synchronous request the thread waits in.
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelSynchronousIoFile(thread: u64, request: u64, io_status: u64) -> u32 {
    call(Sysno::NtCancelSynchronousIoFile, &[thread, request, io_status])
}

/// `NTSTATUS NtOpenProcessToken(HANDLE ProcessHandle, ACCESS_MASK
/// DesiredAccess, PHANDLE TokenHandle)` (D543): a read-only token.
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcessToken(process: u64, access: u32, token: u64) -> u32 {
    call(Sysno::NtOpenProcessToken, &[process, access as u64, token])
}

/// `NTSTATUS NtOpenProcessTokenEx(HANDLE ProcessHandle, ACCESS_MASK
/// DesiredAccess, ULONG HandleAttributes, PHANDLE TokenHandle)` (D543).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcessTokenEx(process: u64, access: u32, attributes: u32, token: u64) -> u32 {
    call(Sysno::NtOpenProcessTokenEx, &[process, access as u64, attributes as u64, token])
}

/// `NTSTATUS NtQueryInformationToken(HANDLE TokenHandle,
/// TOKEN_INFORMATION_CLASS TokenInformationClass, PVOID TokenInformation,
/// ULONG TokenInformationLength, PULONG ReturnLength)` (D543):
/// `TokenIntegrityLevel` only.
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationToken(token: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryInformationToken, &[token, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtAdjustPrivilegesToken(HANDLE TokenHandle, BOOLEAN
/// DisableAllPrivileges, PTOKEN_PRIVILEGES NewState, ULONG BufferLength,
/// PTOKEN_PRIVILEGES PreviousState, PULONG ReturnLength)` (D798): the
/// process's own token's privileges.
#[unsafe(no_mangle)]
pub extern "system" fn NtAdjustPrivilegesToken(
    token: u64,
    disable_all: u8,
    new_state: u64,
    length: u32,
    previous: u64,
    ret: u64,
) -> u32 {
    call(Sysno::NtAdjustPrivilegesToken, &[token, u64::from(disable_all), new_state, u64::from(length), previous, ret])
}

/// `NTSTATUS NtQuerySecurityObject(HANDLE Handle, SECURITY_INFORMATION
/// SecurityInformation, PSECURITY_DESCRIPTOR SecurityDescriptor, ULONG
/// Length, PULONG LengthNeeded)` (D844): a key's, a file's or a
/// directory's descriptor, self-relative.
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySecurityObject(handle: u64, info: u32, sd: u64, length: u32, needed: u64) -> u32 {
    call(Sysno::NtQuerySecurityObject, &[handle, u64::from(info), sd, u64::from(length), needed])
}

/// `NTSTATUS NtSetSecurityObject(HANDLE Handle, SECURITY_INFORMATION
/// SecurityInformation, PSECURITY_DESCRIPTOR SecurityDescriptor)` (D844).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetSecurityObject(handle: u64, info: u32, sd: u64) -> u32 {
    call(Sysno::NtSetSecurityObject, &[handle, u64::from(info), sd])
}

/// `NTSTATUS NtCreateJobObject(PHANDLE JobHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateJobObject(job: u64, access: u32, attributes: u64) -> u32 {
    call(Sysno::NtCreateJobObject, &[job, u64::from(access), attributes])
}

/// `NTSTATUS NtOpenJobObject(PHANDLE JobHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenJobObject(job: u64, access: u32, attributes: u64) -> u32 {
    call(Sysno::NtOpenJobObject, &[job, u64::from(access), attributes])
}

/// `NTSTATUS NtAssignProcessToJobObject(HANDLE JobHandle, HANDLE
/// ProcessHandle)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtAssignProcessToJobObject(job: u64, process: u64) -> u32 {
    call(Sysno::NtAssignProcessToJobObject, &[job, process])
}

/// `NTSTATUS NtIsProcessInJob(HANDLE ProcessHandle, HANDLE JobHandle)`
/// (D907): `STATUS_PROCESS_IN_JOB` or `STATUS_PROCESS_NOT_IN_JOB`.
#[unsafe(no_mangle)]
pub extern "system" fn NtIsProcessInJob(process: u64, job: u64) -> u32 {
    call(Sysno::NtIsProcessInJob, &[process, job])
}

/// `NTSTATUS NtOpenThreadToken(HANDLE ThreadHandle, ACCESS_MASK
/// DesiredAccess, BOOLEAN OpenAsSelf, PHANDLE TokenHandle)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThreadToken(thread: u64, access: u32, as_self: u8, token: u64) -> u32 {
    call(Sysno::NtOpenThreadToken, &[thread, access as u64, as_self as u64, token])
}

/// `NTSTATUS NtOpenThreadTokenEx(HANDLE ThreadHandle, ACCESS_MASK
/// DesiredAccess, BOOLEAN OpenAsSelf, ULONG HandleAttributes, PHANDLE
/// TokenHandle)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThreadTokenEx(thread: u64, access: u32, as_self: u8, attributes: u32, token: u64) -> u32 {
    call(Sysno::NtOpenThreadTokenEx, &[thread, access as u64, as_self as u64, attributes as u64, token])
}

/// `NTSTATUS NtImpersonateThread(HANDLE ServerThreadHandle, HANDLE
/// ClientThreadHandle, PSECURITY_QUALITY_OF_SERVICE SecurityQos)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtImpersonateThread(server: u64, client: u64, qos: u64) -> u32 {
    call(Sysno::NtImpersonateThread, &[server, client, qos])
}

/// `NTSTATUS NtAccessCheck(PSECURITY_DESCRIPTOR SecurityDescriptor, HANDLE
/// ClientToken, ACCESS_MASK DesiredAccess, PGENERIC_MAPPING GenericMapping,
/// PPRIVILEGE_SET PrivilegeSet, PULONG PrivilegeSetLength, PACCESS_MASK
/// GrantedAccess, PNTSTATUS AccessStatus)` (D909).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtAccessCheck(
    sd: u64,
    token: u64,
    desired: u32,
    mapping: u64,
    privileges: u64,
    privileges_length: u64,
    granted: u64,
    status: u64,
) -> u32 {
    let args = [sd, token, desired as u64, mapping, privileges, privileges_length, granted, status];
    call(Sysno::NtAccessCheck, &args)
}

/// `NTSTATUS NtSetInformationJobObject(HANDLE JobHandle,
/// JOBOBJECTINFOCLASS JobObjectInformationClass, PVOID
/// JobObjectInformation, ULONG JobObjectInformationLength)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationJobObject(job: u64, class: u32, info: u64, length: u32) -> u32 {
    call(Sysno::NtSetInformationJobObject, &[job, u64::from(class), info, u64::from(length)])
}

/// `NTSTATUS NtQueryInformationJobObject(HANDLE JobHandle,
/// JOBOBJECTINFOCLASS JobObjectInformationClass, PVOID
/// JobObjectInformation, ULONG JobObjectInformationLength, PULONG
/// ReturnLength)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationJobObject(job: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryInformationJobObject, &[job, u64::from(class), info, u64::from(length), ret])
}

/// `NTSTATUS NtCreateNamedPipeFile(PHANDLE FileHandle, ULONG DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK IoStatusBlock, ULONG ShareAccess,
/// ULONG CreateDisposition, ULONG CreateOptions, ULONG NamedPipeType, ULONG ReadMode,
/// ULONG CompletionMode, ULONG MaximumInstances, ULONG InboundQuota, ULONG OutboundQuota,
/// PLARGE_INTEGER DefaultTimeout)` (D282: anonymous pipes)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateNamedPipeFile(
    handle: u64,
    access: u32,
    object_attributes: u64,
    io_status: u64,
    share_access: u32,
    disposition: u32,
    options: u32,
    pipe_type: u32,
    read_mode: u32,
    completion_mode: u32,
    max_instances: u32,
    inbound_quota: u32,
    outbound_quota: u32,
    default_timeout: u64,
) -> u32 {
    let args = [
        handle,
        access as u64,
        object_attributes,
        io_status,
        share_access as u64,
        disposition as u64,
        options as u64,
        pipe_type as u64,
        read_mode as u64,
        completion_mode as u64,
        max_instances as u64,
        inbound_quota as u64,
        outbound_quota as u64,
        default_timeout,
    ];
    call(Sysno::NtCreateNamedPipeFile, &args)
}

/// `NTSTATUS NtFsControlFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, ULONG FsControlCode, PVOID InputBuffer,
/// ULONG InputBufferLength, PVOID OutputBuffer, ULONG OutputBufferLength)` (D282:
/// `FSCTL_PIPE_PEEK` only)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtFsControlFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    code: u32,
    input: u64,
    input_length: u32,
    output: u64,
    output_length: u32,
) -> u32 {
    let args = [
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        code as u64,
        input,
        input_length as u64,
        output,
        output_length as u64,
    ];
    call(Sysno::NtFsControlFile, &args)
}

/// `NTSTATUS NtDeviceIoControlFile(HANDLE FileHandle, HANDLE Event,
/// PIO_APC_ROUTINE ApcRoutine, PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock,
/// ULONG IoControlCode, PVOID InputBuffer, ULONG InputBufferLength,
/// PVOID OutputBuffer, ULONG OutputBufferLength)` (M9 Task 35, D575):
/// `\Device\CNG`'s `IOCTL_KSEC_RNG` and `IOCTL_KSEC_RNG_REKEY`; the answers
/// of other objects and codes the native runs showed
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtDeviceIoControlFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    code: u32,
    input: u64,
    input_length: u32,
    output: u64,
    output_length: u32,
) -> u32 {
    let args = [
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        code as u64,
        input,
        input_length as u64,
        output,
        output_length as u64,
    ];
    call(Sysno::NtDeviceIoControlFile, &args)
}

/// `NTSTATUS NtNotifyChangeDirectoryFile(HANDLE FileHandle, HANDLE Event,
/// PIO_APC_ROUTINE ApcRoutine, PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID Buffer, ULONG Length, ULONG CompletionFilter, BOOLEAN WatchTree)` (D297)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeDirectoryFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    buffer: u64,
    length: u32,
    filter: u32,
    watch_tree: u8,
) -> u32 {
    body_NtNotifyChangeDirectoryFile(
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        buffer,
        length,
        filter,
        watch_tree,
    )
}

/// `NtNotifyChangeDirectoryFile` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtNotifyChangeDirectoryFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    buffer: u64,
    length: u32,
    filter: u32,
    watch_tree: u8,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtNotifyChangeDirectoryFile(
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        buffer,
        length,
        filter,
        watch_tree,
    )
}

/// The body `NtNotifyChangeDirectoryFile` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtNotifyChangeDirectoryFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    buffer: u64,
    length: u32,
    filter: u32,
    watch_tree: u8,
) -> u32 {
    let args =
        [file, event, apc_routine, apc_context, io_status, buffer, length as u64, filter as u64, watch_tree as u64];
    call(Sysno::NtNotifyChangeDirectoryFile, &args)
}

/// `NTSTATUS NtNotifyChangeDirectoryFileEx(..., BOOLEAN WatchTree,
/// DIRECTORY_NOTIFY_INFORMATION_CLASS DirectoryNotifyInformationClass)` (D297)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeDirectoryFileEx(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    buffer: u64,
    length: u32,
    filter: u32,
    watch_tree: u8,
    class: u32,
) -> u32 {
    let args = [
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        buffer,
        length as u64,
        filter as u64,
        watch_tree as u64,
        class as u64,
    ];
    call(Sysno::NtNotifyChangeDirectoryFileEx, &args)
}

/// `NTSTATUS NtCreateIoCompletion(PHANDLE IoCompletionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG NumberOfConcurrentThreads)` (D267)
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateIoCompletion(handle: u64, access: u32, oa: u64, count: u32) -> u32 {
    call(Sysno::NtCreateIoCompletion, &[handle, access as u64, oa, count as u64])
}

/// `NTSTATUS NtOpenIoCompletion(PHANDLE IoCompletionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenIoCompletion(handle: u64, access: u32, oa: u64) -> u32 {
    call(Sysno::NtOpenIoCompletion, &[handle, access as u64, oa])
}

/// `NTSTATUS NtSetIoCompletion(HANDLE IoCompletionHandle, PVOID KeyContext, PVOID ApcContext,
/// NTSTATUS IoStatus, ULONG_PTR IoStatusInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetIoCompletion(port: u64, key: u64, context: u64, status: u32, information: u64) -> u32 {
    call(Sysno::NtSetIoCompletion, &[port, key, context, status as u64, information])
}

/// `NTSTATUS NtSetIoCompletionEx(HANDLE IoCompletionHandle, HANDLE IoCompletionPacketHandle,
/// PVOID KeyContext, PVOID ApcContext, NTSTATUS IoStatus, ULONG_PTR IoStatusInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetIoCompletionEx(
    port: u64,
    reserve: u64,
    key: u64,
    context: u64,
    status: u32,
    information: u64,
) -> u32 {
    call(Sysno::NtSetIoCompletionEx, &[port, reserve, key, context, status as u64, information])
}

/// `NTSTATUS NtRemoveIoCompletion(HANDLE IoCompletionHandle, PVOID *KeyContext,
/// PVOID *ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRemoveIoCompletion(port: u64, key: u64, context: u64, io_status: u64, timeout: u64) -> u32 {
    call(Sysno::NtRemoveIoCompletion, &[port, key, context, io_status, timeout])
}

/// `NTSTATUS NtRemoveIoCompletionEx(HANDLE IoCompletionHandle,
/// PFILE_IO_COMPLETION_INFORMATION IoCompletionInformation, ULONG Count,
/// PULONG NumEntriesRemoved, PLARGE_INTEGER Timeout, BOOLEAN Alertable)`: an
/// alertable removal that returns `STATUS_USER_APC` calls the APCs first.
#[unsafe(no_mangle)]
pub extern "system" fn NtRemoveIoCompletionEx(
    port: u64,
    entries: u64,
    count: u32,
    removed: u64,
    timeout: u64,
    alertable: u8,
) -> u32 {
    body_NtRemoveIoCompletionEx(port, entries, count, removed, timeout, alertable)
}

/// `NtRemoveIoCompletionEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtRemoveIoCompletionEx(
    port: u64,
    entries: u64,
    count: u32,
    removed: u64,
    timeout: u64,
    alertable: u8,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtRemoveIoCompletionEx(port, entries, count, removed, timeout, alertable)
}

/// The body `NtRemoveIoCompletionEx` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtRemoveIoCompletionEx(
    port: u64,
    entries: u64,
    count: u32,
    removed: u64,
    timeout: u64,
    alertable: u8,
) -> u32 {
    after_wait(call(Sysno::NtRemoveIoCompletionEx, &[port, entries, count as u64, removed, timeout, alertable as u64]))
}

/// `NTSTATUS NtQueryIoCompletion(HANDLE IoCompletionHandle,
/// IO_COMPLETION_INFORMATION_CLASS Class, PVOID Information, ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryIoCompletion(port: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryIoCompletion, &[port, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtQueryVolumeInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FsInformation, ULONG Length, FS_INFORMATION_CLASS FsInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryVolumeInformationFile(
    file: u64,
    io_status: u64,
    info: u64,
    length: u32,
    class: u32,
) -> u32 {
    call(Sysno::NtQueryVolumeInformationFile, &[file, io_status, info, length as u64, class as u64])
}

/// `NTSTATUS NtDuplicateObject(HANDLE SourceProcessHandle, HANDLE SourceHandle,
/// HANDLE TargetProcessHandle, PHANDLE TargetHandle, ACCESS_MASK DesiredAccess,
/// ULONG HandleAttributes, ULONG Options)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDuplicateObject(
    source_process: u64,
    source: u64,
    target_process: u64,
    target: u64,
    access: u32,
    attributes: u32,
    options: u32,
) -> u32 {
    let args = [source_process, source, target_process, target, access as u64, attributes as u64, options as u64];
    call(Sysno::NtDuplicateObject, &args)
}

/// `NTSTATUS NtQueryObject(HANDLE Handle, OBJECT_INFORMATION_CLASS ObjectInformationClass,
/// PVOID ObjectInformation, ULONG ObjectInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryObject(handle: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryObject, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtSetInformationObject(HANDLE Handle, OBJECT_INFORMATION_CLASS ObjectInformationClass,
/// PVOID ObjectInformation, ULONG ObjectInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationObject(handle: u64, class: u32, info: u64, length: u32) -> u32 {
    call(Sysno::NtSetInformationObject, &[handle, class as u64, info, length as u64])
}

/// `NTSTATUS NtLockFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PLARGE_INTEGER ByteOffset,
/// PLARGE_INTEGER Length, ULONG Key, BOOLEAN FailImmediately, BOOLEAN ExclusiveLock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtLockFile(
    file: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    offset: u64,
    length: u64,
    key: u32,
    fail_immediately: u8,
    exclusive: u8,
) -> u32 {
    let args = [
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        offset,
        length,
        key as u64,
        fail_immediately as u64,
        exclusive as u64,
    ];
    call(Sysno::NtLockFile, &args)
}

/// `NTSTATUS NtUnlockFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PLARGE_INTEGER ByteOffset, PLARGE_INTEGER Length, ULONG Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnlockFile(file: u64, io_status: u64, offset: u64, length: u64, key: u32) -> u32 {
    call(Sysno::NtUnlockFile, &[file, io_status, offset, length, key as u64])
}

// ------------------------------------------------------------ M6: sync objects

/// `NTSTATUS NtCreateEvent(PHANDLE EventHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, EVENT_TYPE EventType, BOOLEAN InitialState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateEvent(handle: u64, access: u32, oa: u64, event_type: u32, initial: u8) -> u32 {
    call(Sysno::NtCreateEvent, &[handle, access as u64, oa, event_type as u64, initial as u64])
}

/// `NTSTATUS NtOpenEvent(PHANDLE EventHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenEvent(handle: u64, access: u32, oa: u64) -> u32 {
    call(Sysno::NtOpenEvent, &[handle, access as u64, oa])
}

/// `NTSTATUS NtSetEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetEvent(handle: u64, previous: u64) -> u32 {
    call(Sysno::NtSetEvent, &[handle, previous])
}

/// `NTSTATUS NtResetEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtResetEvent(handle: u64, previous: u64) -> u32 {
    call(Sysno::NtResetEvent, &[handle, previous])
}

/// `NTSTATUS NtClearEvent(HANDLE EventHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtClearEvent(handle: u64) -> u32 {
    call(Sysno::NtClearEvent, &[handle])
}

/// `NTSTATUS NtPulseEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtPulseEvent(handle: u64, previous: u64) -> u32 {
    call(Sysno::NtPulseEvent, &[handle, previous])
}

/// `NTSTATUS NtQueryEvent(HANDLE EventHandle, EVENT_INFORMATION_CLASS EventInformationClass,
/// PVOID EventInformation, ULONG EventInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryEvent(handle: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryEvent, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtSetEventBoostPriority(HANDLE EventHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetEventBoostPriority(handle: u64) -> u32 {
    call(Sysno::NtSetEventBoostPriority, &[handle])
}

/// `NTSTATUS NtCreateMutant(PHANDLE MutantHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, BOOLEAN InitialOwner)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateMutant(handle: u64, access: u32, oa: u64, owner: u8) -> u32 {
    call(Sysno::NtCreateMutant, &[handle, access as u64, oa, owner as u64])
}

/// `NTSTATUS NtOpenMutant(PHANDLE MutantHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenMutant(handle: u64, access: u32, oa: u64) -> u32 {
    call(Sysno::NtOpenMutant, &[handle, access as u64, oa])
}

/// `NTSTATUS NtReleaseMutant(HANDLE MutantHandle, PLONG PreviousCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReleaseMutant(handle: u64, previous: u64) -> u32 {
    call(Sysno::NtReleaseMutant, &[handle, previous])
}

/// `NTSTATUS NtQueryMutant(HANDLE MutantHandle, MUTANT_INFORMATION_CLASS MutantInformationClass,
/// PVOID MutantInformation, ULONG MutantInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryMutant(handle: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryMutant, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtCreateSemaphore(PHANDLE SemaphoreHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, LONG InitialCount, LONG MaximumCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSemaphore(handle: u64, access: u32, oa: u64, initial: i32, maximum: i32) -> u32 {
    call(Sysno::NtCreateSemaphore, &[handle, access as u64, oa, initial as u32 as u64, maximum as u32 as u64])
}

/// `NTSTATUS NtOpenSemaphore(PHANDLE SemaphoreHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSemaphore(handle: u64, access: u32, oa: u64) -> u32 {
    call(Sysno::NtOpenSemaphore, &[handle, access as u64, oa])
}

/// `NTSTATUS NtReleaseSemaphore(HANDLE SemaphoreHandle, LONG ReleaseCount, PLONG PreviousCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReleaseSemaphore(handle: u64, count: i32, previous: u64) -> u32 {
    call(Sysno::NtReleaseSemaphore, &[handle, count as u32 as u64, previous])
}

/// `NTSTATUS NtQuerySemaphore(HANDLE SemaphoreHandle, SEMAPHORE_INFORMATION_CLASS
/// SemaphoreInformationClass, PVOID SemaphoreInformation, ULONG SemaphoreInformationLength,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySemaphore(handle: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQuerySemaphore, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtCreateTimer(PHANDLE TimerHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, TIMER_TYPE TimerType)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateTimer(handle: u64, access: u32, oa: u64, timer_type: u32) -> u32 {
    call(Sysno::NtCreateTimer, &[handle, access as u64, oa, timer_type as u64])
}

/// `NTSTATUS NtOpenTimer(PHANDLE TimerHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenTimer(handle: u64, access: u32, oa: u64) -> u32 {
    call(Sysno::NtOpenTimer, &[handle, access as u64, oa])
}

/// `NTSTATUS NtSetTimer(HANDLE TimerHandle, PLARGE_INTEGER DueTime,
/// PTIMER_APC_ROUTINE TimerApcRoutine, PVOID TimerContext, BOOLEAN
/// ResumeTimer, LONG Period, PBOOLEAN PreviousState)` (D253): the runtime's
/// scheduler fires it; the routine runs as a user APC of this thread.
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimer(
    handle: u64,
    due: u64,
    routine: u64,
    context: u64,
    resume: u8,
    period: i32,
    previous: u64,
) -> u32 {
    call(Sysno::NtSetTimer, &[handle, due, routine, context, resume as u64, period as u32 as u64, previous])
}

/// `NTSTATUS NtCancelTimer(HANDLE TimerHandle, PBOOLEAN CurrentState)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelTimer(handle: u64, current: u64) -> u32 {
    call(Sysno::NtCancelTimer, &[handle, current])
}

/// `NTSTATUS NtQueryTimer(HANDLE TimerHandle, TIMER_INFORMATION_CLASS
/// TimerInformationClass, PVOID TimerInformation, ULONG
/// TimerInformationLength, PULONG ReturnLength)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryTimer(handle: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryTimer, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtSetTimerEx(HANDLE TimerHandle, TIMER_SET_INFORMATION_CLASS
/// TimerSetInformationClass, PVOID TimerSetInformation, ULONG
/// TimerSetInformationLength)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimerEx(handle: u64, class: u32, info: u64, length: u32) -> u32 {
    call(Sysno::NtSetTimerEx, &[handle, class as u64, info, length as u64])
}

/// `NTSTATUS NtQueryTimerResolution(PULONG MaximumTime, PULONG MinimumTime,
/// PULONG CurrentTime)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryTimerResolution(minimum: u64, maximum: u64, current: u64) -> u32 {
    call(Sysno::NtQueryTimerResolution, &[minimum, maximum, current])
}

/// `NTSTATUS NtSetTimerResolution(ULONG DesiredTime, BOOLEAN SetResolution,
/// PULONG ActualTime)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimerResolution(desired: u32, set: u8, current: u64) -> u32 {
    call(Sysno::NtSetTimerResolution, &[desired as u64, set as u64, current])
}

/// `NTSTATUS NtCreateTimer2(PHANDLE TimerHandle, PVOID Reserved1,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG Attributes, ACCESS_MASK
/// DesiredAccess)` (D345; the order native timer probe run r1 confirmed)
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateTimer2(handle: u64, reserved: u64, oa: u64, attributes: u32, access: u32) -> u32 {
    call(Sysno::NtCreateTimer2, &[handle, reserved, oa, attributes as u64, access as u64])
}

/// `NTSTATUS NtSetTimer2(HANDLE TimerHandle, PLARGE_INTEGER DueTime,
/// PLARGE_INTEGER Period, PT2_SET_PARAMETERS Parameters)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimer2(handle: u64, due: u64, period: u64, params: u64) -> u32 {
    call(Sysno::NtSetTimer2, &[handle, due, period, params])
}

/// `NTSTATUS NtCancelTimer2(HANDLE TimerHandle, PT2_CANCEL_PARAMETERS
/// Parameters)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelTimer2(handle: u64, params: u64) -> u32 {
    call(Sysno::NtCancelTimer2, &[handle, params])
}

/// `NTSTATUS NtQueueApcThreadEx(HANDLE ThreadHandle, HANDLE
/// UserApcReserveHandle, PPS_APC_ROUTINE ApcRoutine, PVOID ApcArgument1,
/// PVOID ApcArgument2, PVOID ApcArgument3)` (D349): a NULL reserve handle
/// queues as `NtQueueApcThread`; a special user APC is not supported.
#[unsafe(no_mangle)]
pub extern "system" fn NtQueueApcThreadEx(thread: u64, reserve: u64, routine: u64, a1: u64, a2: u64, a3: u64) -> u32 {
    call(Sysno::NtQueueApcThreadEx, &[thread, reserve, routine, a1, a2, a3])
}

/// `NTSTATUS NtAlertResumeThread(HANDLE ThreadHandle, PULONG
/// PreviousSuspendCount)` (D349)
#[unsafe(no_mangle)]
pub extern "system" fn NtAlertResumeThread(thread: u64, previous: u64) -> u32 {
    call(Sysno::NtAlertResumeThread, &[thread, previous])
}

/// `NTSTATUS NtQueueApcThread(HANDLE ThreadHandle, PPS_APC_ROUTINE ApcRoutine,
/// PVOID ApcArgument1, PVOID ApcArgument2, PVOID ApcArgument3)` (D245)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueueApcThread(thread: u64, routine: u64, a1: u64, a2: u64, a3: u64) -> u32 {
    call(Sysno::NtQueueApcThread, &[thread, routine, a1, a2, a3])
}

/// `NTSTATUS NtWaitForSingleObject(HANDLE Handle, BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForSingleObject(handle: u64, alertable: u8, timeout: u64) -> u32 {
    body_NtWaitForSingleObject(handle, alertable, timeout)
}

/// `NtWaitForSingleObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtWaitForSingleObject(handle: u64, alertable: u8, timeout: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtWaitForSingleObject(handle, alertable, timeout)
}

/// The body `NtWaitForSingleObject` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtWaitForSingleObject(handle: u64, alertable: u8, timeout: u64) -> u32 {
    after_wait(call(Sysno::NtWaitForSingleObject, &[handle, alertable as u64, timeout]))
}

/// `NTSTATUS NtWaitForMultipleObjects(ULONG Count, HANDLE Handles[], WAIT_TYPE WaitType,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForMultipleObjects(
    count: u32,
    handles: u64,
    wait_type: u32,
    alertable: u8,
    timeout: u64,
) -> u32 {
    body_NtWaitForMultipleObjects(count, handles, wait_type, alertable, timeout)
}

/// `NtWaitForMultipleObjects` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtWaitForMultipleObjects(
    count: u32,
    handles: u64,
    wait_type: u32,
    alertable: u8,
    timeout: u64,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtWaitForMultipleObjects(count, handles, wait_type, alertable, timeout)
}

/// The body `NtWaitForMultipleObjects` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtWaitForMultipleObjects(
    count: u32,
    handles: u64,
    wait_type: u32,
    alertable: u8,
    timeout: u64,
) -> u32 {
    let args = [count as u64, handles, wait_type as u64, alertable as u64, timeout];
    after_wait(call(Sysno::NtWaitForMultipleObjects, &args))
}

/// `NTSTATUS NtSignalAndWaitForSingleObject(HANDLE SignalHandle, HANDLE WaitHandle,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSignalAndWaitForSingleObject(signal: u64, wait: u64, alertable: u8, timeout: u64) -> u32 {
    body_NtSignalAndWaitForSingleObject(signal, wait, alertable, timeout)
}

/// `NtSignalAndWaitForSingleObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtSignalAndWaitForSingleObject(
    signal: u64,
    wait: u64,
    alertable: u8,
    timeout: u64,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtSignalAndWaitForSingleObject(signal, wait, alertable, timeout)
}

/// The body `NtSignalAndWaitForSingleObject` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtSignalAndWaitForSingleObject(signal: u64, wait: u64, alertable: u8, timeout: u64) -> u32 {
    after_wait(call(Sysno::NtSignalAndWaitForSingleObject, &[signal, wait, alertable as u64, timeout]))
}

// ------------------------------------------------------------ M11: keyed events (D978)

/// `NTSTATUS NtCreateKeyedEvent(PHANDLE KeyedEventHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateKeyedEvent(handle: u64, access: u32, oa: u64, flags: u32) -> u32 {
    call(Sysno::NtCreateKeyedEvent, &[handle, access as u64, oa, flags as u64])
}

/// `NTSTATUS NtOpenKeyedEvent(PHANDLE KeyedEventHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKeyedEvent(handle: u64, access: u32, oa: u64) -> u32 {
    call(Sysno::NtOpenKeyedEvent, &[handle, access as u64, oa])
}

/// `NTSTATUS NtWaitForKeyedEvent(HANDLE KeyedEventHandle, PVOID Key,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForKeyedEvent(handle: u64, key: u64, alertable: u8, timeout: u64) -> u32 {
    body_NtWaitForKeyedEvent(handle, key, alertable, timeout)
}

/// `NtWaitForKeyedEvent` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtWaitForKeyedEvent(handle: u64, key: u64, alertable: u8, timeout: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtWaitForKeyedEvent(handle, key, alertable, timeout)
}

/// The body `NtWaitForKeyedEvent` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtWaitForKeyedEvent(handle: u64, key: u64, alertable: u8, timeout: u64) -> u32 {
    after_wait(call(Sysno::NtWaitForKeyedEvent, &[handle, key, alertable as u64, timeout]))
}

/// `NTSTATUS NtReleaseKeyedEvent(HANDLE KeyedEventHandle, PVOID Key,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReleaseKeyedEvent(handle: u64, key: u64, alertable: u8, timeout: u64) -> u32 {
    body_NtReleaseKeyedEvent(handle, key, alertable, timeout)
}

/// `NtReleaseKeyedEvent` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtReleaseKeyedEvent(handle: u64, key: u64, alertable: u8, timeout: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtReleaseKeyedEvent(handle, key, alertable, timeout)
}

/// The body `NtReleaseKeyedEvent` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtReleaseKeyedEvent(handle: u64, key: u64, alertable: u8, timeout: u64) -> u32 {
    after_wait(call(Sysno::NtReleaseKeyedEvent, &[handle, key, alertable as u64, timeout]))
}

// ------------------------------------------- M11: \KnownDlls (D984)

/// `NTSTATUS NtOpenDirectoryObject(PHANDLE DirectoryHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenDirectoryObject(handle: u64, access: u32, oa: u64) -> u32 {
    call(Sysno::NtOpenDirectoryObject, &[handle, access as u64, oa])
}

/// `NTSTATUS NtQueryDirectoryObject(HANDLE DirectoryHandle, PVOID Buffer,
/// ULONG Length, BOOLEAN ReturnSingleEntry, BOOLEAN RestartScan, PULONG
/// Context, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDirectoryObject(
    handle: u64,
    buffer: u64,
    length: u32,
    single: u8,
    restart: u8,
    context: u64,
    return_length: u64,
) -> u32 {
    body_NtQueryDirectoryObject(handle, buffer, length, single, restart, context, return_length)
}

/// `NtQueryDirectoryObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtQueryDirectoryObject(
    handle: u64,
    buffer: u64,
    length: u32,
    single: u8,
    restart: u8,
    context: u64,
    return_length: u64,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtQueryDirectoryObject(handle, buffer, length, single, restart, context, return_length)
}

/// The body `NtQueryDirectoryObject` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtQueryDirectoryObject(
    handle: u64,
    buffer: u64,
    length: u32,
    single: u8,
    restart: u8,
    context: u64,
    return_length: u64,
) -> u32 {
    call(
        Sysno::NtQueryDirectoryObject,
        &[handle, buffer, length as u64, single as u64, restart as u64, context, return_length],
    )
}

/// `NTSTATUS NtOpenSymbolicLinkObject(PHANDLE LinkHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSymbolicLinkObject(handle: u64, access: u32, oa: u64) -> u32 {
    call(Sysno::NtOpenSymbolicLinkObject, &[handle, access as u64, oa])
}

/// `NTSTATUS NtQuerySymbolicLinkObject(HANDLE LinkHandle, PUNICODE_STRING
/// LinkTarget, PULONG ReturnedLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySymbolicLinkObject(handle: u64, target: u64, return_length: u64) -> u32 {
    call(Sysno::NtQuerySymbolicLinkObject, &[handle, target, return_length])
}

// ------------------------------------------------------------ M6: threads

/// `NTSTATUS NtCreateThreadEx(PHANDLE ThreadHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, HANDLE ProcessHandle, PVOID StartRoutine,
/// PVOID Argument, ULONG CreateFlags, SIZE_T ZeroBits, SIZE_T StackSize,
/// SIZE_T MaximumStackSize, PPS_ATTRIBUTE_LIST AttributeList)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateThreadEx(
    handle: u64,
    access: u32,
    oa: u64,
    process: u64,
    start: u64,
    argument: u64,
    flags: u32,
    zero_bits: u64,
    stack_size: u64,
    max_stack_size: u64,
    attributes: u64,
) -> u32 {
    let args = [
        handle,
        access as u64,
        oa,
        process,
        start,
        argument,
        flags as u64,
        zero_bits,
        stack_size,
        max_stack_size,
        attributes,
    ];
    call(Sysno::NtCreateThreadEx, &args)
}

/// `NTSTATUS NtTerminateThread(HANDLE ThreadHandle, NTSTATUS ExitStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateThread(thread: u64, exit_status: u32) -> u32 {
    call(Sysno::NtTerminateThread, &[thread, exit_status as u64])
}

/// `NTSTATUS NtResumeThread(HANDLE ThreadHandle, PULONG PreviousSuspendCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtResumeThread(thread: u64, previous: u64) -> u32 {
    call(Sysno::NtResumeThread, &[thread, previous])
}

/// `NTSTATUS NtSuspendThread(HANDLE ThreadHandle, PULONG PreviousSuspendCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSuspendThread(thread: u64, previous: u64) -> u32 {
    call(Sysno::NtSuspendThread, &[thread, previous])
}

/// `NTSTATUS NtOpenThread(PHANDLE ThreadHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PCLIENT_ID ClientId)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThread(handle: u64, access: u32, oa: u64, client_id: u64) -> u32 {
    call(Sysno::NtOpenThread, &[handle, access as u64, oa, client_id])
}

/// `NTSTATUS NtOpenProcess(PHANDLE ProcessHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PCLIENT_ID ClientId)` (D278)
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcess(handle: u64, access: u32, oa: u64, client_id: u64) -> u32 {
    call(Sysno::NtOpenProcess, &[handle, access as u64, oa, client_id])
}

/// `NTSTATUS NtGetNextProcess(HANDLE ProcessHandle, ACCESS_MASK DesiredAccess,
/// ULONG HandleAttributes, ULONG Flags, PHANDLE NewProcessHandle)` (D278)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetNextProcess(process: u64, access: u32, attributes: u32, flags: u32, out: u64) -> u32 {
    call(Sysno::NtGetNextProcess, &[process, access as u64, attributes as u64, flags as u64, out])
}

/// `NTSTATUS NtGetNextThread(HANDLE ProcessHandle, HANDLE ThreadHandle,
/// ACCESS_MASK DesiredAccess, ULONG HandleAttributes, ULONG Flags, PHANDLE
/// NewThreadHandle)` (D989)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetNextThread(
    process: u64,
    thread: u64,
    access: u32,
    attributes: u32,
    flags: u32,
    out: u64,
) -> u32 {
    call(Sysno::NtGetNextThread, &[process, thread, access as u64, attributes as u64, flags as u64, out])
}

/// `NTSTATUS NtSetInformationProcess(HANDLE ProcessHandle, PROCESSINFOCLASS
/// ProcessInformationClass, PVOID ProcessInformation, ULONG
/// ProcessInformationLength)` (D990): `ProcessInstrumentationCallback`
/// only. The NT layer checks the call; the callback, once accepted, is
/// installed here (icb.rs): the address alone, or the third member of the
/// 16-byte form.
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationProcess(process: u64, class: u32, info: u64, length: u32) -> u32 {
    body_NtSetInformationProcess(process, class, info, length)
}

/// `NtSetInformationProcess` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtSetInformationProcess(process: u64, class: u32, info: u64, length: u32) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtSetInformationProcess(process, class, info, length)
}

/// The body `NtSetInformationProcess` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtSetInformationProcess(process: u64, class: u32, info: u64, length: u32) -> u32 {
    let s = call(Sysno::NtSetInformationProcess, &[process, class as u64, info, length as u64]);
    if s == 0 && class == nt_types::memory::PROCESS_INSTRUMENTATION_CALLBACK {
        let at = if length == 16 { info + 8 } else { info };
        crate::icb::set(GuestPtr::<u64>::new(at).read());
    }
    s
}

/// `NTSTATUS NtReadVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// PVOID Buffer, SIZE_T NumberOfBytesToRead, PSIZE_T NumberOfBytesRead)`
/// (D988)
#[unsafe(no_mangle)]
pub extern "system" fn NtReadVirtualMemory(process: u64, base: u64, buffer: u64, size: u64, read: u64) -> u32 {
    call(Sysno::NtReadVirtualMemory, &[process, base, buffer, size, read])
}

/// `NTSTATUS NtCreateUserProcess(PHANDLE ProcessHandle, PHANDLE
/// ThreadHandle, ACCESS_MASK ProcessDesiredAccess, ACCESS_MASK
/// ThreadDesiredAccess, POBJECT_ATTRIBUTES ProcessObjectAttributes,
/// POBJECT_ATTRIBUTES ThreadObjectAttributes, ULONG ProcessFlags, ULONG
/// ThreadFlags, PRTL_USER_PROCESS_PARAMETERS ProcessParameters,
/// PPS_CREATE_INFO CreateInfo, PPS_ATTRIBUTE_LIST AttributeList)` (D991)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateUserProcess(
    process: u64,
    thread: u64,
    process_access: u32,
    thread_access: u32,
    process_oa: u64,
    thread_oa: u64,
    process_flags: u32,
    thread_flags: u32,
    parameters: u64,
    create_info: u64,
    attributes: u64,
) -> u32 {
    body_NtCreateUserProcess(
        process,
        thread,
        process_access,
        thread_access,
        process_oa,
        thread_oa,
        process_flags,
        thread_flags,
        parameters,
        create_info,
        attributes,
    )
}

/// `NtCreateUserProcess` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtCreateUserProcess(
    process: u64,
    thread: u64,
    process_access: u32,
    thread_access: u32,
    process_oa: u64,
    thread_oa: u64,
    process_flags: u32,
    thread_flags: u32,
    parameters: u64,
    create_info: u64,
    attributes: u64,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtCreateUserProcess(
        process,
        thread,
        process_access,
        thread_access,
        process_oa,
        thread_oa,
        process_flags,
        thread_flags,
        parameters,
        create_info,
        attributes,
    )
}

/// The body `NtCreateUserProcess` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtCreateUserProcess(
    process: u64,
    thread: u64,
    process_access: u32,
    thread_access: u32,
    process_oa: u64,
    thread_oa: u64,
    process_flags: u32,
    thread_flags: u32,
    parameters: u64,
    create_info: u64,
    attributes: u64,
) -> u32 {
    call(
        Sysno::NtCreateUserProcess,
        &[
            process,
            thread,
            process_access as u64,
            thread_access as u64,
            process_oa,
            thread_oa,
            process_flags as u64,
            thread_flags as u64,
            parameters,
            create_info,
            attributes,
        ],
    )
}

/// `NTSTATUS NtQueryInformationThread(HANDLE ThreadHandle, THREADINFOCLASS
/// ThreadInformationClass, PVOID ThreadInformation, ULONG ThreadInformationLength,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationThread(thread: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    call(Sysno::NtQueryInformationThread, &[thread, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtSetInformationThread(HANDLE ThreadHandle, THREADINFOCLASS
/// ThreadInformationClass, PVOID ThreadInformation, ULONG ThreadInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationThread(thread: u64, class: u32, info: u64, length: u32) -> u32 {
    call(Sysno::NtSetInformationThread, &[thread, class as u64, info, length as u64])
}

/// `NTSTATUS NtDelayExecution(BOOLEAN Alertable, PLARGE_INTEGER DelayInterval)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDelayExecution(alertable: u8, interval: u64) -> u32 {
    body_NtDelayExecution(alertable, interval)
}

/// `NtDelayExecution` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtDelayExecution(alertable: u8, interval: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtDelayExecution(alertable, interval)
}

/// The body `NtDelayExecution` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtDelayExecution(alertable: u8, interval: u64) -> u32 {
    after_wait(call(Sysno::NtDelayExecution, &[alertable as u64, interval]))
}

/// `NTSTATUS NtTestAlert(VOID)` (D246): with no alert pending, the queued
/// APCs run here and the call returns `STATUS_SUCCESS` (D248, D249).
#[unsafe(no_mangle)]
pub extern "system" fn NtTestAlert() -> u32 {
    let status = call(Sysno::NtTestAlert, &[]);
    if status == NtStatus::SUCCESS.to_raw() {
        deliver_user_apcs();
    }
    status
}

/// `NTSTATUS NtAlertThread(HANDLE ThreadHandle)` (D246)
#[unsafe(no_mangle)]
pub extern "system" fn NtAlertThread(thread: u64) -> u32 {
    call(Sysno::NtAlertThread, &[thread])
}

/// `NTSTATUS NtYieldExecution(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn NtYieldExecution() -> u32 {
    call(Sysno::NtYieldExecution, &[])
}

/// `NTSTATUS NtFlushProcessWriteBuffers(VOID)` (D832): a write barrier
/// across the process's threads.
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushProcessWriteBuffers() -> u32 {
    call(Sysno::NtFlushProcessWriteBuffers, &[])
}

/// `NTSTATUS NtWaitForAlertByThreadId(PVOID Address, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForAlertByThreadId(address: u64, timeout: u64) -> u32 {
    call(Sysno::NtWaitForAlertByThreadId, &[address, timeout])
}

/// `NTSTATUS NtAlertThreadByThreadId(HANDLE ThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAlertThreadByThreadId(thread_id: u64) -> u32 {
    call(Sysno::NtAlertThreadByThreadId, &[thread_id])
}

/// `NTSTATUS LdrShutdownThread(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrShutdownThread() -> u32 {
    call(Sysno::LdrShutdownThread, &[])
}

/// `NTSTATUS LdrLockLoaderLock(ULONG Flags, PULONG Disposition, PULONG_PTR Cookie)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrLockLoaderLock(flags: u32, disposition: u64, cookie: u64) -> u32 {
    call(Sysno::LdrLockLoaderLock, &[flags as u64, disposition, cookie])
}

/// `NTSTATUS LdrUnlockLoaderLock(ULONG Flags, ULONG_PTR Cookie)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnlockLoaderLock(flags: u32, cookie: u64) -> u32 {
    call(Sysno::LdrUnlockLoaderLock, &[flags as u64, cookie])
}

// M8b: file sections and views (D170).

/// `NTSTATUS NtCreateSection(PHANDLE SectionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PLARGE_INTEGER MaximumSize,
/// ULONG SectionPageProtection, ULONG AllocationAttributes, HANDLE FileHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSection(
    handle: u64,
    access: u32,
    attributes: u64,
    max_size: u64,
    protection: u32,
    allocation: u32,
    file: u64,
) -> u32 {
    let args = [handle, access as u64, attributes, max_size, protection as u64, allocation as u64, file];
    call(Sysno::NtCreateSection, &args)
}

/// `NTSTATUS NtCreateSectionEx(PHANDLE SectionHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, PLARGE_INTEGER
/// MaximumSize, ULONG SectionPageProtection, ULONG AllocationAttributes,
/// HANDLE FileHandle, PMEM_EXTENDED_PARAMETER ExtendedParameters, ULONG
/// ExtendedParameterCount)` (D1010): without extended parameters it is
/// `NtCreateSection`; with any, `STATUS_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSectionEx(
    handle: u64,
    access: u32,
    attributes: u64,
    max_size: u64,
    protection: u32,
    allocation: u32,
    file: u64,
    _extended: u64,
    count: u32,
) -> u32 {
    body_NtCreateSectionEx(handle, access, attributes, max_size, protection, allocation, file, _extended, count)
}

/// `NtCreateSectionEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtCreateSectionEx(
    handle: u64,
    access: u32,
    attributes: u64,
    max_size: u64,
    protection: u32,
    allocation: u32,
    file: u64,
    _extended: u64,
    count: u32,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtCreateSectionEx(handle, access, attributes, max_size, protection, allocation, file, _extended, count)
}

/// The body `NtCreateSectionEx` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtCreateSectionEx(
    handle: u64,
    access: u32,
    attributes: u64,
    max_size: u64,
    protection: u32,
    allocation: u32,
    file: u64,
    _extended: u64,
    count: u32,
) -> u32 {
    if count != 0 {
        return NtStatus::NOT_SUPPORTED.to_raw();
    }
    NtCreateSection(handle, access, attributes, max_size, protection, allocation, file)
}

/// `NTSTATUS NtOpenSection(PHANDLE SectionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSection(handle: u64, access: u32, attributes: u64) -> u32 {
    call(Sysno::NtOpenSection, &[handle, access as u64, attributes])
}

/// `NTSTATUS NtMapViewOfSection(HANDLE SectionHandle, HANDLE ProcessHandle,
/// PVOID *BaseAddress, ULONG_PTR ZeroBits, SIZE_T CommitSize,
/// PLARGE_INTEGER SectionOffset, PSIZE_T ViewSize, SECTION_INHERIT InheritDisposition,
/// ULONG AllocationType, ULONG Win32Protect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtMapViewOfSection(
    section: u64,
    process: u64,
    base: u64,
    zero_bits: u64,
    commit_size: u64,
    offset: u64,
    size: u64,
    inherit: u32,
    allocation_type: u32,
    protect: u32,
) -> u32 {
    let args = [
        section,
        process,
        base,
        zero_bits,
        commit_size,
        offset,
        size,
        inherit as u64,
        allocation_type as u64,
        protect as u64,
    ];
    call(Sysno::NtMapViewOfSection, &args)
}

/// `NTSTATUS NtQuerySection(HANDLE SectionHandle, SECTION_INFORMATION_CLASS
/// SectionInformationClass, PVOID SectionInformation, SIZE_T
/// SectionInformationLength, PSIZE_T ReturnLength)` (D445)
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySection(section: u64, class: u32, info: u64, length: u64, ret: u64) -> u32 {
    call(Sysno::NtQuerySection, &[section, class as u64, info, length, ret])
}

/// `NTSTATUS NtUnmapViewOfSection(HANDLE ProcessHandle, PVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnmapViewOfSection(process: u64, base: u64) -> u32 {
    call(Sysno::NtUnmapViewOfSection, &[process, base])
}

/// `NTSTATUS NtFlushVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushVirtualMemory(process: u64, base: u64, size: u64, io_status: u64) -> u32 {
    call(Sysno::NtFlushVirtualMemory, &[process, base, size, io_status])
}

// M9 Task 19: the registry calls (D305 to D308).

/// `NTSTATUS NtCreateKey(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG TitleIndex, PUNICODE_STRING Class,
/// ULONG CreateOptions, PULONG Disposition)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateKey(
    key: u64,
    access: u32,
    attributes: u64,
    title_index: u32,
    class: u64,
    options: u32,
    disposition: u64,
) -> u32 {
    let args = [key, access as u64, attributes, title_index as u64, class, options as u64, disposition];
    call(Sysno::NtCreateKey, &args)
}

/// `NTSTATUS NtCreateKeyTransacted(..., ULONG CreateOptions, HANDLE TransactionHandle,
/// PULONG Disposition)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateKeyTransacted(
    key: u64,
    access: u32,
    attributes: u64,
    title_index: u32,
    class: u64,
    options: u32,
    transaction: u64,
    disposition: u64,
) -> u32 {
    let args = [key, access as u64, attributes, title_index as u64, class, options as u64, transaction, disposition];
    call(Sysno::NtCreateKeyTransacted, &args)
}

/// `NTSTATUS NtOpenKey(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKey(key: u64, access: u32, attributes: u64) -> u32 {
    call(Sysno::NtOpenKey, &[key, access as u64, attributes])
}

/// `NTSTATUS NtOpenKeyEx(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG OpenOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKeyEx(key: u64, access: u32, attributes: u64, options: u32) -> u32 {
    call(Sysno::NtOpenKeyEx, &[key, access as u64, attributes, options as u64])
}

/// `NTSTATUS NtQueryKey(HANDLE KeyHandle, KEY_INFORMATION_CLASS KeyInformationClass,
/// PVOID KeyInformation, ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryKey(key: u64, class: u32, info: u64, length: u32, result: u64) -> u32 {
    call(Sysno::NtQueryKey, &[key, class as u64, info, length as u64, result])
}

/// `NTSTATUS NtEnumerateKey(HANDLE KeyHandle, ULONG Index,
/// KEY_INFORMATION_CLASS KeyInformationClass, PVOID KeyInformation, ULONG Length,
/// PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtEnumerateKey(key: u64, index: u32, class: u32, info: u64, length: u32, result: u64) -> u32 {
    call(Sysno::NtEnumerateKey, &[key, index as u64, class as u64, info, length as u64, result])
}

/// `NTSTATUS NtQueryValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName,
/// KEY_VALUE_INFORMATION_CLASS KeyValueInformationClass, PVOID KeyValueInformation,
/// ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryValueKey(key: u64, name: u64, class: u32, info: u64, length: u32, result: u64) -> u32 {
    call(Sysno::NtQueryValueKey, &[key, name, class as u64, info, length as u64, result])
}

/// `NTSTATUS NtEnumerateValueKey(HANDLE KeyHandle, ULONG Index,
/// KEY_VALUE_INFORMATION_CLASS KeyValueInformationClass, PVOID KeyValueInformation,
/// ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtEnumerateValueKey(
    key: u64,
    index: u32,
    class: u32,
    info: u64,
    length: u32,
    result: u64,
) -> u32 {
    call(Sysno::NtEnumerateValueKey, &[key, index as u64, class as u64, info, length as u64, result])
}

/// `NTSTATUS NtSetValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName,
/// ULONG TitleIndex, ULONG Type, PVOID Data, ULONG DataSize)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetValueKey(key: u64, name: u64, title_index: u32, ty: u32, data: u64, size: u32) -> u32 {
    call(Sysno::NtSetValueKey, &[key, name, title_index as u64, ty as u64, data, size as u64])
}

/// `NTSTATUS NtDeleteKey(HANDLE KeyHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeleteKey(key: u64) -> u32 {
    call(Sysno::NtDeleteKey, &[key])
}

/// `NTSTATUS NtDeleteValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeleteValueKey(key: u64, name: u64) -> u32 {
    call(Sysno::NtDeleteValueKey, &[key, name])
}

/// `NTSTATUS NtFlushKey(HANDLE KeyHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushKey(key: u64) -> u32 {
    call(Sysno::NtFlushKey, &[key])
}

/// `NTSTATUS NtRenameKey(HANDLE KeyHandle, PUNICODE_STRING NewName)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRenameKey(key: u64, name: u64) -> u32 {
    call(Sysno::NtRenameKey, &[key, name])
}

/// `NTSTATUS NtSetInformationKey(HANDLE KeyHandle,
/// KEY_SET_INFORMATION_CLASS KeySetInformationClass, PVOID KeySetInformation,
/// ULONG KeySetInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationKey(key: u64, class: u32, info: u64, length: u32) -> u32 {
    call(Sysno::NtSetInformationKey, &[key, class as u64, info, length as u64])
}

/// `NTSTATUS NtQueryMultipleValueKey(HANDLE KeyHandle, PKEY_VALUE_ENTRY ValueEntries,
/// ULONG EntryCount, PVOID ValueBuffer, PULONG BufferLength, PULONG RequiredBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryMultipleValueKey(
    key: u64,
    entries: u64,
    count: u32,
    buffer: u64,
    length: u64,
    required: u64,
) -> u32 {
    call(Sysno::NtQueryMultipleValueKey, &[key, entries, count as u64, buffer, length, required])
}

/// A synchronous notify request waits in ntdll (D306): it is armed as an
/// asynchronous one with the caller's event or a private one, then waited
/// for alertably. A request a queued change completed at once returns
/// `STATUS_NOTIFY_ENUM_DIR` (r4 `notify-nt-sync-queued`).
fn notify_sync(nr: Sysno, mut args: [u64; 12], argc: usize, event_at: usize, io_status: u64) -> u32 {
    let async_at = argc - 1;
    if args[async_at] as u8 != 0 {
        return call(nr, &args[..argc]);
    }
    let mut private = 0u64;
    let event = if args[event_at] != 0 {
        args[event_at]
    } else {
        // NotificationEvent, not signalled.
        if NtCreateEvent(addr_of(&mut private), 0x1F_0003, 0, 0, 0) != 0 {
            return NtStatus::INSUFFICIENT_RESOURCES.to_raw();
        }
        private
    };
    args[event_at] = event;
    args[async_at] = 1;
    let mut status = call(nr, &args[..argc]);
    if status == NtStatus::SUCCESS.to_raw() {
        status = NtStatus::NOTIFY_ENUM_DIR.to_raw();
    } else if status == NtStatus::PENDING.to_raw() {
        status = NtWaitForSingleObject(event, 1, 0);
        if status == NtStatus::SUCCESS.to_raw() && io_status != 0 {
            status = read_u32(io_status);
        }
    }
    if private != 0 {
        NtClose(private);
    }
    status
}

/// `NTSTATUS NtNotifyChangeKey(HANDLE KeyHandle, HANDLE Event,
/// PIO_APC_ROUTINE ApcRoutine, PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock,
/// ULONG CompletionFilter, BOOLEAN WatchTree, PVOID Buffer, ULONG BufferSize,
/// BOOLEAN Asynchronous)` (D306)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeKey(
    key: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    filter: u32,
    watch_tree: u8,
    buffer: u64,
    size: u32,
    asynchronous: u8,
) -> u32 {
    body_NtNotifyChangeKey(
        key,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        size,
        asynchronous,
    )
}

/// `NtNotifyChangeKey` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtNotifyChangeKey(
    key: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    filter: u32,
    watch_tree: u8,
    buffer: u64,
    size: u32,
    asynchronous: u8,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtNotifyChangeKey(
        key,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        size,
        asynchronous,
    )
}

/// The body `NtNotifyChangeKey` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtNotifyChangeKey(
    key: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    filter: u32,
    watch_tree: u8,
    buffer: u64,
    size: u32,
    asynchronous: u8,
) -> u32 {
    let args = [
        key,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter as u64,
        watch_tree as u64,
        buffer,
        size as u64,
        asynchronous as u64,
        0,
        0,
    ];
    notify_sync(Sysno::NtNotifyChangeKey, args, 10, 1, io_status)
}

/// `NTSTATUS NtNotifyChangeMultipleKeys(HANDLE MasterKeyHandle, ULONG Count,
/// OBJECT_ATTRIBUTES SubordinateObjects[], HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, ULONG CompletionFilter,
/// BOOLEAN WatchTree, PVOID Buffer, ULONG BufferSize, BOOLEAN Asynchronous)` (D306)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeMultipleKeys(
    key: u64,
    count: u32,
    subordinate: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    filter: u32,
    watch_tree: u8,
    buffer: u64,
    size: u32,
    asynchronous: u8,
) -> u32 {
    body_NtNotifyChangeMultipleKeys(
        key,
        count,
        subordinate,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        size,
        asynchronous,
    )
}

/// `NtNotifyChangeMultipleKeys` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtNotifyChangeMultipleKeys(
    key: u64,
    count: u32,
    subordinate: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    filter: u32,
    watch_tree: u8,
    buffer: u64,
    size: u32,
    asynchronous: u8,
) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtNotifyChangeMultipleKeys(
        key,
        count,
        subordinate,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        size,
        asynchronous,
    )
}

/// The body `NtNotifyChangeMultipleKeys` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtNotifyChangeMultipleKeys(
    key: u64,
    count: u32,
    subordinate: u64,
    event: u64,
    apc_routine: u64,
    apc_context: u64,
    io_status: u64,
    filter: u32,
    watch_tree: u8,
    buffer: u64,
    size: u32,
    asynchronous: u8,
) -> u32 {
    let args = [
        key,
        count as u64,
        subordinate,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter as u64,
        watch_tree as u64,
        buffer,
        size as u64,
        asynchronous as u64,
    ];
    notify_sync(Sysno::NtNotifyChangeMultipleKeys, args, 12, 3, io_status)
}

/// `NTSTATUS NtLoadKey(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES SourceFile)`
#[unsafe(no_mangle)]
pub extern "system" fn NtLoadKey(target: u64, file: u64) -> u32 {
    call(Sysno::NtLoadKey, &[target, file])
}

/// `NTSTATUS NtLoadKeyEx(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES SourceFile,
/// ULONG Flags, HANDLE TrustClassKey, HANDLE Event, ACCESS_MASK DesiredAccess,
/// PHANDLE RootHandle, PIO_STATUS_BLOCK IoStatus)` (D308)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtLoadKeyEx(
    target: u64,
    file: u64,
    flags: u32,
    trust_class: u64,
    event: u64,
    access: u32,
    root: u64,
    io_status: u64,
) -> u32 {
    let args = [target, file, flags as u64, trust_class, event, access as u64, root, io_status];
    call(Sysno::NtLoadKeyEx, &args)
}

/// `NTSTATUS NtUnloadKey(POBJECT_ATTRIBUTES TargetKey)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnloadKey(target: u64) -> u32 {
    call(Sysno::NtUnloadKey, &[target])
}

/// `NTSTATUS NtUnloadKeyEx(POBJECT_ATTRIBUTES TargetKey, HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnloadKeyEx(target: u64, event: u64) -> u32 {
    call(Sysno::NtUnloadKeyEx, &[target, event])
}

/// `NTSTATUS NtSaveKey(HANDLE KeyHandle, HANDLE FileHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSaveKey(key: u64, file: u64) -> u32 {
    call(Sysno::NtSaveKey, &[key, file])
}

/// `NTSTATUS NtSaveKeyEx(HANDLE KeyHandle, HANDLE FileHandle, ULONG Format)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSaveKeyEx(key: u64, file: u64, format: u32) -> u32 {
    call(Sysno::NtSaveKeyEx, &[key, file, format as u64])
}

/// `NTSTATUS NtRestoreKey(HANDLE KeyHandle, HANDLE FileHandle, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRestoreKey(key: u64, file: u64, flags: u32) -> u32 {
    call(Sysno::NtRestoreKey, &[key, file, flags as u64])
}

/// `NTSTATUS NtReplaceKey(POBJECT_ATTRIBUTES NewFile, HANDLE TargetHandle,
/// POBJECT_ATTRIBUTES OldFile)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReplaceKey(new_file: u64, key: u64, old_file: u64) -> u32 {
    call(Sysno::NtReplaceKey, &[new_file, key, old_file])
}

/// `NTSTATUS NtCompactKeys(ULONG Count, HANDLE KeyArray[])`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompactKeys(count: u32, keys: u64) -> u32 {
    call(Sysno::NtCompactKeys, &[count as u64, keys])
}

/// `NTSTATUS NtCompressKey(HANDLE Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompressKey(key: u64) -> u32 {
    call(Sysno::NtCompressKey, &[key])
}

/// `NTSTATUS NtQueryOpenSubKeys(POBJECT_ATTRIBUTES TargetKey, PULONG HandleCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryOpenSubKeys(target: u64, count: u64) -> u32 {
    call(Sysno::NtQueryOpenSubKeys, &[target, count])
}

/// `NTSTATUS NtQueryOpenSubKeysEx(POBJECT_ATTRIBUTES TargetKey, ULONG BufferLength,
/// PVOID Buffer, PULONG RequiredSize)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryOpenSubKeysEx(target: u64, length: u32, buffer: u64, required: u64) -> u32 {
    call(Sysno::NtQueryOpenSubKeysEx, &[target, length as u64, buffer, required])
}

// ------------------------------------------------------------ M11 (D1111, D1113)

/// `NTSTATUS NtWriteVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// PVOID Buffer, SIZE_T NumberOfBytesToWrite, PSIZE_T NumberOfBytesWritten)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWriteVirtualMemory(process: u64, base: u64, buffer: u64, size: u64, written: u64) -> u32 {
    call(Sysno::NtWriteVirtualMemory, &[process, base, buffer, size, written])
}

/// `NTSTATUS NtLockVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG MapType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtLockVirtualMemory(process: u64, base: u64, size: u64, map: u32) -> u32 {
    call(Sysno::NtLockVirtualMemory, &[process, base, size, map as u64])
}

/// `NTSTATUS NtUnlockVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG MapType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnlockVirtualMemory(process: u64, base: u64, size: u64, map: u32) -> u32 {
    call(Sysno::NtUnlockVirtualMemory, &[process, base, size, map as u64])
}

/// `NTSTATUS NtSetInformationVirtualMemory(HANDLE ProcessHandle,
/// VIRTUAL_MEMORY_INFORMATION_CLASS VmInformationClass, ULONG_PTR
/// NumberOfEntries, PMEMORY_RANGE_ENTRY VirtualAddresses, PVOID
/// VmInformation, ULONG VmInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationVirtualMemory(
    process: u64,
    class: u32,
    count: u64,
    ranges: u64,
    info: u64,
    length: u32,
) -> u32 {
    call(Sysno::NtSetInformationVirtualMemory, &[process, class as u64, count, ranges, info, length as u64])
}

/// `NTSTATUS NtTerminateJobObject(HANDLE JobHandle, NTSTATUS ExitStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateJobObject(job: u64, status: u32) -> u32 {
    call(Sysno::NtTerminateJobObject, &[job, status as u64])
}
