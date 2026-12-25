//! Syscall stubs (plan §4.1). Each builds a [`RawCall`] with its arguments
//! and calls through the gate page; none issues a `syscall` instruction.
//! The `Zw*` names are aliases of the `Nt*` ones (`exports.def`).
//!
//! Argument types follow the SDK's declarations (D1127): pointers are `Ptr`
//! and handles `SPtr` (`u64` on x64, `u32` on i686), widened to `u64` at
//! the top of each body (guest pointers are numbers, plan §4.3); `ULONG` is
//! `u32`; `NTSTATUS` is returned as `u32`. The decoder truncates `ULONG`s
//! again, since the upper halves of their registers are undefined.

use guest_common::field;
use guest_common::ptr::{addr_of, gate_call};
use nt_types::abi::UserApcRecord;
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::{ExceptionRecord, disposition as disp};
use nt_types::{NtStatus, Ptr, RawCall, SPtr, Sysno};

use crate::ptr::GuestPtr;
use crate::ptr::call_user_apc;
use crate::ptr::read_u32;

fn call(nr: Sysno, args: &[u64]) -> u32 {
    let status = gate_call(&RawCall::new(nr, args)).to_raw();
    // Through the instrumentation callback, when one is set (D990).
    crate::icb::after_call(nr, status)
}

// `minwine_call_user_apc(ApcRoutine, ApcArgument1, ApcArgument2,
// ApcArgument3)`: the APC dispatch frame (D249, D251). It calls the routine
// with its three arguments. Its unwind information names an unwind handler
// only, `user_apc_unwind_handler`, so the search phase passes it by and an
// unwind that leaves an APC through it delivers the APCs still queued.
#[cfg(all(windows, target_arch = "x86_64"))]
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
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn user_apc_unwind_handler(record: u64, _frame: u64, _context: u64, _dc: u64) -> u32 {
    let flags = field!(GuestPtr::<ExceptionRecord>::new(record), ExceptionRecord.exception_flags).read();
    if flags & ExceptionRecord::UNWIND != 0 {
        leave_user_apc_frame();
    }
    disp::CONTINUE_SEARCH
}

/// An unwind passes the APC dispatch frame: the APCs still queued run, then
/// the frame is left.
#[cfg_attr(not(windows), allow(dead_code))] // called from the frame's handlers, which are Windows-only
pub(crate) fn leave_user_apc_frame() {
    run_user_apcs();
    call(Sysno::MinwineUserApcFrame, &[APC_FRAME_LEAVE]);
}

/// An alertable wait or delay that returned `STATUS_USER_APC` calls the
/// APCs before it returns (D245, D249).
fn after_wait(status: u32) -> u32 {
    if status == NtStatus::USER_APC.to_raw() {
        deliver_user_apcs();
    }
    status
}

/// `NtGetContextThread`/`NtSetContextThread` on another thread (D792,
/// D1106), and in 32-bit code on any (D1190): the broker answers.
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
    _params: Ptr,
    _options: u32,
    _response: Ptr,
) -> u32 {
    let _params = nt_types::wide(_params);
    let _response = nt_types::wide(_response);
    body_NtRaiseHardError(status, _count, _mask, _params, _options, _response)
}

/// `NtRaiseHardError` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtTerminateProcess(process: SPtr, exit_status: u32) -> u32 {
    let process = nt_types::wide_s(process);
    body_NtTerminateProcess(process, exit_status)
}

/// `NtTerminateProcess` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    buffer: Ptr,
    length: u32,
    byte_offset: Ptr,
    key: Ptr,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let buffer = nt_types::wide(buffer);
    let byte_offset = nt_types::wide(byte_offset);
    let key = nt_types::wide(key);
    let args = [file, event, apc_routine, apc_context, io_status, buffer, length as u64, byte_offset, key];
    call(Sysno::NtWriteFile, &args)
}

/// `NTSTATUS NtReadFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID Buffer, ULONG Length,
/// PLARGE_INTEGER ByteOffset, PULONG Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReadFile(
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    buffer: Ptr,
    length: u32,
    byte_offset: Ptr,
    key: Ptr,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let buffer = nt_types::wide(buffer);
    let byte_offset = nt_types::wide(byte_offset);
    let key = nt_types::wide(key);
    let args = [file, event, apc_routine, apc_context, io_status, buffer, length as u64, byte_offset, key];
    call(Sysno::NtReadFile, &args)
}

/// `NTSTATUS NtCreateFile(PHANDLE FileHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK IoStatusBlock,
/// PLARGE_INTEGER AllocationSize, ULONG FileAttributes, ULONG ShareAccess,
/// ULONG CreateDisposition, ULONG CreateOptions, PVOID EaBuffer, ULONG EaLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateFile(
    handle: Ptr,
    access: u32,
    object_attributes: Ptr,
    io_status: Ptr,
    allocation_size: Ptr,
    file_attributes: u32,
    share_access: u32,
    disposition: u32,
    options: u32,
    ea_buffer: Ptr,
    ea_length: u32,
) -> u32 {
    let handle = nt_types::wide(handle);
    let object_attributes = nt_types::wide(object_attributes);
    let io_status = nt_types::wide(io_status);
    let allocation_size = nt_types::wide(allocation_size);
    let ea_buffer = nt_types::wide(ea_buffer);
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
    handle: Ptr,
    access: u32,
    object_attributes: Ptr,
    io_status: Ptr,
    share_access: u32,
    options: u32,
) -> u32 {
    let handle = nt_types::wide(handle);
    let object_attributes = nt_types::wide(object_attributes);
    let io_status = nt_types::wide(io_status);
    call(Sysno::NtOpenFile, &[handle, access as u64, object_attributes, io_status, share_access as u64, options as u64])
}

/// `NTSTATUS NtClose(HANDLE Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtClose(handle: SPtr) -> u32 {
    let handle = nt_types::wide_s(handle);
    call(Sysno::NtClose, &[handle])
}

/// `NTSTATUS NtQueryInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FileInformation, ULONG Length, FILE_INFORMATION_CLASS FileInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationFile(file: SPtr, io_status: Ptr, info: Ptr, length: u32, class: u32) -> u32 {
    let file = nt_types::wide_s(file);
    let io_status = nt_types::wide(io_status);
    let info = nt_types::wide(info);
    call(Sysno::NtQueryInformationFile, &[file, io_status, info, length as u64, class as u64])
}

/// `NTSTATUS NtSetInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FileInformation, ULONG Length, FILE_INFORMATION_CLASS FileInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationFile(file: SPtr, io_status: Ptr, info: Ptr, length: u32, class: u32) -> u32 {
    let file = nt_types::wide_s(file);
    let io_status = nt_types::wide(io_status);
    let info = nt_types::wide(info);
    call(Sysno::NtSetInformationFile, &[file, io_status, info, length as u64, class as u64])
}

/// `NTSTATUS NtQueryInformationProcess(HANDLE ProcessHandle, PROCESSINFOCLASS
/// ProcessInformationClass, PVOID ProcessInformation, ULONG ProcessInformationLength,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationProcess(process: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryInformationProcess, &[process, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtQuerySystemInformation(SYSTEM_INFORMATION_CLASS SystemInformationClass,
/// PVOID SystemInformation, ULONG SystemInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemInformation(class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQuerySystemInformation, &[class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtQuerySystemInformationEx(SYSTEM_INFORMATION_CLASS SystemInformationClass,
/// PVOID InputBuffer, ULONG InputBufferLength, PVOID SystemInformation, ULONG
/// SystemInformationLength, PULONG ReturnLength)` (D777)
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemInformationEx(
    class: u32,
    input: Ptr,
    input_length: u32,
    info: Ptr,
    length: u32,
    ret: Ptr,
) -> u32 {
    let input = nt_types::wide(input);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQuerySystemInformationEx, &[class as u64, input, input_length as u64, info, length as u64, ret])
}

/// `NTSTATUS NtAllocateVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// ULONG_PTR ZeroBits, PSIZE_T RegionSize, ULONG AllocationType, ULONG Protect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateVirtualMemory(
    process: SPtr,
    base: Ptr,
    zero_bits: Ptr,
    size: Ptr,
    allocation_type: u32,
    protect: u32,
) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let zero_bits = nt_types::wide(zero_bits);
    let size = nt_types::wide(size);
    call(Sysno::NtAllocateVirtualMemory, &[process, base, zero_bits, size, allocation_type as u64, protect as u64])
}

/// `NTSTATUS NtAllocateVirtualMemoryEx(HANDLE ProcessHandle, PVOID
/// *BaseAddress, PSIZE_T RegionSize, ULONG AllocationType, ULONG
/// PageProtection, PMEM_EXTENDED_PARAMETER ExtendedParameters, ULONG
/// ExtendedParameterCount)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateVirtualMemoryEx(
    process: SPtr,
    base: Ptr,
    size: Ptr,
    allocation_type: u32,
    protect: u32,
    parameters: Ptr,
    count: u32,
) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    let parameters = nt_types::wide(parameters);
    body_NtAllocateVirtualMemoryEx(process, base, size, allocation_type, protect, parameters, count)
}

/// `NtAllocateVirtualMemoryEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtFreeVirtualMemory(process: SPtr, base: Ptr, size: Ptr, free_type: u32) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    call(Sysno::NtFreeVirtualMemory, &[process, base, size, free_type as u64])
}

/// `NTSTATUS NtProtectVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG NewProtect, PULONG OldProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtProtectVirtualMemory(process: SPtr, base: Ptr, size: Ptr, new: u32, old: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    let old = nt_types::wide(old);
    call(Sysno::NtProtectVirtualMemory, &[process, base, size, new as u64, old])
}

/// `NTSTATUS NtGetWriteWatch(HANDLE ProcessHandle, ULONG Flags, PVOID
/// BaseAddress, SIZE_T RegionSize, PVOID *UserAddressArray, PULONG_PTR
/// EntriesInUserAddressArray, PULONG Granularity)` (D730)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetWriteWatch(
    process: SPtr,
    flags: u32,
    base: Ptr,
    size: Ptr,
    addresses: Ptr,
    count: Ptr,
    granularity: Ptr,
) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    let addresses = nt_types::wide(addresses);
    let count = nt_types::wide(count);
    let granularity = nt_types::wide(granularity);
    call(Sysno::NtGetWriteWatch, &[process, flags as u64, base, size, addresses, count, granularity])
}

/// `NTSTATUS NtResetWriteWatch(HANDLE ProcessHandle, PVOID BaseAddress,
/// SIZE_T RegionSize)` (D730)
#[unsafe(no_mangle)]
pub extern "system" fn NtResetWriteWatch(process: SPtr, base: Ptr, size: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    call(Sysno::NtResetWriteWatch, &[process, base, size])
}

/// `NTSTATUS NtQueryVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// MEMORY_INFORMATION_CLASS MemoryInformationClass, PVOID MemoryInformation,
/// SIZE_T MemoryInformationLength, PSIZE_T ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryVirtualMemory(
    process: SPtr,
    address: Ptr,
    class: u32,
    info: Ptr,
    length: Ptr,
    ret: Ptr,
) -> u32 {
    let process = nt_types::wide_s(process);
    let address = nt_types::wide(address);
    let info = nt_types::wide(info);
    let length = nt_types::wide(length);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryVirtualMemory, &[process, address, class as u64, info, length, ret])
}

/// `NTSTATUS LdrLoadDll(PWSTR DllPath, PULONG DllCharacteristics,
/// PUNICODE_STRING DllName, PVOID *DllHandle)`: a `Local` call into the
/// runtime's loader (D46). Without a `DllPath`, the DLL directory of
/// `SetDllDirectory` goes as the search path string (D908).
#[unsafe(no_mangle)]
pub extern "system" fn LdrLoadDll(path: Ptr, characteristics: Ptr, name: Ptr, handle: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let characteristics = nt_types::wide(characteristics);
    let name = nt_types::wide(name);
    let handle = nt_types::wide(handle);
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
pub extern "system" fn LdrGetDllHandle(path: Ptr, characteristics: Ptr, name: Ptr, handle: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let characteristics = nt_types::wide(characteristics);
    let name = nt_types::wide(name);
    let handle = nt_types::wide(handle);
    call(Sysno::LdrGetDllHandle, &[path, characteristics, name, handle])
}

/// `NTSTATUS LdrGetProcedureAddress(PVOID DllHandle, PANSI_STRING ProcedureName,
/// ULONG ProcedureNumber, PVOID *ProcedureAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetProcedureAddress(module: Ptr, name: Ptr, ordinal: u32, address: Ptr) -> u32 {
    let module = nt_types::wide(module);
    let name = nt_types::wide(name);
    let address = nt_types::wide(address);
    call(Sysno::LdrGetProcedureAddress, &[module, name, ordinal as u64, address])
}

// ------------------------------------------------------------ M4

/// `NTSTATUS LdrUnloadDll(PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnloadDll(handle: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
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
pub extern "system" fn LdrAddRefDll(flags: u32, handle: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    call(Sysno::LdrAddRefDll, &[flags as u64, handle])
}

/// `NTSTATUS LdrDisableThreadCalloutsForDll(PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrDisableThreadCalloutsForDll(handle: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    call(Sysno::LdrDisableThreadCalloutsForDll, &[handle])
}

/// `NTSTATUS NtQuerySystemTime(PLARGE_INTEGER SystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemTime(time: Ptr) -> u32 {
    let time = nt_types::wide(time);
    call(Sysno::NtQuerySystemTime, &[time])
}

/// `NTSTATUS NtQueryPerformanceCounter(PLARGE_INTEGER PerformanceCounter,
/// PLARGE_INTEGER PerformanceFrequency)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryPerformanceCounter(counter: Ptr, frequency: Ptr) -> u32 {
    let counter = nt_types::wide(counter);
    let frequency = nt_types::wide(frequency);
    call(Sysno::NtQueryPerformanceCounter, &[counter, frequency])
}

/// `NTSTATUS NtFlushInstructionCache(HANDLE ProcessHandle, PVOID BaseAddress, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushInstructionCache(process: SPtr, base: Ptr, length: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let length = nt_types::wide(length);
    call(Sysno::NtFlushInstructionCache, &[process, base, length])
}

/// `NTSTATUS NtQueryAttributesFile(POBJECT_ATTRIBUTES ObjectAttributes,
/// PFILE_BASIC_INFORMATION FileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryAttributesFile(object_attributes: Ptr, info: Ptr) -> u32 {
    let object_attributes = nt_types::wide(object_attributes);
    let info = nt_types::wide(info);
    call(Sysno::NtQueryAttributesFile, &[object_attributes, info])
}

/// `NTSTATUS NtQueryFullAttributesFile(POBJECT_ATTRIBUTES ObjectAttributes,
/// PFILE_NETWORK_OPEN_INFORMATION FileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryFullAttributesFile(object_attributes: Ptr, info: Ptr) -> u32 {
    let object_attributes = nt_types::wide(object_attributes);
    let info = nt_types::wide(info);
    call(Sysno::NtQueryFullAttributesFile, &[object_attributes, info])
}

/// `NTSTATUS NtQueryDirectoryFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID FileInformation, ULONG Length,
/// FILE_INFORMATION_CLASS FileInformationClass, BOOLEAN ReturnSingleEntry,
/// PUNICODE_STRING FileName, BOOLEAN RestartScan)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDirectoryFile(
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    info: Ptr,
    length: u32,
    class: u32,
    single_entry: u8,
    file_name: Ptr,
    restart_scan: u8,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let info = nt_types::wide(info);
    let file_name = nt_types::wide(file_name);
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
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    info: Ptr,
    length: u32,
    class: u32,
    flags: u32,
    file_name: Ptr,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let info = nt_types::wide(info);
    let file_name = nt_types::wide(file_name);
    body_NtQueryDirectoryFileEx(file, event, apc_routine, apc_context, io_status, info, length, class, flags, file_name)
}

/// `NtQueryDirectoryFileEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtDeleteFile(object_attributes: Ptr) -> u32 {
    let object_attributes = nt_types::wide(object_attributes);
    call(Sysno::NtDeleteFile, &[object_attributes])
}

/// `NTSTATUS NtFlushBuffersFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushBuffersFile(file: SPtr, io_status: Ptr) -> u32 {
    let file = nt_types::wide_s(file);
    let io_status = nt_types::wide(io_status);
    call(Sysno::NtFlushBuffersFile, &[file, io_status])
}

/// `NTSTATUS NtCancelIoFileEx(HANDLE FileHandle, PIO_STATUS_BLOCK IoRequestToCancel,
/// PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelIoFileEx(file: SPtr, request: Ptr, io_status: Ptr) -> u32 {
    let file = nt_types::wide_s(file);
    let request = nt_types::wide(request);
    let io_status = nt_types::wide(io_status);
    call(Sysno::NtCancelIoFileEx, &[file, request, io_status])
}

/// `NTSTATUS NtCancelIoFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock)`
/// (D261): the calling thread's requests on the file.
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelIoFile(file: SPtr, io_status: Ptr) -> u32 {
    let file = nt_types::wide_s(file);
    let io_status = nt_types::wide(io_status);
    call(Sysno::NtCancelIoFile, &[file, io_status])
}

/// `NTSTATUS NtCancelSynchronousIoFile(HANDLE ThreadHandle,
/// PIO_STATUS_BLOCK IoRequestToCancel, PIO_STATUS_BLOCK IoStatusBlock)`
/// (D362): the synchronous request the thread waits in.
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelSynchronousIoFile(thread: SPtr, request: Ptr, io_status: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let request = nt_types::wide(request);
    let io_status = nt_types::wide(io_status);
    call(Sysno::NtCancelSynchronousIoFile, &[thread, request, io_status])
}

/// `NTSTATUS NtOpenProcessToken(HANDLE ProcessHandle, ACCESS_MASK
/// DesiredAccess, PHANDLE TokenHandle)` (D543): a read-only token.
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcessToken(process: SPtr, access: u32, token: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let token = nt_types::wide(token);
    call(Sysno::NtOpenProcessToken, &[process, access as u64, token])
}

/// `NTSTATUS NtOpenProcessTokenEx(HANDLE ProcessHandle, ACCESS_MASK
/// DesiredAccess, ULONG HandleAttributes, PHANDLE TokenHandle)` (D543).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcessTokenEx(process: SPtr, access: u32, attributes: u32, token: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let token = nt_types::wide(token);
    call(Sysno::NtOpenProcessTokenEx, &[process, access as u64, attributes as u64, token])
}

/// `NTSTATUS NtQueryInformationToken(HANDLE TokenHandle,
/// TOKEN_INFORMATION_CLASS TokenInformationClass, PVOID TokenInformation,
/// ULONG TokenInformationLength, PULONG ReturnLength)` (D543):
/// `TokenIntegrityLevel` only.
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationToken(token: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let token = nt_types::wide_s(token);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryInformationToken, &[token, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtAdjustPrivilegesToken(HANDLE TokenHandle, BOOLEAN
/// DisableAllPrivileges, PTOKEN_PRIVILEGES NewState, ULONG BufferLength,
/// PTOKEN_PRIVILEGES PreviousState, PULONG ReturnLength)` (D798): the
/// process's own token's privileges.
#[unsafe(no_mangle)]
pub extern "system" fn NtAdjustPrivilegesToken(
    token: SPtr,
    disable_all: u8,
    new_state: Ptr,
    length: u32,
    previous: Ptr,
    ret: Ptr,
) -> u32 {
    let token = nt_types::wide_s(token);
    let new_state = nt_types::wide(new_state);
    let previous = nt_types::wide(previous);
    let ret = nt_types::wide(ret);
    call(Sysno::NtAdjustPrivilegesToken, &[token, u64::from(disable_all), new_state, u64::from(length), previous, ret])
}

/// `NTSTATUS NtQuerySecurityObject(HANDLE Handle, SECURITY_INFORMATION
/// SecurityInformation, PSECURITY_DESCRIPTOR SecurityDescriptor, ULONG
/// Length, PULONG LengthNeeded)` (D844): a key's, a file's or a
/// directory's descriptor, self-relative.
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySecurityObject(handle: SPtr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let sd = nt_types::wide(sd);
    let needed = nt_types::wide(needed);
    call(Sysno::NtQuerySecurityObject, &[handle, u64::from(info), sd, u64::from(length), needed])
}

/// `NTSTATUS NtSetSecurityObject(HANDLE Handle, SECURITY_INFORMATION
/// SecurityInformation, PSECURITY_DESCRIPTOR SecurityDescriptor)` (D844).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetSecurityObject(handle: SPtr, info: u32, sd: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let sd = nt_types::wide(sd);
    call(Sysno::NtSetSecurityObject, &[handle, u64::from(info), sd])
}

/// `NTSTATUS NtCreateJobObject(PHANDLE JobHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateJobObject(job: Ptr, access: u32, attributes: Ptr) -> u32 {
    let job = nt_types::wide(job);
    let attributes = nt_types::wide(attributes);
    call(Sysno::NtCreateJobObject, &[job, u64::from(access), attributes])
}

/// `NTSTATUS NtOpenJobObject(PHANDLE JobHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenJobObject(job: Ptr, access: u32, attributes: Ptr) -> u32 {
    let job = nt_types::wide(job);
    let attributes = nt_types::wide(attributes);
    call(Sysno::NtOpenJobObject, &[job, u64::from(access), attributes])
}

/// `NTSTATUS NtAssignProcessToJobObject(HANDLE JobHandle, HANDLE
/// ProcessHandle)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtAssignProcessToJobObject(job: SPtr, process: SPtr) -> u32 {
    let job = nt_types::wide_s(job);
    let process = nt_types::wide_s(process);
    call(Sysno::NtAssignProcessToJobObject, &[job, process])
}

/// `NTSTATUS NtIsProcessInJob(HANDLE ProcessHandle, HANDLE JobHandle)`
/// (D907): `STATUS_PROCESS_IN_JOB` or `STATUS_PROCESS_NOT_IN_JOB`.
#[unsafe(no_mangle)]
pub extern "system" fn NtIsProcessInJob(process: SPtr, job: SPtr) -> u32 {
    let process = nt_types::wide_s(process);
    let job = nt_types::wide_s(job);
    call(Sysno::NtIsProcessInJob, &[process, job])
}

/// `NTSTATUS NtOpenThreadToken(HANDLE ThreadHandle, ACCESS_MASK
/// DesiredAccess, BOOLEAN OpenAsSelf, PHANDLE TokenHandle)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThreadToken(thread: SPtr, access: u32, as_self: u8, token: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let token = nt_types::wide(token);
    call(Sysno::NtOpenThreadToken, &[thread, access as u64, as_self as u64, token])
}

/// `NTSTATUS NtOpenThreadTokenEx(HANDLE ThreadHandle, ACCESS_MASK
/// DesiredAccess, BOOLEAN OpenAsSelf, ULONG HandleAttributes, PHANDLE
/// TokenHandle)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThreadTokenEx(thread: SPtr, access: u32, as_self: u8, attributes: u32, token: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let token = nt_types::wide(token);
    call(Sysno::NtOpenThreadTokenEx, &[thread, access as u64, as_self as u64, attributes as u64, token])
}

/// `NTSTATUS NtImpersonateThread(HANDLE ServerThreadHandle, HANDLE
/// ClientThreadHandle, PSECURITY_QUALITY_OF_SERVICE SecurityQos)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtImpersonateThread(server: SPtr, client: SPtr, qos: Ptr) -> u32 {
    let server = nt_types::wide_s(server);
    let client = nt_types::wide_s(client);
    let qos = nt_types::wide(qos);
    call(Sysno::NtImpersonateThread, &[server, client, qos])
}

/// `NTSTATUS NtAccessCheck(PSECURITY_DESCRIPTOR SecurityDescriptor, HANDLE
/// ClientToken, ACCESS_MASK DesiredAccess, PGENERIC_MAPPING GenericMapping,
/// PPRIVILEGE_SET PrivilegeSet, PULONG PrivilegeSetLength, PACCESS_MASK
/// GrantedAccess, PNTSTATUS AccessStatus)` (D909).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtAccessCheck(
    sd: Ptr,
    token: SPtr,
    desired: u32,
    mapping: Ptr,
    privileges: Ptr,
    privileges_length: Ptr,
    granted: Ptr,
    status: Ptr,
) -> u32 {
    let sd = nt_types::wide(sd);
    let token = nt_types::wide_s(token);
    let mapping = nt_types::wide(mapping);
    let privileges = nt_types::wide(privileges);
    let privileges_length = nt_types::wide(privileges_length);
    let granted = nt_types::wide(granted);
    let status = nt_types::wide(status);
    let args = [sd, token, desired as u64, mapping, privileges, privileges_length, granted, status];
    call(Sysno::NtAccessCheck, &args)
}

/// `NTSTATUS NtSetInformationJobObject(HANDLE JobHandle,
/// JOBOBJECTINFOCLASS JobObjectInformationClass, PVOID
/// JobObjectInformation, ULONG JobObjectInformationLength)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationJobObject(job: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    let job = nt_types::wide_s(job);
    let info = nt_types::wide(info);
    call(Sysno::NtSetInformationJobObject, &[job, u64::from(class), info, u64::from(length)])
}

/// `NTSTATUS NtQueryInformationJobObject(HANDLE JobHandle,
/// JOBOBJECTINFOCLASS JobObjectInformationClass, PVOID
/// JobObjectInformation, ULONG JobObjectInformationLength, PULONG
/// ReturnLength)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationJobObject(job: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let job = nt_types::wide_s(job);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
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
    handle: Ptr,
    access: u32,
    object_attributes: Ptr,
    io_status: Ptr,
    share_access: u32,
    disposition: u32,
    options: u32,
    pipe_type: u32,
    read_mode: u32,
    completion_mode: u32,
    max_instances: u32,
    inbound_quota: u32,
    outbound_quota: u32,
    default_timeout: Ptr,
) -> u32 {
    let handle = nt_types::wide(handle);
    let object_attributes = nt_types::wide(object_attributes);
    let io_status = nt_types::wide(io_status);
    let default_timeout = nt_types::wide(default_timeout);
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
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    code: u32,
    input: Ptr,
    input_length: u32,
    output: Ptr,
    output_length: u32,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let input = nt_types::wide(input);
    let output = nt_types::wide(output);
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
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    code: u32,
    input: Ptr,
    input_length: u32,
    output: Ptr,
    output_length: u32,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let input = nt_types::wide(input);
    let output = nt_types::wide(output);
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
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    buffer: Ptr,
    length: u32,
    filter: u32,
    watch_tree: u8,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let buffer = nt_types::wide(buffer);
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
#[cfg(not(target_arch = "x86"))]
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
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    buffer: Ptr,
    length: u32,
    filter: u32,
    watch_tree: u8,
    class: u32,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let buffer = nt_types::wide(buffer);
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
pub extern "system" fn NtCreateIoCompletion(handle: Ptr, access: u32, oa: Ptr, count: u32) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtCreateIoCompletion, &[handle, access as u64, oa, count as u64])
}

/// `NTSTATUS NtOpenIoCompletion(PHANDLE IoCompletionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenIoCompletion(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtOpenIoCompletion, &[handle, access as u64, oa])
}

/// `NTSTATUS NtSetIoCompletion(HANDLE IoCompletionHandle, PVOID KeyContext, PVOID ApcContext,
/// NTSTATUS IoStatus, ULONG_PTR IoStatusInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetIoCompletion(port: SPtr, key: Ptr, context: Ptr, status: u32, information: Ptr) -> u32 {
    let port = nt_types::wide_s(port);
    let key = nt_types::wide(key);
    let context = nt_types::wide(context);
    let information = nt_types::wide(information);
    call(Sysno::NtSetIoCompletion, &[port, key, context, status as u64, information])
}

/// `NTSTATUS NtSetIoCompletionEx(HANDLE IoCompletionHandle, HANDLE IoCompletionPacketHandle,
/// PVOID KeyContext, PVOID ApcContext, NTSTATUS IoStatus, ULONG_PTR IoStatusInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetIoCompletionEx(
    port: SPtr,
    reserve: SPtr,
    key: Ptr,
    context: Ptr,
    status: u32,
    information: Ptr,
) -> u32 {
    let port = nt_types::wide_s(port);
    let reserve = nt_types::wide_s(reserve);
    let key = nt_types::wide(key);
    let context = nt_types::wide(context);
    let information = nt_types::wide(information);
    call(Sysno::NtSetIoCompletionEx, &[port, reserve, key, context, status as u64, information])
}

/// `NTSTATUS NtRemoveIoCompletion(HANDLE IoCompletionHandle, PVOID *KeyContext,
/// PVOID *ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRemoveIoCompletion(port: SPtr, key: Ptr, context: Ptr, io_status: Ptr, timeout: Ptr) -> u32 {
    let port = nt_types::wide_s(port);
    let key = nt_types::wide(key);
    let context = nt_types::wide(context);
    let io_status = nt_types::wide(io_status);
    let timeout = nt_types::wide(timeout);
    call(Sysno::NtRemoveIoCompletion, &[port, key, context, io_status, timeout])
}

/// `NTSTATUS NtRemoveIoCompletionEx(HANDLE IoCompletionHandle,
/// PFILE_IO_COMPLETION_INFORMATION IoCompletionInformation, ULONG Count,
/// PULONG NumEntriesRemoved, PLARGE_INTEGER Timeout, BOOLEAN Alertable)`: an
/// alertable removal that returns `STATUS_USER_APC` calls the APCs first.
#[unsafe(no_mangle)]
pub extern "system" fn NtRemoveIoCompletionEx(
    port: SPtr,
    entries: Ptr,
    count: u32,
    removed: Ptr,
    timeout: Ptr,
    alertable: u8,
) -> u32 {
    let port = nt_types::wide_s(port);
    let entries = nt_types::wide(entries);
    let removed = nt_types::wide(removed);
    let timeout = nt_types::wide(timeout);
    body_NtRemoveIoCompletionEx(port, entries, count, removed, timeout, alertable)
}

/// `NtRemoveIoCompletionEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtQueryIoCompletion(port: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let port = nt_types::wide_s(port);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryIoCompletion, &[port, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtQueryVolumeInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FsInformation, ULONG Length, FS_INFORMATION_CLASS FsInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryVolumeInformationFile(
    file: SPtr,
    io_status: Ptr,
    info: Ptr,
    length: u32,
    class: u32,
) -> u32 {
    let file = nt_types::wide_s(file);
    let io_status = nt_types::wide(io_status);
    let info = nt_types::wide(info);
    call(Sysno::NtQueryVolumeInformationFile, &[file, io_status, info, length as u64, class as u64])
}

/// `NTSTATUS NtDuplicateObject(HANDLE SourceProcessHandle, HANDLE SourceHandle,
/// HANDLE TargetProcessHandle, PHANDLE TargetHandle, ACCESS_MASK DesiredAccess,
/// ULONG HandleAttributes, ULONG Options)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDuplicateObject(
    source_process: SPtr,
    source: SPtr,
    target_process: SPtr,
    target: Ptr,
    access: u32,
    attributes: u32,
    options: u32,
) -> u32 {
    let source_process = nt_types::wide_s(source_process);
    let source = nt_types::wide_s(source);
    let target_process = nt_types::wide_s(target_process);
    let target = nt_types::wide(target);
    let args = [source_process, source, target_process, target, access as u64, attributes as u64, options as u64];
    call(Sysno::NtDuplicateObject, &args)
}

/// `NTSTATUS NtQueryObject(HANDLE Handle, OBJECT_INFORMATION_CLASS ObjectInformationClass,
/// PVOID ObjectInformation, ULONG ObjectInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryObject(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryObject, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtSetInformationObject(HANDLE Handle, OBJECT_INFORMATION_CLASS ObjectInformationClass,
/// PVOID ObjectInformation, ULONG ObjectInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationObject(handle: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    let handle = nt_types::wide_s(handle);
    let info = nt_types::wide(info);
    call(Sysno::NtSetInformationObject, &[handle, class as u64, info, length as u64])
}

/// `NTSTATUS NtLockFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PLARGE_INTEGER ByteOffset,
/// PLARGE_INTEGER Length, ULONG Key, BOOLEAN FailImmediately, BOOLEAN ExclusiveLock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtLockFile(
    file: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    offset: Ptr,
    length: Ptr,
    key: u32,
    fail_immediately: u8,
    exclusive: u8,
) -> u32 {
    let file = nt_types::wide_s(file);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let offset = nt_types::wide(offset);
    let length = nt_types::wide(length);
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
pub extern "system" fn NtUnlockFile(file: SPtr, io_status: Ptr, offset: Ptr, length: Ptr, key: u32) -> u32 {
    let file = nt_types::wide_s(file);
    let io_status = nt_types::wide(io_status);
    let offset = nt_types::wide(offset);
    let length = nt_types::wide(length);
    call(Sysno::NtUnlockFile, &[file, io_status, offset, length, key as u64])
}

// ------------------------------------------------------------ M6: sync objects

/// `NTSTATUS NtCreateEvent(PHANDLE EventHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, EVENT_TYPE EventType, BOOLEAN InitialState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateEvent(handle: Ptr, access: u32, oa: Ptr, event_type: u32, initial: u8) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtCreateEvent, &[handle, access as u64, oa, event_type as u64, initial as u64])
}

/// `NTSTATUS NtOpenEvent(PHANDLE EventHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenEvent(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtOpenEvent, &[handle, access as u64, oa])
}

/// `NTSTATUS NtSetEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetEvent(handle: SPtr, previous: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let previous = nt_types::wide(previous);
    call(Sysno::NtSetEvent, &[handle, previous])
}

/// `NTSTATUS NtResetEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtResetEvent(handle: SPtr, previous: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let previous = nt_types::wide(previous);
    call(Sysno::NtResetEvent, &[handle, previous])
}

/// `NTSTATUS NtClearEvent(HANDLE EventHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtClearEvent(handle: SPtr) -> u32 {
    let handle = nt_types::wide_s(handle);
    call(Sysno::NtClearEvent, &[handle])
}

/// `NTSTATUS NtPulseEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtPulseEvent(handle: SPtr, previous: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let previous = nt_types::wide(previous);
    call(Sysno::NtPulseEvent, &[handle, previous])
}

/// `NTSTATUS NtQueryEvent(HANDLE EventHandle, EVENT_INFORMATION_CLASS EventInformationClass,
/// PVOID EventInformation, ULONG EventInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryEvent(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryEvent, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtSetEventBoostPriority(HANDLE EventHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetEventBoostPriority(handle: SPtr) -> u32 {
    let handle = nt_types::wide_s(handle);
    call(Sysno::NtSetEventBoostPriority, &[handle])
}

/// `NTSTATUS NtCreateMutant(PHANDLE MutantHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, BOOLEAN InitialOwner)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateMutant(handle: Ptr, access: u32, oa: Ptr, owner: u8) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtCreateMutant, &[handle, access as u64, oa, owner as u64])
}

/// `NTSTATUS NtOpenMutant(PHANDLE MutantHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenMutant(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtOpenMutant, &[handle, access as u64, oa])
}

/// `NTSTATUS NtReleaseMutant(HANDLE MutantHandle, PLONG PreviousCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReleaseMutant(handle: SPtr, previous: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let previous = nt_types::wide(previous);
    call(Sysno::NtReleaseMutant, &[handle, previous])
}

/// `NTSTATUS NtQueryMutant(HANDLE MutantHandle, MUTANT_INFORMATION_CLASS MutantInformationClass,
/// PVOID MutantInformation, ULONG MutantInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryMutant(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryMutant, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtCreateSemaphore(PHANDLE SemaphoreHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, LONG InitialCount, LONG MaximumCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSemaphore(handle: Ptr, access: u32, oa: Ptr, initial: i32, maximum: i32) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtCreateSemaphore, &[handle, access as u64, oa, initial as u32 as u64, maximum as u32 as u64])
}

/// `NTSTATUS NtOpenSemaphore(PHANDLE SemaphoreHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSemaphore(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtOpenSemaphore, &[handle, access as u64, oa])
}

/// `NTSTATUS NtReleaseSemaphore(HANDLE SemaphoreHandle, LONG ReleaseCount, PLONG PreviousCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReleaseSemaphore(handle: SPtr, count: i32, previous: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let previous = nt_types::wide(previous);
    call(Sysno::NtReleaseSemaphore, &[handle, count as u32 as u64, previous])
}

/// `NTSTATUS NtQuerySemaphore(HANDLE SemaphoreHandle, SEMAPHORE_INFORMATION_CLASS
/// SemaphoreInformationClass, PVOID SemaphoreInformation, ULONG SemaphoreInformationLength,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySemaphore(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQuerySemaphore, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtCreateTimer(PHANDLE TimerHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, TIMER_TYPE TimerType)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateTimer(handle: Ptr, access: u32, oa: Ptr, timer_type: u32) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtCreateTimer, &[handle, access as u64, oa, timer_type as u64])
}

/// `NTSTATUS NtOpenTimer(PHANDLE TimerHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenTimer(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtOpenTimer, &[handle, access as u64, oa])
}

/// `NTSTATUS NtSetTimer(HANDLE TimerHandle, PLARGE_INTEGER DueTime,
/// PTIMER_APC_ROUTINE TimerApcRoutine, PVOID TimerContext, BOOLEAN
/// ResumeTimer, LONG Period, PBOOLEAN PreviousState)` (D253): the runtime's
/// scheduler fires it; the routine runs as a user APC of this thread.
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimer(
    handle: SPtr,
    due: Ptr,
    routine: Ptr,
    context: Ptr,
    resume: u8,
    period: i32,
    previous: Ptr,
) -> u32 {
    let handle = nt_types::wide_s(handle);
    let due = nt_types::wide(due);
    let routine = nt_types::wide(routine);
    let context = nt_types::wide(context);
    let previous = nt_types::wide(previous);
    call(Sysno::NtSetTimer, &[handle, due, routine, context, resume as u64, period as u32 as u64, previous])
}

/// `NTSTATUS NtCancelTimer(HANDLE TimerHandle, PBOOLEAN CurrentState)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelTimer(handle: SPtr, current: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let current = nt_types::wide(current);
    call(Sysno::NtCancelTimer, &[handle, current])
}

/// `NTSTATUS NtQueryTimer(HANDLE TimerHandle, TIMER_INFORMATION_CLASS
/// TimerInformationClass, PVOID TimerInformation, ULONG
/// TimerInformationLength, PULONG ReturnLength)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryTimer(handle: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryTimer, &[handle, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtSetTimerEx(HANDLE TimerHandle, TIMER_SET_INFORMATION_CLASS
/// TimerSetInformationClass, PVOID TimerSetInformation, ULONG
/// TimerSetInformationLength)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimerEx(handle: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    let handle = nt_types::wide_s(handle);
    let info = nt_types::wide(info);
    call(Sysno::NtSetTimerEx, &[handle, class as u64, info, length as u64])
}

/// `NTSTATUS NtQueryTimerResolution(PULONG MaximumTime, PULONG MinimumTime,
/// PULONG CurrentTime)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryTimerResolution(minimum: Ptr, maximum: Ptr, current: Ptr) -> u32 {
    let minimum = nt_types::wide(minimum);
    let maximum = nt_types::wide(maximum);
    let current = nt_types::wide(current);
    call(Sysno::NtQueryTimerResolution, &[minimum, maximum, current])
}

/// `NTSTATUS NtSetTimerResolution(ULONG DesiredTime, BOOLEAN SetResolution,
/// PULONG ActualTime)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimerResolution(desired: u32, set: u8, current: Ptr) -> u32 {
    let current = nt_types::wide(current);
    call(Sysno::NtSetTimerResolution, &[desired as u64, set as u64, current])
}

/// `NTSTATUS NtCreateTimer2(PHANDLE TimerHandle, PVOID Reserved1,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG Attributes, ACCESS_MASK
/// DesiredAccess)` (D345; the order native timer probe run r1 confirmed)
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateTimer2(handle: Ptr, reserved: Ptr, oa: Ptr, attributes: u32, access: u32) -> u32 {
    let handle = nt_types::wide(handle);
    let reserved = nt_types::wide(reserved);
    let oa = nt_types::wide(oa);
    call(Sysno::NtCreateTimer2, &[handle, reserved, oa, attributes as u64, access as u64])
}

/// `NTSTATUS NtSetTimer2(HANDLE TimerHandle, PLARGE_INTEGER DueTime,
/// PLARGE_INTEGER Period, PT2_SET_PARAMETERS Parameters)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimer2(handle: SPtr, due: Ptr, period: Ptr, params: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let due = nt_types::wide(due);
    let period = nt_types::wide(period);
    let params = nt_types::wide(params);
    call(Sysno::NtSetTimer2, &[handle, due, period, params])
}

/// `NTSTATUS NtCancelTimer2(HANDLE TimerHandle, PT2_CANCEL_PARAMETERS
/// Parameters)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelTimer2(handle: SPtr, params: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let params = nt_types::wide(params);
    call(Sysno::NtCancelTimer2, &[handle, params])
}

/// `NTSTATUS NtQueueApcThreadEx(HANDLE ThreadHandle, HANDLE
/// UserApcReserveHandle, PPS_APC_ROUTINE ApcRoutine, PVOID ApcArgument1,
/// PVOID ApcArgument2, PVOID ApcArgument3)` (D349): a NULL reserve handle
/// queues as `NtQueueApcThread`; a special user APC is not supported.
#[unsafe(no_mangle)]
pub extern "system" fn NtQueueApcThreadEx(thread: SPtr, reserve: SPtr, routine: Ptr, a1: Ptr, a2: Ptr, a3: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let reserve = nt_types::wide_s(reserve);
    let routine = nt_types::wide(routine);
    let a1 = nt_types::wide(a1);
    let a2 = nt_types::wide(a2);
    let a3 = nt_types::wide(a3);
    call(Sysno::NtQueueApcThreadEx, &[thread, reserve, routine, a1, a2, a3])
}

/// `NTSTATUS NtAlertResumeThread(HANDLE ThreadHandle, PULONG
/// PreviousSuspendCount)` (D349)
#[unsafe(no_mangle)]
pub extern "system" fn NtAlertResumeThread(thread: SPtr, previous: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let previous = nt_types::wide(previous);
    call(Sysno::NtAlertResumeThread, &[thread, previous])
}

/// `NTSTATUS NtQueueApcThread(HANDLE ThreadHandle, PPS_APC_ROUTINE ApcRoutine,
/// PVOID ApcArgument1, PVOID ApcArgument2, PVOID ApcArgument3)` (D245)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueueApcThread(thread: SPtr, routine: Ptr, a1: Ptr, a2: Ptr, a3: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let routine = nt_types::wide(routine);
    let a1 = nt_types::wide(a1);
    let a2 = nt_types::wide(a2);
    let a3 = nt_types::wide(a3);
    call(Sysno::NtQueueApcThread, &[thread, routine, a1, a2, a3])
}

/// `NTSTATUS NtWaitForSingleObject(HANDLE Handle, BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForSingleObject(handle: SPtr, alertable: u8, timeout: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let timeout = nt_types::wide(timeout);
    body_NtWaitForSingleObject(handle, alertable, timeout)
}

/// `NtWaitForSingleObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
    handles: Ptr,
    wait_type: u32,
    alertable: u8,
    timeout: Ptr,
) -> u32 {
    let handles = nt_types::wide(handles);
    let timeout = nt_types::wide(timeout);
    body_NtWaitForMultipleObjects(count, handles, wait_type, alertable, timeout)
}

/// `NtWaitForMultipleObjects` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtSignalAndWaitForSingleObject(signal: SPtr, wait: SPtr, alertable: u8, timeout: Ptr) -> u32 {
    let signal = nt_types::wide_s(signal);
    let wait = nt_types::wide_s(wait);
    let timeout = nt_types::wide(timeout);
    body_NtSignalAndWaitForSingleObject(signal, wait, alertable, timeout)
}

/// `NtSignalAndWaitForSingleObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtCreateKeyedEvent(handle: Ptr, access: u32, oa: Ptr, flags: u32) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtCreateKeyedEvent, &[handle, access as u64, oa, flags as u64])
}

/// `NTSTATUS NtOpenKeyedEvent(PHANDLE KeyedEventHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKeyedEvent(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtOpenKeyedEvent, &[handle, access as u64, oa])
}

/// `NTSTATUS NtWaitForKeyedEvent(HANDLE KeyedEventHandle, PVOID Key,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForKeyedEvent(handle: SPtr, key: Ptr, alertable: u8, timeout: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let key = nt_types::wide(key);
    let timeout = nt_types::wide(timeout);
    body_NtWaitForKeyedEvent(handle, key, alertable, timeout)
}

/// `NtWaitForKeyedEvent` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtReleaseKeyedEvent(handle: SPtr, key: Ptr, alertable: u8, timeout: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let key = nt_types::wide(key);
    let timeout = nt_types::wide(timeout);
    body_NtReleaseKeyedEvent(handle, key, alertable, timeout)
}

/// `NtReleaseKeyedEvent` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtOpenDirectoryObject(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtOpenDirectoryObject, &[handle, access as u64, oa])
}

/// `NTSTATUS NtQueryDirectoryObject(HANDLE DirectoryHandle, PVOID Buffer,
/// ULONG Length, BOOLEAN ReturnSingleEntry, BOOLEAN RestartScan, PULONG
/// Context, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDirectoryObject(
    handle: SPtr,
    buffer: Ptr,
    length: u32,
    single: u8,
    restart: u8,
    context: Ptr,
    return_length: Ptr,
) -> u32 {
    let handle = nt_types::wide_s(handle);
    let buffer = nt_types::wide(buffer);
    let context = nt_types::wide(context);
    let return_length = nt_types::wide(return_length);
    body_NtQueryDirectoryObject(handle, buffer, length, single, restart, context, return_length)
}

/// `NtQueryDirectoryObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtOpenSymbolicLinkObject(handle: Ptr, access: u32, oa: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    call(Sysno::NtOpenSymbolicLinkObject, &[handle, access as u64, oa])
}

/// `NTSTATUS NtQuerySymbolicLinkObject(HANDLE LinkHandle, PUNICODE_STRING
/// LinkTarget, PULONG ReturnedLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySymbolicLinkObject(handle: SPtr, target: Ptr, return_length: Ptr) -> u32 {
    let handle = nt_types::wide_s(handle);
    let target = nt_types::wide(target);
    let return_length = nt_types::wide(return_length);
    call(Sysno::NtQuerySymbolicLinkObject, &[handle, target, return_length])
}

// ------------------------------------------------------------ M6: threads

/// `NTSTATUS NtCreateThreadEx(PHANDLE ThreadHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, HANDLE ProcessHandle, PVOID StartRoutine,
/// PVOID Argument, ULONG CreateFlags, SIZE_T ZeroBits, SIZE_T StackSize,
/// SIZE_T MaximumStackSize, PPS_ATTRIBUTE_LIST AttributeList)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateThreadEx(
    handle: Ptr,
    access: u32,
    oa: Ptr,
    process: SPtr,
    start: Ptr,
    argument: Ptr,
    flags: u32,
    zero_bits: Ptr,
    stack_size: Ptr,
    max_stack_size: Ptr,
    attributes: Ptr,
) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    let process = nt_types::wide_s(process);
    let start = nt_types::wide(start);
    let argument = nt_types::wide(argument);
    let zero_bits = nt_types::wide(zero_bits);
    let stack_size = nt_types::wide(stack_size);
    let max_stack_size = nt_types::wide(max_stack_size);
    let attributes = nt_types::wide(attributes);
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
pub extern "system" fn NtTerminateThread(thread: SPtr, exit_status: u32) -> u32 {
    let thread = nt_types::wide_s(thread);
    call(Sysno::NtTerminateThread, &[thread, exit_status as u64])
}

/// `NTSTATUS NtResumeThread(HANDLE ThreadHandle, PULONG PreviousSuspendCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtResumeThread(thread: SPtr, previous: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let previous = nt_types::wide(previous);
    call(Sysno::NtResumeThread, &[thread, previous])
}

/// `NTSTATUS NtSuspendThread(HANDLE ThreadHandle, PULONG PreviousSuspendCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSuspendThread(thread: SPtr, previous: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let previous = nt_types::wide(previous);
    call(Sysno::NtSuspendThread, &[thread, previous])
}

/// `NTSTATUS NtOpenThread(PHANDLE ThreadHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PCLIENT_ID ClientId)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThread(handle: Ptr, access: u32, oa: Ptr, client_id: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    let client_id = nt_types::wide(client_id);
    call(Sysno::NtOpenThread, &[handle, access as u64, oa, client_id])
}

/// `NTSTATUS NtOpenProcess(PHANDLE ProcessHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PCLIENT_ID ClientId)` (D278)
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcess(handle: Ptr, access: u32, oa: Ptr, client_id: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let oa = nt_types::wide(oa);
    let client_id = nt_types::wide(client_id);
    call(Sysno::NtOpenProcess, &[handle, access as u64, oa, client_id])
}

/// `NTSTATUS NtGetNextProcess(HANDLE ProcessHandle, ACCESS_MASK DesiredAccess,
/// ULONG HandleAttributes, ULONG Flags, PHANDLE NewProcessHandle)` (D278)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetNextProcess(process: SPtr, access: u32, attributes: u32, flags: u32, out: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let out = nt_types::wide(out);
    call(Sysno::NtGetNextProcess, &[process, access as u64, attributes as u64, flags as u64, out])
}

/// `NTSTATUS NtGetNextThread(HANDLE ProcessHandle, HANDLE ThreadHandle,
/// ACCESS_MASK DesiredAccess, ULONG HandleAttributes, ULONG Flags, PHANDLE
/// NewThreadHandle)` (D989)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetNextThread(
    process: SPtr,
    thread: SPtr,
    access: u32,
    attributes: u32,
    flags: u32,
    out: Ptr,
) -> u32 {
    let process = nt_types::wide_s(process);
    let thread = nt_types::wide_s(thread);
    let out = nt_types::wide(out);
    call(Sysno::NtGetNextThread, &[process, thread, access as u64, attributes as u64, flags as u64, out])
}

/// `NTSTATUS NtSetInformationProcess(HANDLE ProcessHandle, PROCESSINFOCLASS
/// ProcessInformationClass, PVOID ProcessInformation, ULONG
/// ProcessInformationLength)` (D990): `ProcessInstrumentationCallback`
/// only. The NT layer checks the call; the callback, once accepted, is
/// installed here (icb.rs): the address alone, or the third member of the
/// 16-byte form (4 and 12 bytes in 32-bit code, D1192).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationProcess(process: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    let process = nt_types::wide_s(process);
    let info = nt_types::wide(info);
    body_NtSetInformationProcess(process, class, info, length)
}

/// `NtSetInformationProcess` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
        use nt_types::procinfo::InstrumentationCallback;
        let long = GuestPtr::<InstrumentationCallback>::new(info);
        // 32-bit code gives the address alone, whatever the length (D1253).
        let is_long = cfg!(not(target_arch = "x86")) && length as usize == size_of::<InstrumentationCallback>();
        let callback = if is_long { field!(long, InstrumentationCallback.callback) } else { long.cast::<Ptr>() };
        crate::icb::set(nt_types::wide(callback.read()));
    }
    s
}

/// `NTSTATUS NtReadVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// PVOID Buffer, SIZE_T NumberOfBytesToRead, PSIZE_T NumberOfBytesRead)`
/// (D988)
#[unsafe(no_mangle)]
pub extern "system" fn NtReadVirtualMemory(process: SPtr, base: Ptr, buffer: Ptr, size: Ptr, read: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    let read = nt_types::wide(read);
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
    process: Ptr,
    thread: Ptr,
    process_access: u32,
    thread_access: u32,
    process_oa: Ptr,
    thread_oa: Ptr,
    process_flags: u32,
    thread_flags: u32,
    parameters: Ptr,
    create_info: Ptr,
    attributes: Ptr,
) -> u32 {
    let process = nt_types::wide(process);
    let thread = nt_types::wide(thread);
    let process_oa = nt_types::wide(process_oa);
    let thread_oa = nt_types::wide(thread_oa);
    let parameters = nt_types::wide(parameters);
    let create_info = nt_types::wide(create_info);
    let attributes = nt_types::wide(attributes);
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
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtQueryInformationThread(thread: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQueryInformationThread, &[thread, class as u64, info, length as u64, ret])
}

/// `NTSTATUS NtSetInformationThread(HANDLE ThreadHandle, THREADINFOCLASS
/// ThreadInformationClass, PVOID ThreadInformation, ULONG ThreadInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationThread(thread: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    let thread = nt_types::wide_s(thread);
    let info = nt_types::wide(info);
    call(Sysno::NtSetInformationThread, &[thread, class as u64, info, length as u64])
}

/// `NTSTATUS NtDelayExecution(BOOLEAN Alertable, PLARGE_INTEGER DelayInterval)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDelayExecution(alertable: u8, interval: Ptr) -> u32 {
    let interval = nt_types::wide(interval);
    body_NtDelayExecution(alertable, interval)
}

/// `NtDelayExecution` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtAlertThread(thread: SPtr) -> u32 {
    let thread = nt_types::wide_s(thread);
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
pub extern "system" fn NtWaitForAlertByThreadId(address: Ptr, timeout: Ptr) -> u32 {
    let address = nt_types::wide(address);
    let timeout = nt_types::wide(timeout);
    call(Sysno::NtWaitForAlertByThreadId, &[address, timeout])
}

/// `NTSTATUS NtAlertThreadByThreadId(HANDLE ThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAlertThreadByThreadId(thread_id: SPtr) -> u32 {
    let thread_id = nt_types::wide_s(thread_id);
    call(Sysno::NtAlertThreadByThreadId, &[thread_id])
}

/// `NTSTATUS LdrShutdownThread(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrShutdownThread() -> u32 {
    call(Sysno::LdrShutdownThread, &[])
}

/// `NTSTATUS LdrLockLoaderLock(ULONG Flags, PULONG Disposition, PULONG_PTR Cookie)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrLockLoaderLock(flags: u32, disposition: Ptr, cookie: Ptr) -> u32 {
    let disposition = nt_types::wide(disposition);
    let cookie = nt_types::wide(cookie);
    call(Sysno::LdrLockLoaderLock, &[flags as u64, disposition, cookie])
}

/// `NTSTATUS LdrUnlockLoaderLock(ULONG Flags, ULONG_PTR Cookie)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnlockLoaderLock(flags: u32, cookie: Ptr) -> u32 {
    let cookie = nt_types::wide(cookie);
    call(Sysno::LdrUnlockLoaderLock, &[flags as u64, cookie])
}

// M8b: file sections and views (D170).

/// `NTSTATUS NtCreateSection(PHANDLE SectionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PLARGE_INTEGER MaximumSize,
/// ULONG SectionPageProtection, ULONG AllocationAttributes, HANDLE FileHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSection(
    handle: Ptr,
    access: u32,
    attributes: Ptr,
    max_size: Ptr,
    protection: u32,
    allocation: u32,
    file: SPtr,
) -> u32 {
    let handle = nt_types::wide(handle);
    let attributes = nt_types::wide(attributes);
    let max_size = nt_types::wide(max_size);
    let file = nt_types::wide_s(file);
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
    handle: Ptr,
    access: u32,
    attributes: Ptr,
    max_size: Ptr,
    protection: u32,
    allocation: u32,
    file: SPtr,
    _extended: Ptr,
    count: u32,
) -> u32 {
    let _extended = nt_types::wide(_extended);
    let handle = nt_types::wide(handle);
    let attributes = nt_types::wide(attributes);
    let max_size = nt_types::wide(max_size);
    let file = nt_types::wide_s(file);
    body_NtCreateSectionEx(handle, access, attributes, max_size, protection, allocation, file, _extended, count)
}

/// `NtCreateSectionEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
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
    NtCreateSection(
        nt_types::narrow(handle),
        access,
        nt_types::narrow(attributes),
        nt_types::narrow(max_size),
        protection,
        allocation,
        nt_types::narrow(file),
    )
}

/// `NTSTATUS NtOpenSection(PHANDLE SectionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSection(handle: Ptr, access: u32, attributes: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    let attributes = nt_types::wide(attributes);
    call(Sysno::NtOpenSection, &[handle, access as u64, attributes])
}

/// `NTSTATUS NtMapViewOfSection(HANDLE SectionHandle, HANDLE ProcessHandle,
/// PVOID *BaseAddress, ULONG_PTR ZeroBits, SIZE_T CommitSize,
/// PLARGE_INTEGER SectionOffset, PSIZE_T ViewSize, SECTION_INHERIT InheritDisposition,
/// ULONG AllocationType, ULONG Win32Protect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtMapViewOfSection(
    section: SPtr,
    process: SPtr,
    base: Ptr,
    zero_bits: Ptr,
    commit_size: Ptr,
    offset: Ptr,
    size: Ptr,
    inherit: u32,
    allocation_type: u32,
    protect: u32,
) -> u32 {
    let section = nt_types::wide_s(section);
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let zero_bits = nt_types::wide(zero_bits);
    let commit_size = nt_types::wide(commit_size);
    let offset = nt_types::wide(offset);
    let size = nt_types::wide(size);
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
pub extern "system" fn NtQuerySection(section: SPtr, class: u32, info: Ptr, length: Ptr, ret: Ptr) -> u32 {
    let section = nt_types::wide_s(section);
    let info = nt_types::wide(info);
    let length = nt_types::wide(length);
    let ret = nt_types::wide(ret);
    call(Sysno::NtQuerySection, &[section, class as u64, info, length, ret])
}

/// `NTSTATUS NtUnmapViewOfSection(HANDLE ProcessHandle, PVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnmapViewOfSection(process: SPtr, base: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    call(Sysno::NtUnmapViewOfSection, &[process, base])
}

/// `NTSTATUS NtFlushVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushVirtualMemory(process: SPtr, base: Ptr, size: Ptr, io_status: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    let io_status = nt_types::wide(io_status);
    call(Sysno::NtFlushVirtualMemory, &[process, base, size, io_status])
}

// M9 Task 19: the registry calls (D305 to D308).

/// `NTSTATUS NtCreateKey(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG TitleIndex, PUNICODE_STRING Class,
/// ULONG CreateOptions, PULONG Disposition)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateKey(
    key: Ptr,
    access: u32,
    attributes: Ptr,
    title_index: u32,
    class: Ptr,
    options: u32,
    disposition: Ptr,
) -> u32 {
    let key = nt_types::wide(key);
    let attributes = nt_types::wide(attributes);
    let class = nt_types::wide(class);
    let disposition = nt_types::wide(disposition);
    let args = [key, access as u64, attributes, title_index as u64, class, options as u64, disposition];
    call(Sysno::NtCreateKey, &args)
}

/// `NTSTATUS NtCreateKeyTransacted(..., ULONG CreateOptions, HANDLE TransactionHandle,
/// PULONG Disposition)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateKeyTransacted(
    key: Ptr,
    access: u32,
    attributes: Ptr,
    title_index: u32,
    class: Ptr,
    options: u32,
    transaction: SPtr,
    disposition: Ptr,
) -> u32 {
    let key = nt_types::wide(key);
    let attributes = nt_types::wide(attributes);
    let class = nt_types::wide(class);
    let transaction = nt_types::wide_s(transaction);
    let disposition = nt_types::wide(disposition);
    let args = [key, access as u64, attributes, title_index as u64, class, options as u64, transaction, disposition];
    call(Sysno::NtCreateKeyTransacted, &args)
}

/// `NTSTATUS NtOpenKey(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKey(key: Ptr, access: u32, attributes: Ptr) -> u32 {
    let key = nt_types::wide(key);
    let attributes = nt_types::wide(attributes);
    call(Sysno::NtOpenKey, &[key, access as u64, attributes])
}

/// `NTSTATUS NtOpenKeyEx(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG OpenOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKeyEx(key: Ptr, access: u32, attributes: Ptr, options: u32) -> u32 {
    let key = nt_types::wide(key);
    let attributes = nt_types::wide(attributes);
    call(Sysno::NtOpenKeyEx, &[key, access as u64, attributes, options as u64])
}

/// `NTSTATUS NtQueryKey(HANDLE KeyHandle, KEY_INFORMATION_CLASS KeyInformationClass,
/// PVOID KeyInformation, ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryKey(key: SPtr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32 {
    let key = nt_types::wide_s(key);
    let info = nt_types::wide(info);
    let result = nt_types::wide(result);
    call(Sysno::NtQueryKey, &[key, class as u64, info, length as u64, result])
}

/// `NTSTATUS NtEnumerateKey(HANDLE KeyHandle, ULONG Index,
/// KEY_INFORMATION_CLASS KeyInformationClass, PVOID KeyInformation, ULONG Length,
/// PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtEnumerateKey(key: SPtr, index: u32, class: u32, info: Ptr, length: u32, result: Ptr) -> u32 {
    let key = nt_types::wide_s(key);
    let info = nt_types::wide(info);
    let result = nt_types::wide(result);
    call(Sysno::NtEnumerateKey, &[key, index as u64, class as u64, info, length as u64, result])
}

/// `NTSTATUS NtQueryValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName,
/// KEY_VALUE_INFORMATION_CLASS KeyValueInformationClass, PVOID KeyValueInformation,
/// ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryValueKey(key: SPtr, name: Ptr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32 {
    let key = nt_types::wide_s(key);
    let name = nt_types::wide(name);
    let info = nt_types::wide(info);
    let result = nt_types::wide(result);
    call(Sysno::NtQueryValueKey, &[key, name, class as u64, info, length as u64, result])
}

/// `NTSTATUS NtEnumerateValueKey(HANDLE KeyHandle, ULONG Index,
/// KEY_VALUE_INFORMATION_CLASS KeyValueInformationClass, PVOID KeyValueInformation,
/// ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtEnumerateValueKey(
    key: SPtr,
    index: u32,
    class: u32,
    info: Ptr,
    length: u32,
    result: Ptr,
) -> u32 {
    let key = nt_types::wide_s(key);
    let info = nt_types::wide(info);
    let result = nt_types::wide(result);
    call(Sysno::NtEnumerateValueKey, &[key, index as u64, class as u64, info, length as u64, result])
}

/// `NTSTATUS NtSetValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName,
/// ULONG TitleIndex, ULONG Type, PVOID Data, ULONG DataSize)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetValueKey(key: SPtr, name: Ptr, title_index: u32, ty: u32, data: Ptr, size: u32) -> u32 {
    let key = nt_types::wide_s(key);
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    call(Sysno::NtSetValueKey, &[key, name, title_index as u64, ty as u64, data, size as u64])
}

/// `NTSTATUS NtDeleteKey(HANDLE KeyHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeleteKey(key: SPtr) -> u32 {
    let key = nt_types::wide_s(key);
    call(Sysno::NtDeleteKey, &[key])
}

/// `NTSTATUS NtDeleteValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeleteValueKey(key: SPtr, name: Ptr) -> u32 {
    let key = nt_types::wide_s(key);
    let name = nt_types::wide(name);
    call(Sysno::NtDeleteValueKey, &[key, name])
}

/// `NTSTATUS NtFlushKey(HANDLE KeyHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushKey(key: SPtr) -> u32 {
    let key = nt_types::wide_s(key);
    call(Sysno::NtFlushKey, &[key])
}

/// `NTSTATUS NtRenameKey(HANDLE KeyHandle, PUNICODE_STRING NewName)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRenameKey(key: SPtr, name: Ptr) -> u32 {
    let key = nt_types::wide_s(key);
    let name = nt_types::wide(name);
    call(Sysno::NtRenameKey, &[key, name])
}

/// `NTSTATUS NtSetInformationKey(HANDLE KeyHandle,
/// KEY_SET_INFORMATION_CLASS KeySetInformationClass, PVOID KeySetInformation,
/// ULONG KeySetInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationKey(key: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    let key = nt_types::wide_s(key);
    let info = nt_types::wide(info);
    call(Sysno::NtSetInformationKey, &[key, class as u64, info, length as u64])
}

/// `NTSTATUS NtQueryMultipleValueKey(HANDLE KeyHandle, PKEY_VALUE_ENTRY ValueEntries,
/// ULONG EntryCount, PVOID ValueBuffer, PULONG BufferLength, PULONG RequiredBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryMultipleValueKey(
    key: SPtr,
    entries: Ptr,
    count: u32,
    buffer: Ptr,
    length: Ptr,
    required: Ptr,
) -> u32 {
    let key = nt_types::wide_s(key);
    let entries = nt_types::wide(entries);
    let buffer = nt_types::wide(buffer);
    let length = nt_types::wide(length);
    let required = nt_types::wide(required);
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
    // A HANDLE: 4 bytes in the i686 build (D1127).
    let mut private: SPtr = 0;
    let event = if args[event_at] != 0 {
        args[event_at]
    } else {
        // NotificationEvent, not signalled.
        if NtCreateEvent(nt_types::narrow(addr_of(&mut private)), 0x1F_0003, 0, 0, 0) != 0 {
            return NtStatus::INSUFFICIENT_RESOURCES.to_raw();
        }
        nt_types::wide_s(private)
    };
    args[event_at] = event;
    args[async_at] = 1;
    let mut status = call(nr, &args[..argc]);
    if status == NtStatus::SUCCESS.to_raw() {
        status = NtStatus::NOTIFY_ENUM_DIR.to_raw();
    } else if status == NtStatus::PENDING.to_raw() {
        status = NtWaitForSingleObject(nt_types::narrow(event), 1, 0);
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
    key: SPtr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    filter: u32,
    watch_tree: u8,
    buffer: Ptr,
    size: u32,
    asynchronous: u8,
) -> u32 {
    let key = nt_types::wide_s(key);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let buffer = nt_types::wide(buffer);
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
#[cfg(not(target_arch = "x86"))]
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
    key: SPtr,
    count: u32,
    subordinate: Ptr,
    event: SPtr,
    apc_routine: Ptr,
    apc_context: Ptr,
    io_status: Ptr,
    filter: u32,
    watch_tree: u8,
    buffer: Ptr,
    size: u32,
    asynchronous: u8,
) -> u32 {
    let key = nt_types::wide_s(key);
    let subordinate = nt_types::wide(subordinate);
    let event = nt_types::wide_s(event);
    let apc_routine = nt_types::wide(apc_routine);
    let apc_context = nt_types::wide(apc_context);
    let io_status = nt_types::wide(io_status);
    let buffer = nt_types::wide(buffer);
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
#[cfg(not(target_arch = "x86"))]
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
pub extern "system" fn NtLoadKey(target: Ptr, file: Ptr) -> u32 {
    let target = nt_types::wide(target);
    let file = nt_types::wide(file);
    call(Sysno::NtLoadKey, &[target, file])
}

/// `NTSTATUS NtLoadKeyEx(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES SourceFile,
/// ULONG Flags, HANDLE TrustClassKey, HANDLE Event, ACCESS_MASK DesiredAccess,
/// PHANDLE RootHandle, PIO_STATUS_BLOCK IoStatus)` (D308)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtLoadKeyEx(
    target: Ptr,
    file: Ptr,
    flags: u32,
    trust_class: SPtr,
    event: SPtr,
    access: u32,
    root: Ptr,
    io_status: Ptr,
) -> u32 {
    let target = nt_types::wide(target);
    let file = nt_types::wide(file);
    let trust_class = nt_types::wide_s(trust_class);
    let event = nt_types::wide_s(event);
    let root = nt_types::wide(root);
    let io_status = nt_types::wide(io_status);
    let args = [target, file, flags as u64, trust_class, event, access as u64, root, io_status];
    call(Sysno::NtLoadKeyEx, &args)
}

/// `NTSTATUS NtUnloadKey(POBJECT_ATTRIBUTES TargetKey)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnloadKey(target: Ptr) -> u32 {
    let target = nt_types::wide(target);
    call(Sysno::NtUnloadKey, &[target])
}

/// `NTSTATUS NtUnloadKeyEx(POBJECT_ATTRIBUTES TargetKey, HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnloadKeyEx(target: Ptr, event: SPtr) -> u32 {
    let target = nt_types::wide(target);
    let event = nt_types::wide_s(event);
    call(Sysno::NtUnloadKeyEx, &[target, event])
}

/// `NTSTATUS NtSaveKey(HANDLE KeyHandle, HANDLE FileHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSaveKey(key: SPtr, file: SPtr) -> u32 {
    let key = nt_types::wide_s(key);
    let file = nt_types::wide_s(file);
    call(Sysno::NtSaveKey, &[key, file])
}

/// `NTSTATUS NtSaveKeyEx(HANDLE KeyHandle, HANDLE FileHandle, ULONG Format)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSaveKeyEx(key: SPtr, file: SPtr, format: u32) -> u32 {
    let key = nt_types::wide_s(key);
    let file = nt_types::wide_s(file);
    call(Sysno::NtSaveKeyEx, &[key, file, format as u64])
}

/// `NTSTATUS NtRestoreKey(HANDLE KeyHandle, HANDLE FileHandle, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRestoreKey(key: SPtr, file: SPtr, flags: u32) -> u32 {
    let key = nt_types::wide_s(key);
    let file = nt_types::wide_s(file);
    call(Sysno::NtRestoreKey, &[key, file, flags as u64])
}

/// `NTSTATUS NtReplaceKey(POBJECT_ATTRIBUTES NewFile, HANDLE TargetHandle,
/// POBJECT_ATTRIBUTES OldFile)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReplaceKey(new_file: Ptr, key: SPtr, old_file: Ptr) -> u32 {
    let new_file = nt_types::wide(new_file);
    let key = nt_types::wide_s(key);
    let old_file = nt_types::wide(old_file);
    call(Sysno::NtReplaceKey, &[new_file, key, old_file])
}

/// `NTSTATUS NtCompactKeys(ULONG Count, HANDLE KeyArray[])`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompactKeys(count: u32, keys: Ptr) -> u32 {
    let keys = nt_types::wide(keys);
    call(Sysno::NtCompactKeys, &[count as u64, keys])
}

/// `NTSTATUS NtCompressKey(HANDLE Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompressKey(key: SPtr) -> u32 {
    let key = nt_types::wide_s(key);
    call(Sysno::NtCompressKey, &[key])
}

/// `NTSTATUS NtQueryOpenSubKeys(POBJECT_ATTRIBUTES TargetKey, PULONG HandleCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryOpenSubKeys(target: Ptr, count: Ptr) -> u32 {
    let target = nt_types::wide(target);
    let count = nt_types::wide(count);
    call(Sysno::NtQueryOpenSubKeys, &[target, count])
}

/// `NTSTATUS NtQueryOpenSubKeysEx(POBJECT_ATTRIBUTES TargetKey, ULONG BufferLength,
/// PVOID Buffer, PULONG RequiredSize)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryOpenSubKeysEx(target: Ptr, length: u32, buffer: Ptr, required: Ptr) -> u32 {
    let target = nt_types::wide(target);
    let buffer = nt_types::wide(buffer);
    let required = nt_types::wide(required);
    call(Sysno::NtQueryOpenSubKeysEx, &[target, length as u64, buffer, required])
}

// ------------------------------------------------------------ M11 (D1111, D1113)

/// `NTSTATUS NtWriteVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// PVOID Buffer, SIZE_T NumberOfBytesToWrite, PSIZE_T NumberOfBytesWritten)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWriteVirtualMemory(process: SPtr, base: Ptr, buffer: Ptr, size: Ptr, written: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    let written = nt_types::wide(written);
    call(Sysno::NtWriteVirtualMemory, &[process, base, buffer, size, written])
}

/// `NTSTATUS NtLockVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG MapType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtLockVirtualMemory(process: SPtr, base: Ptr, size: Ptr, map: u32) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    call(Sysno::NtLockVirtualMemory, &[process, base, size, map as u64])
}

/// `NTSTATUS NtUnlockVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG MapType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnlockVirtualMemory(process: SPtr, base: Ptr, size: Ptr, map: u32) -> u32 {
    let process = nt_types::wide_s(process);
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    call(Sysno::NtUnlockVirtualMemory, &[process, base, size, map as u64])
}

/// `NTSTATUS NtSetInformationVirtualMemory(HANDLE ProcessHandle,
/// VIRTUAL_MEMORY_INFORMATION_CLASS VmInformationClass, ULONG_PTR
/// NumberOfEntries, PMEMORY_RANGE_ENTRY VirtualAddresses, PVOID
/// VmInformation, ULONG VmInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationVirtualMemory(
    process: SPtr,
    class: u32,
    count: Ptr,
    ranges: Ptr,
    info: Ptr,
    length: u32,
) -> u32 {
    let process = nt_types::wide_s(process);
    let count = nt_types::wide(count);
    let ranges = nt_types::wide(ranges);
    let info = nt_types::wide(info);
    call(Sysno::NtSetInformationVirtualMemory, &[process, class as u64, count, ranges, info, length as u64])
}

/// `NTSTATUS NtTerminateJobObject(HANDLE JobHandle, NTSTATUS ExitStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateJobObject(job: SPtr, status: u32) -> u32 {
    let job = nt_types::wide_s(job);
    call(Sysno::NtTerminateJobObject, &[job, status as u64])
}
