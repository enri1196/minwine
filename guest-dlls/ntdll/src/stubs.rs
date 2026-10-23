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
