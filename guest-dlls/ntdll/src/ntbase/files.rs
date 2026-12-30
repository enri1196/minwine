//! The extended attributes of a file and mailslots (D1301), and volumes
//! (D1304): `ntioapi.h`'s
//! prototypes over the gate.

use guest_common::handle::Handle;
use nt_types::abi::{IoStatusBlock, ObjectAttributes};
use nt_types::{NtStatus, Sysno};

use crate::ptr::GuestPtr;
use crate::stubs::{Slot, call};

/// `NTSTATUS NtQueryEaFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID Buffer, ULONG Length, BOOLEAN ReturnSingleEntry, PVOID EaList, ULONG
/// EaListLength, PULONG EaIndex, BOOLEAN RestartScan)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtQueryEaFile(
    file: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    buffer: GuestPtr<u8>,
    length: u32,
    single: u8,
    names: GuestPtr<u8>,
    names_length: u32,
    index: GuestPtr<u32>,
    restart: u8,
) -> NtStatus {
    let args = [
        file.slot(),
        io_status.slot(),
        buffer.slot(),
        length.slot(),
        single.slot(),
        names.slot(),
        names_length.slot(),
        index.slot(),
        restart.slot(),
    ];
    call(Sysno::NtQueryEaFile, &args)
}

/// `NTSTATUS NtSetEaFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID Buffer, ULONG Length)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetEaFile(
    file: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    buffer: GuestPtr<u8>,
    length: u32,
) -> NtStatus {
    call(Sysno::NtSetEaFile, &[file.slot(), io_status.slot(), buffer.slot(), length.slot()])
}

/// `NTSTATUS NtCreateMailslotFile(PHANDLE FileHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK
/// IoStatusBlock, ULONG CreateOptions, ULONG MailslotQuota, ULONG
/// MaximumMessageSize, PLARGE_INTEGER ReadTimeout)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateMailslotFile(
    file: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    io_status: GuestPtr<IoStatusBlock>,
    options: u32,
    quota: u32,
    max_message: u32,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    let args = [
        file.slot(),
        access.slot(),
        oa.slot(),
        io_status.slot(),
        options.slot(),
        quota.slot(),
        max_message.slot(),
        timeout.slot(),
    ];
    call(Sysno::NtCreateMailslotFile, &args)
}

/// `NTSTATUS NtSetVolumeInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK
/// IoStatusBlock, PVOID FsInformation, ULONG Length, FS_INFORMATION_CLASS
/// FsInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetVolumeInformationFile(
    file: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    info: GuestPtr<u8>,
    length: u32,
    class: u32,
) -> NtStatus {
    let args = [file.slot(), io_status.slot(), info.slot(), length.slot(), class.slot()];
    call(Sysno::NtSetVolumeInformationFile, &args)
}

/// minwine's private export: the DOS device names programs define and the
/// mounted folders (`nt_types::volume`; D1304), for kernelbase and kernel32.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_dos_devices(
    op: u32,
    name: GuestPtr<u16>,
    target: GuestPtr<u16>,
    list: GuestPtr<u16>,
    length: u32,
    needed: GuestPtr<u32>,
) -> NtStatus {
    let args = [op.slot(), name.slot(), target.slot(), list.slot(), length.slot(), needed.slot()];
    call(Sysno::MinwineDosDevices, &args)
}
