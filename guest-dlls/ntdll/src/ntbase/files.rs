//! The extended attributes of a file and mailslots (D1301), and volumes
//! (D1304): `ntioapi.h`'s
//! prototypes over the gate.

use nt_types::{Ptr, SPtr, Sysno, wide, wide_s};

use crate::stubs::call;

/// `NTSTATUS NtQueryEaFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID Buffer, ULONG Length, BOOLEAN ReturnSingleEntry, PVOID EaList, ULONG
/// EaListLength, PULONG EaIndex, BOOLEAN RestartScan)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtQueryEaFile(
    file: SPtr,
    io_status: Ptr,
    buffer: Ptr,
    length: u32,
    single: u8,
    names: Ptr,
    names_length: u32,
    index: Ptr,
    restart: u8,
) -> u32 {
    let args = [
        wide_s(file),
        wide(io_status),
        wide(buffer),
        length.into(),
        single.into(),
        wide(names),
        names_length.into(),
        wide(index),
        restart.into(),
    ];
    call(Sysno::NtQueryEaFile, &args)
}

/// `NTSTATUS NtSetEaFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID Buffer, ULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetEaFile(file: SPtr, io_status: Ptr, buffer: Ptr, length: u32) -> u32 {
    call(Sysno::NtSetEaFile, &[wide_s(file), wide(io_status), wide(buffer), length.into()])
}

/// `NTSTATUS NtCreateMailslotFile(PHANDLE FileHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK
/// IoStatusBlock, ULONG CreateOptions, ULONG MailslotQuota, ULONG
/// MaximumMessageSize, PLARGE_INTEGER ReadTimeout)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateMailslotFile(
    file: Ptr,
    access: u32,
    oa: Ptr,
    io_status: Ptr,
    options: u32,
    quota: u32,
    max_message: u32,
    timeout: Ptr,
) -> u32 {
    let args = [
        wide(file),
        access.into(),
        wide(oa),
        wide(io_status),
        options.into(),
        quota.into(),
        max_message.into(),
        wide(timeout),
    ];
    call(Sysno::NtCreateMailslotFile, &args)
}

/// `NTSTATUS NtSetVolumeInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK
/// IoStatusBlock, PVOID FsInformation, ULONG Length, FS_INFORMATION_CLASS
/// FsInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetVolumeInformationFile(
    file: SPtr,
    io_status: Ptr,
    info: Ptr,
    length: u32,
    class: u32,
) -> u32 {
    let args = [wide_s(file), wide(io_status), wide(info), length.into(), class.into()];
    call(Sysno::NtSetVolumeInformationFile, &args)
}

/// minwine's private export: the DOS device names programs define and the
/// mounted folders (`nt_types::volume`; D1304), for kernelbase and kernel32.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_dos_devices(
    op: u32,
    name: Ptr,
    target: Ptr,
    list: Ptr,
    length: u32,
    needed: Ptr,
) -> u32 {
    let args = [op.into(), wide(name), wide(target), wide(list), length.into(), wide(needed)];
    call(Sysno::MinwineDosDevices, &args)
}
