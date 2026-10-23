//! Syscall stubs (plan §4.1). Each builds a [`RawCall`] with its arguments
//! and calls through the gate page; none issues a `syscall` instruction.
//! The `Zw*` names are aliases of the `Nt*` ones (`exports.def`).
//!
//! Argument types are the Win64 register widths: pointers and handles are
//! `u64` (guest pointers are numbers, plan §4.3), `ULONG` is `u32`,
//! `NTSTATUS` is returned as `u32`. The decoder truncates `ULONG`s again,
//! since the upper halves of their registers are undefined.

use guest_common::ptr::gate_call;
use nt_types::{RawCall, Sysno};

fn call(nr: Sysno, args: &[u64]) -> u32 {
    gate_call(&RawCall::new(nr, args)).to_raw()
}

/// `NTSTATUS NtTerminateProcess(HANDLE ProcessHandle, NTSTATUS ExitStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateProcess(process: u64, exit_status: u32) -> u32 {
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
/// runtime's loader (D46).
#[unsafe(no_mangle)]
pub extern "system" fn LdrLoadDll(path: u64, characteristics: u64, name: u64, handle: u64) -> u32 {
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
    call(Sysno::LdrUnloadDll, &[handle])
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
