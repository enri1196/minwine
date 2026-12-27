//! Our iphlpapi.dll (M11, D808): `GetAdaptersInfo`, which a target program
//! (2018) imports, and `GetAdaptersAddresses` (D880), which The target program's
//! a third-party DLL imports. D907: the ICMP echo calls Clair Obscur
//! imports (`IcmpCreateFile`, `IcmpSendEcho`, `IcmpCloseHandle`). D958: the
//! interface table God of War Ragnarök's PS PC SDK reads (`GetIfTable2Ex`,
//! `GetIfTable2`, `GetIfEntry2`, `FreeMibTable`). The rest of iphlpapi stays
//! absent (D735).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::field;
use guest_common::handle::{self, Handle};
use guest_common::ptr::{self, GuestPtr};
use nt_types::NtStatus;
use nt_types::abi::EventBasicInformation;

use imports as k;

guest_common::dll_entry!();

/// What the functions answer (`winerror.h`), as their result or as the last
/// error.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Win32Error {
    Success = 0,
    FileNotFound = 2,
    InvalidHandle = 6,
    NotEnoughMemory = 8,
    NotSupported = 50,
    InvalidParameter = 87,
    InsufficientBuffer = 122,
    NoData = 232,
}

impl Win32Error {
    /// 0, with this as the last error.
    fn fail(self) -> u32 {
        ptr::set_last_error(self as u32);
        0
    }
}

/// `ULONG GetAdaptersInfo(PIP_ADAPTER_INFO AdapterInfo, PULONG
/// SizePointer)`: `ERROR_NO_DATA`, "no adapter information exists for the
/// local computer" (Learn), the answer of a Windows machine without
/// network adapters. minwine does not hand the host's adapters (their
/// hardware addresses among them) to a program (`limit
/// iphlpapi-adapters`, D808). A NULL `SizePointer` is
/// `ERROR_INVALID_PARAMETER` (Learn); `*SizePointer` is left as it was
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetAdaptersInfo(_info: GuestPtr<u8>, size: GuestPtr<u32>) -> Win32Error {
    if size.is_null() { Win32Error::InvalidParameter } else { Win32Error::NoData }
}

/// `AF_UNSPEC`, `AF_INET`, `AF_INET6`.
const AF_UNSPEC: u32 = 0;
const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;

/// `ULONG GetAdaptersAddresses(ULONG Family, ULONG Flags, PVOID Reserved,
/// PIP_ADAPTER_ADDRESSES AdapterAddresses, PULONG SizePointer)` (M11,
/// D880): `ERROR_NO_DATA`, "no addresses were found for the requested
/// parameters" (Learn), under the same `limit iphlpapi-adapters` as
/// `GetAdaptersInfo` (D808). A Windows machine always lists its loopback
/// interface here; minwine lists nothing. A family other than `AF_UNSPEC`,
/// `AF_INET` and `AF_INET6`, a non-NULL `Reserved` or a NULL `SizePointer`
/// is `ERROR_INVALID_PARAMETER` (Learn); `*SizePointer` is left as it was
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetAdaptersAddresses(
    family: u32,
    _flags: u32,
    reserved: GuestPtr<u8>,
    _out: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32Error {
    if !matches!(family, AF_UNSPEC | AF_INET | AF_INET6) || !reserved.is_null() || size.is_null() {
        return Win32Error::InvalidParameter;
    }
    Win32Error::NoData
}

/// `sizeof(ICMP_ECHO_REPLY)`: 40 on x64, 28 on x86.
const ECHO_REPLY_SIZE: u64 = nt_types::pick(40, 28) as u64;
const EVENT_ALL_ACCESS: u32 = 0x1F_0003;
const NOTIFICATION_EVENT: u32 = 0;
const EVENT_BASIC_INFORMATION: u32 = 0;

/// The handle that `IcmpCreateFile` gives: an event's here.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct HIcmp(Handle);

#[cfg(target_arch = "x86")]
impl ptr::Arg32 for HIcmp {}

impl HIcmp {
    /// `INVALID_HANDLE_VALUE`.
    const INVALID: HIcmp = HIcmp(Handle::from_wide(u64::MAX));

    /// Does it name an event of this process? One that the program made itself
    /// passes too.
    fn is_open(self) -> bool {
        let mut info = EventBasicInformation::default();
        let room = size_of::<EventBasicInformation>() as u32;
        k::NtQueryEvent(self.0, EVENT_BASIC_INFORMATION, GuestPtr::of(&mut info), room, GuestPtr::null()).is_success()
    }
}

/// `HANDLE IcmpCreateFile(void)` (D907): a handle a program closes with
/// `IcmpCloseHandle`. Windows' is a handle to the IP driver; minwine's
/// names an event of this process that nothing signals (inferred: no
/// program can tell, it is only passed back to the Icmp functions).
/// `INVALID_HANDLE_VALUE` with the error on a failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IcmpCreateFile() -> HIcmp {
    let mut h = Handle::NULL;
    let status = k::NtCreateEvent(GuestPtr::of(&mut h), EVENT_ALL_ACCESS, 0, NOTIFICATION_EVENT, 0);
    if status != NtStatus::SUCCESS {
        ptr::set_last_error(k::RtlNtStatusToDosError(status));
        return HIcmp::INVALID;
    }
    HIcmp(h)
}

/// `BOOL IcmpCloseHandle(HANDLE IcmpHandle)` (D907): closes the handle;
/// one that is not open is FALSE with `ERROR_INVALID_HANDLE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn IcmpCloseHandle(h: HIcmp) -> u32 {
    if k::NtClose(h.0) != NtStatus::SUCCESS {
        return Win32Error::InvalidHandle.fail();
    }
    1
}

/// `DWORD IcmpSendEcho(HANDLE IcmpHandle, IPAddr DestinationAddress, LPVOID
/// RequestData, WORD RequestSize, PIP_OPTION_INFORMATION RequestOptions,
/// LPVOID ReplyBuffer, DWORD ReplySize, DWORD Timeout)` (D907): 0 replies.
/// A reply buffer smaller than Learn's minimum (one `ICMP_ECHO_REPLY`, the
/// request's data and 8 bytes for an ICMP error) is
/// `ERROR_INSUFFICIENT_BUFFER` (inferred code), a handle that is none
/// `ERROR_INVALID_PARAMETER` (Learn; the order of the two is inferred, D1440);
/// otherwise `ERROR_NOT_SUPPORTED`: minwine's sockets carry TCP and UDP only, and no
/// echo request is sent (`limit icmp-echo`, a stub the target needs).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn IcmpSendEcho(
    h: HIcmp,
    _dest: u32,
    _data: GuestPtr<u8>,
    size: u16,
    _options: GuestPtr<u8>,
    reply: GuestPtr<u8>,
    reply_size: u32,
    _timeout: u32,
) -> u32 {
    if reply.is_null() || u64::from(reply_size) < ECHO_REPLY_SIZE + u64::from(size) + 8 {
        return Win32Error::InsufficientBuffer.fail();
    }
    if !h.is_open() {
        return Win32Error::InvalidParameter.fail();
    }
    Win32Error::NotSupported.fail()
}

/// A `NET_IF_COMPARTMENT_ID`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct CompartmentId(u32);

impl CompartmentId {
    /// `NET_IF_COMPARTMENT_ID_PRIMARY`: the one network compartment a machine
    /// without containers has (D909).
    const PRIMARY: CompartmentId = CompartmentId(1);
}

/// `NET_IF_COMPARTMENT_ID GetCurrentThreadCompartmentId(void)` (D909): the
/// primary compartment, the only one minwine has (inferred: a thread of a
/// process outside a container is in it).
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThreadCompartmentId() -> CompartmentId {
    CompartmentId::PRIMARY
}

/// `NETIO_STATUS SetCurrentThreadCompartmentId(NET_IF_COMPARTMENT_ID
/// CompartmentId)` (D909): moving to the primary compartment, where the
/// thread is, is `NO_ERROR`; another id names no compartment and is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentThreadCompartmentId(id: CompartmentId) -> Win32Error {
    if id == CompartmentId::PRIMARY { Win32Error::Success } else { Win32Error::InvalidParameter }
}

/// `MibIfTableNormal`, the first `MIB_IF_TABLE_LEVEL`.
const MIB_IF_TABLE_NORMAL: u32 = 0;
/// `MibIfTableNormalWithoutStatistics`, the last (`MibIfTableRaw` is 1).
const MIB_IF_TABLE_NORMAL_WITHOUT_STATISTICS: u32 = 2;

nt_types::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// `MIB_IF_TABLE2` without a row. The rows' alignment pads the count.
    #[repr(C)]
    pub struct MibIfTable2 {
        num_entries: u32 = 0,
        _pad: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16)]
    /// The start of `MIB_IF_ROW2`: what names the interface.
    #[repr(C)]
    pub struct MibIfRow2Key {
        interface_luid: u64 = 0,
        interface_index: u32 = 8,
    }
}

/// `NETIO_STATUS GetIfTable2Ex(MIB_IF_TABLE_LEVEL Level, PMIB_IF_TABLE2
/// *Table)` (D958): a table of no interfaces, `NO_ERROR`, under the same
/// `limit iphlpapi-adapters` as `GetAdaptersAddresses` (D808, D880): a
/// Windows machine always lists at least its loopback interface here. The
/// table is a process-heap block the caller frees with `FreeMibTable`. A
/// NULL `Table` or an unknown level is `ERROR_INVALID_PARAMETER` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetIfTable2Ex(level: u32, table: GuestPtr<GuestPtr<MibIfTable2>>) -> Win32Error {
    if table.is_null() || level > MIB_IF_TABLE_NORMAL_WITHOUT_STATISTICS {
        return Win32Error::InvalidParameter;
    }
    // Before there is a block that nobody would free.
    table.probe_write();
    // Zeroed: `NumEntries` is 0.
    let Some(block) = k::HeapBlock::new_zeroed(size_of::<MibIfTable2>() as u64) else {
        return Win32Error::NotEnoughMemory;
    };
    table.write(GuestPtr::new(block.into_raw()));
    Win32Error::Success
}

/// `NETIO_STATUS GetIfTable2(PMIB_IF_TABLE2 *Table)` (D958): `GetIfTable2Ex`
/// at `MibIfTableNormal` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetIfTable2(table: GuestPtr<GuestPtr<MibIfTable2>>) -> Win32Error {
    GetIfTable2Ex(MIB_IF_TABLE_NORMAL, table)
}

/// `NETIO_STATUS GetIfEntry2(PMIB_IF_ROW2 Row)` (D958): minwine lists no
/// interface, so a row naming one by `InterfaceLuid` or, when that is zero,
/// `InterfaceIndex` is `ERROR_FILE_NOT_FOUND`, Learn's code for an interface
/// "not a value on the local machine". A NULL row, or one with both
/// unspecified, is `ERROR_INVALID_PARAMETER` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetIfEntry2(row: GuestPtr<MibIfRow2Key>) -> Win32Error {
    if row.is_null() {
        return Win32Error::InvalidParameter;
    }
    let luid = field!(row, MibIfRow2Key.interface_luid).read();
    let index = field!(row, MibIfRow2Key.interface_index).read();
    if luid == 0 && index == 0 { Win32Error::InvalidParameter } else { Win32Error::FileNotFound }
}

/// `VOID FreeMibTable(PVOID Memory)` (D958): frees a table this DLL handed
/// out; NULL is nothing to free (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn FreeMibTable(memory: GuestPtr<MibIfTable2>) {
    drop(k::HeapBlock::from_raw(memory.addr()));
}
