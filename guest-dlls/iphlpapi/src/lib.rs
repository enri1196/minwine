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
use guest_common::handles::HandleTable;
use guest_common::ptr::{self, GuestPtr};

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
    NoData = 232,
    NotFound = 1168,
    /// `IP_GENERAL_FAILURE` (`ipexport.h`).
    IpGeneralFailure = 11050,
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
/// `AF_INET` and `AF_INET6` or a NULL `SizePointer` is
/// `ERROR_INVALID_PARAMETER` (Learn); `*SizePointer` is left as it was
/// (inferred). `Reserved` is not looked at (observed, D1442).
#[unsafe(no_mangle)]
pub extern "system" fn GetAdaptersAddresses(
    family: u32,
    _flags: u32,
    _reserved: GuestPtr<u8>,
    _out: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> Win32Error {
    if !matches!(family, AF_UNSPEC | AF_INET | AF_INET6) || size.is_null() {
        return Win32Error::InvalidParameter;
    }
    Win32Error::NoData
}

/// `sizeof(ICMP_ECHO_REPLY)`: 40 on x64, 28 on x86.
const ECHO_REPLY_SIZE: u64 = nt_types::pick(40, 28) as u64;

guest_common::handle_types! {
    /// The handle that `IcmpCreateFile` gives: a block's address.
    HIcmp;
}

impl HIcmp {
    /// `INVALID_HANDLE_VALUE`.
    const INVALID: HIcmp = HIcmp::from_wide(u64::MAX);
}

/// The open ICMP handles. The most of them is a limit of minwine's.
static ICMP: HandleTable<k::HeapBlock, 256, HIcmp> = HandleTable::new();

/// `HANDLE IcmpCreateFile(void)` (D907): a handle a program closes with
/// `IcmpCloseHandle`, and which only the Icmp functions take. Nothing is
/// behind minwine's. `INVALID_HANDLE_VALUE` with the error on a failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IcmpCreateFile() -> HIcmp {
    let made = k::HeapBlock::new_zeroed(8).and_then(|block| ICMP.insert(block).ok());
    made.unwrap_or_else(|| {
        Win32Error::NotEnoughMemory.fail();
        HIcmp::INVALID
    })
}

/// `BOOL IcmpCloseHandle(HANDLE IcmpHandle)` (D907): closes the handle. NULL and
/// `INVALID_HANDLE_VALUE` are `ERROR_INVALID_PARAMETER` (observed, D1442).
/// Another one that is not open is `ERROR_INVALID_HANDLE`, where Windows faults:
/// it reads what the handle points to.
#[unsafe(no_mangle)]
pub extern "system" fn IcmpCloseHandle(h: HIcmp) -> u32 {
    if h.is_null() || h == HIcmp::INVALID {
        return Win32Error::InvalidParameter.fail();
    }
    match ICMP.remove(h) {
        Some(_block) => 1,
        None => Win32Error::InvalidHandle.fail(),
    }
}

/// `DWORD IcmpSendEcho(HANDLE IcmpHandle, IPAddr DestinationAddress, LPVOID
/// RequestData, WORD RequestSize, PIP_OPTION_INFORMATION RequestOptions,
/// LPVOID ReplyBuffer, DWORD ReplySize, DWORD Timeout)` (D907): 0 replies.
/// A NULL reply buffer, one without room for an `ICMP_ECHO_REPLY` and a handle
/// that is none are `ERROR_INVALID_PARAMETER`; without room for the request's
/// data after the reply it is `IP_GENERAL_FAILURE`. The 8 bytes that Learn wants
/// for an ICMP error are not asked for (observed, D1442).
/// Otherwise `ERROR_NOT_SUPPORTED`: minwine's sockets carry TCP and UDP only, and no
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
    let room = u64::from(reply_size);
    if reply.is_null() || room < ECHO_REPLY_SIZE || !ICMP.contains(h) {
        return Win32Error::InvalidParameter.fail();
    }
    if room < ECHO_REPLY_SIZE + u64::from(size) {
        return Win32Error::IpGeneralFailure.fail();
    }
    Win32Error::NotSupported.fail()
}

/// A `NET_IF_COMPARTMENT_ID`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct CompartmentId(u32);

impl CompartmentId {
    /// `NET_IF_COMPARTMENT_ID_UNSPECIFIED`.
    const UNSPECIFIED: CompartmentId = CompartmentId(0);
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
/// thread is, is `NO_ERROR`, and so is the unspecified one; another id names no
/// compartment and is `ERROR_NOT_FOUND` (observed, D1442).
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentThreadCompartmentId(id: CompartmentId) -> Win32Error {
    match id {
        CompartmentId::UNSPECIFIED | CompartmentId::PRIMARY => Win32Error::Success,
        _ => Win32Error::NotFound,
    }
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
