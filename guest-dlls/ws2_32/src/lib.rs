//! Our ws2_32.dll (M9 Task 46, D749): Winsock 2 over host sockets.
//!
//! - A SOCKET is an NT handle to the NT layer's socket object; every
//!   socket call is one `MinwineSocket` request (syscall 157,
//!   `nt_types::socket`) carrying neutral records. Every Windows value is
//!   checked and translated here with `crates/winsock`, never passed
//!   through (D749 item 8).
//! - A Winsock error comes back as the status `0xE057_0000 | e`; the few
//!   NT statuses a socket call can return map to Winsock errors
//!   (`winsock::error::from_status`, D749 item 2). Errors are the TEB's
//!   last error, so `WSAGetLastError` and `GetLastError` agree (D749
//!   item 9).
//! - `WSAStartup` and `WSACleanup` count here; every socket function
//!   fails with `WSANOTINITIALISED` while the count is 0, except the
//!   byte-order and `inet_*` helpers, the error pair, the event wrappers
//!   and `__WSAFDIsSet`.
//! - [`sock`]: sockets and their calls; [`wait`]: `select`, `WSAPoll` and
//!   the event calls; [`asynch`]: the window-message calls; [`names`]: the resolver, `gethost*`, `getproto*`,
//!   `getserv*` and the text forms of addresses.
//! - [`connect`], [`catalog`], [`lookup`] (D1325): conditional accepts and
//!   connects by name; the installed protocols and providers; name-space
//!   queries and asynchronous lookups.
//! - Each export is at Windows' ordinal (`exports.def`), so each is an
//!   assembly label of [`guest_common::own_entry!`] jumping to its
//!   function here.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod asynch;
mod catalog;
mod connect;
mod imports;
mod lookup;
mod names;
mod overlapped;
mod ptr;
mod sock;
mod wait;

use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::Ptr;

use imports::HeapBlock;
use nt_types::{NtStatus, RawCall, Sysno};
use winsock::error::{self as we, WSAEFAULT, WSANOTINITIALISED};
use winsock::startup;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::explicit_allocators_only!();

guest_common::own_entry! {
    accept => sock::accept,
    bind => sock::bind,
    closesocket => sock::closesocket,
    connect => sock::connect,
    getpeername => sock::getpeername,
    getsockname => sock::getsockname,
    getsockopt => sock::getsockopt,
    htonl => swap_u32,
    htons => swap_u16,
    ioctlsocket => sock::ioctlsocket,
    inet_addr => names::inet_addr,
    inet_ntoa => names::inet_ntoa,
    listen => sock::listen,
    ntohl => swap_u32,
    ntohs => swap_u16,
    recv => sock::recv,
    recvfrom => sock::recvfrom,
    select => wait::select,
    send => sock::send,
    sendto => sock::sendto,
    setsockopt => sock::setsockopt,
    shutdown => sock::shutdown,
    socket => sock::socket,
    FreeAddrInfoW => names::freeaddrinfo,
    GetAddrInfoW => names::GetAddrInfoW,
    GetNameInfoW => names::GetNameInfoW,
    WSAAddressToStringW => names::WSAAddressToStringW,
    WSAAsyncGetHostByAddr => asynch::WSAAsyncGetHostByAddr,
    WSAAsyncGetHostByName => asynch::WSAAsyncGetHostByName,
    WSAAsyncGetProtoByName => asynch::WSAAsyncGetProtoByName,
    WSAAsyncGetProtoByNumber => asynch::WSAAsyncGetProtoByNumber,
    WSAAsyncGetServByName => asynch::WSAAsyncGetServByName,
    WSAAsyncGetServByPort => asynch::WSAAsyncGetServByPort,
    WSAAsyncSelect => asynch::WSAAsyncSelect,
    WSACancelAsyncRequest => asynch::WSACancelAsyncRequest,
    WSACloseEvent => wait::WSACloseEvent,
    WSAConnect => sock::WSAConnect,
    WSACreateEvent => wait::WSACreateEvent,
    gethostbyaddr => names::gethostbyaddr,
    gethostbyname => names::gethostbyname,
    getprotobyname => names::getprotobyname,
    getprotobynumber => names::getprotobynumber,
    getservbyname => names::getservbyname,
    getservbyport => names::getservbyport,
    gethostname => names::gethostname,
    WSADuplicateSocketW => sock::WSADuplicateSocketW,
    WSAEnumNetworkEvents => wait::WSAEnumNetworkEvents,
    WSAEventSelect => wait::WSAEventSelect,
    WSAGetOverlappedResult => overlapped::WSAGetOverlappedResult,
    WSAIoctl => sock::WSAIoctl,
    WSAPoll => wait::WSAPoll,
    WSARecv => overlapped::WSARecv,
    WSASend => overlapped::WSASend,
    WSASendDisconnect => sock::WSASendDisconnect,
    WSAResetEvent => wait::WSAResetEvent,
    WSASetEvent => wait::WSASetEvent,
    WSAGetLastError => WSAGetLastError,
    WSASetLastError => WSASetLastError,
    WSAStartup => WSAStartup,
    WSACleanup => WSACleanup,
    WSASocketA => sock::WSASocketA,
    WSASocketW => sock::WSASocketW,
    WSAStringToAddressW => names::WSAStringToAddressW,
    WSAWaitForMultipleEvents => wait::WSAWaitForMultipleEvents,
    __WSAFDIsSet => wait::__WSAFDIsSet,
    freeaddrinfo => names::freeaddrinfo,
    getaddrinfo => names::getaddrinfo,
    getnameinfo => names::getnameinfo,
    inet_ntop => names::inet_ntop,
    inet_pton => names::inet_pton,
    InetNtopW => names::InetNtopW,
    // P17 (D1325).
    FreeAddrInfoEx => lookup::FreeAddrInfoEx,
    FreeAddrInfoExW => lookup::FreeAddrInfoEx,
    GetAddrInfoExA => lookup::GetAddrInfoExA,
    GetAddrInfoExCancel => lookup::GetAddrInfoExCancel,
    GetAddrInfoExOverlappedResult => lookup::GetAddrInfoExOverlappedResult,
    GetAddrInfoExW => lookup::GetAddrInfoExW,
    GetHostNameW => names::GetHostNameW,
    InetPtonW => names::InetPtonW,
    SetAddrInfoExA => lookup::set_addrinfo,
    SetAddrInfoExW => lookup::set_addrinfo,
    WSAAccept => connect::WSAAccept,
    WSAAddressToStringA => names::WSAAddressToStringA,
    WSACancelBlockingCall => catalog::removed_call,
    WSAConnectByList => connect::WSAConnectByList,
    WSAConnectByNameA => connect::WSAConnectByNameA,
    WSAConnectByNameW => connect::WSAConnectByNameW,
    WSADuplicateSocketA => sock::WSADuplicateSocketA,
    WSAEnumNameSpaceProvidersA => catalog::WSAEnumNameSpaceProvidersA,
    WSAEnumNameSpaceProvidersExA => catalog::WSAEnumNameSpaceProvidersExA,
    WSAEnumNameSpaceProvidersExW => catalog::WSAEnumNameSpaceProvidersExW,
    WSAEnumNameSpaceProvidersW => catalog::WSAEnumNameSpaceProvidersW,
    WSAEnumProtocolsA => catalog::WSAEnumProtocolsA,
    WSAEnumProtocolsW => catalog::WSAEnumProtocolsW,
    WSAGetQOSByName => catalog::WSAGetQOSByName,
    WSAGetServiceClassInfoA => catalog::service_class_info,
    WSAGetServiceClassInfoW => catalog::service_class_info,
    WSAGetServiceClassNameByClassIdA => catalog::service_class_name,
    WSAGetServiceClassNameByClassIdW => catalog::service_class_name,
    WSAHtonl => sock::swap_u32_of,
    WSAHtons => sock::swap_u16_of,
    WSAInstallServiceClassA => catalog::install_service_class,
    WSAInstallServiceClassW => catalog::install_service_class,
    WSAIsBlocking => catalog::WSAIsBlocking,
    WSAJoinLeaf => connect::WSAJoinLeaf,
    WSALookupServiceBeginA => lookup::WSALookupServiceBeginA,
    WSALookupServiceBeginW => lookup::WSALookupServiceBeginW,
    WSALookupServiceEnd => lookup::WSALookupServiceEnd,
    WSALookupServiceNextA => lookup::WSALookupServiceNextA,
    WSALookupServiceNextW => lookup::WSALookupServiceNextW,
    WSANSPIoctl => lookup::WSANSPIoctl,
    WSANtohl => sock::swap_u32_of,
    WSANtohs => sock::swap_u16_of,
    WSARecvDisconnect => sock::WSARecvDisconnect,
    WSARecvFrom => overlapped::WSARecvFrom,
    WSARemoveServiceClass => catalog::WSARemoveServiceClass,
    WSASendMsg => overlapped::WSASendMsg,
    WSASendTo => overlapped::WSASendTo,
    WSASetBlockingHook => catalog::WSASetBlockingHook,
    WSASetServiceA => catalog::set_service,
    WSASetServiceW => catalog::set_service,
    WSAStringToAddressA => names::WSAStringToAddressA,
    WSAUnadvertiseProvider => catalog::WSAUnadvertiseProvider,
    WSAUnhookBlockingHook => catalog::removed_call,
}

const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_THREAD_DETACH: u32 = 3;

extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    match reason {
        DLL_PROCESS_ATTACH => u32::from(thread::init()),
        DLL_THREAD_DETACH => {
            thread::drop_buffers();
            1
        }
        _ => 1,
    }
}

guest_common::dll_entry!(dll_main);

/// `SOCKET_ERROR`.
pub(crate) const SOCKET_ERROR: i32 = -1;
/// `INVALID_SOCKET`.
pub(crate) const INVALID_SOCKET: u64 = !0;

/// A Winsock result: the value, or the Winsock error to set.
pub(crate) type R<T> = Result<T, u32>;

/// `MinwineSocket(h, operation, input, output, out_len, ret)`: the status.
pub(crate) fn gate(h: u64, operation: u32, input: &[u8], output: u64, out_len: u32, ret: u64) -> u32 {
    let args = [h, u64::from(operation), ptr::buf_addr(input), input.len() as u64, output, u64::from(out_len), ret];
    ptr::gate_call(&RawCall::new(Sysno::MinwineSocket, &args)).0
}

/// `Ok` for a success status, else its Winsock error.
pub(crate) fn check(status: u32) -> R<()> {
    if NtStatus(status).is_success() { Ok(()) } else { Err(we::from_status(status)) }
}

/// Set the last error to `e`.
pub(crate) fn fail(e: u32) {
    ptr::set_last_error(e);
}

/// An `int` result: the value, or `SOCKET_ERROR` with the error set.
pub(crate) fn int(r: R<i32>) -> i32 {
    r.unwrap_or_else(|e| {
        fail(e);
        SOCKET_ERROR
    })
}

/// A pointer result: the value, or NULL with the error set.
pub(crate) fn pointer(r: R<u64>) -> u64 {
    r.unwrap_or_else(|e| {
        fail(e);
        0
    })
}

/// `WSAStartup`'s count (D749 item 9).
static STARTED: AtomicU32 = AtomicU32::new(0);

/// `WSANOTINITIALISED` unless `WSAStartup` has succeeded more often than
/// `WSACleanup`.
pub(crate) fn started() -> R<()> {
    if STARTED.load(Ordering::Acquire) == 0 { Err(WSANOTINITIALISED) } else { Ok(()) }
}

/// `WSAStartup(wVersionRequested, lpWSAData)`: the error is returned, not
/// set (Learn).
extern "system" fn WSAStartup(requested: u16, data: Ptr) -> i32 {
    let data = nt_types::wide(data);
    if data == 0 {
        return WSAEFAULT as i32;
    }
    let (version, r) = match startup::negotiate(requested) {
        Ok(v) => (v, 0),
        Err(e) => (startup::HIGH_VERSION, e),
    };
    write_wsa_data(data, &startup::wsa_data(version));
    if r == 0 {
        STARTED.fetch_add(1, Ordering::AcqRel);
    }
    r as i32
}

/// `WSADATA` in the program's layout, whole.
fn write_wsa_data(at: u64, d: &nt_types::abi::WsaData) {
    ptr::GuestPtr::<nt_types::abi::WsaData>::new(at).write(*d);
}

/// `WSACleanup()`: one `WSAStartup` undone. Open sockets stay open
/// (inferred, D749 item 9).
extern "system" fn WSACleanup() -> i32 {
    let r = STARTED.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
    int(r.map(|_| 0).map_err(|_| WSANOTINITIALISED))
}

extern "system" fn WSAGetLastError() -> i32 {
    ptr::last_error() as i32
}

extern "system" fn WSASetLastError(e: i32) {
    ptr::set_last_error(e as u32);
}

/// `htonl` and `ntohl`: one function, as on Windows.
extern "system" fn swap_u32(v: u32) -> u32 {
    v.swap_bytes()
}

/// `htons` and `ntohs`.
extern "system" fn swap_u16(v: u16) -> u16 {
    v.swap_bytes()
}

/// The per-thread buffers of `gethostbyname`/`gethostbyaddr`,
/// `inet_ntoa` (D749 item 8), `getprotoby*` and `getservby*` (D1074): one process-heap block per thread in a TLS
/// slot, made at first use and freed at `DLL_THREAD_DETACH`. A result stays
/// valid until the same thread's next call of its family.
pub(crate) mod thread {
    use super::*;
    use winsock::database::ENTRY_SIZE;

    /// The `hostent` area: the structure, its two pointer arrays, the
    /// addresses and the name.
    pub const HOSTENT: u64 = 0;
    pub const HOSTENT_SIZE: u64 = 1024;
    /// `inet_ntoa`'s 16 bytes.
    pub const NTOA: u64 = HOSTENT + HOSTENT_SIZE;
    /// The `protoent` area, then the `servent` one: each the structure, its
    /// alias list and its strings.
    pub const PROTOENT: u64 = NTOA + 16;
    pub const SERVENT: u64 = PROTOENT + ENTRY_SIZE as u64;
    const SIZE: u64 = SERVENT + ENTRY_SIZE as u64;

    static SLOT: AtomicU32 = AtomicU32::new(u32::MAX);

    pub fn init() -> bool {
        let s = imports::TlsAlloc();
        SLOT.store(s, Ordering::Relaxed);
        s != u32::MAX
    }

    /// This thread's block, made on first use; `None` without memory. The
    /// last error is kept: `TlsGetValue` sets it.
    pub fn buffers() -> Option<u64> {
        let slot = SLOT.load(Ordering::Relaxed);
        if slot == u32::MAX {
            return None;
        }
        let saved = ptr::last_error();
        let mut b = imports::TlsGetValue(slot);
        if b == 0 {
            // The slot owns it until `drop_buffers`.
            b = HeapBlock::new_zeroed(SIZE).map_or(0, HeapBlock::into_raw);
            if b != 0 {
                imports::TlsSetValue(slot, b);
            }
        }
        ptr::set_last_error(saved);
        (b != 0).then_some(b)
    }

    pub fn drop_buffers() {
        let slot = SLOT.load(Ordering::Relaxed);
        if slot == u32::MAX {
            return;
        }
        if let Some(b) = HeapBlock::from_raw(imports::TlsGetValue(slot)) {
            imports::TlsSetValue(slot, 0);
            drop(b);
        }
    }
}
