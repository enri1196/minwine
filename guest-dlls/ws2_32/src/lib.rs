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
mod error;
mod imports;
mod kernel;
mod lookup;
mod names;
mod overlapped;
mod ptr;
mod sock;
mod thread;
mod wait;

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::handle;
use nt_types::abi::WsaData;
use nt_types::{NtStatus, Ptr, RawCall, Sysno};
use winsock::startup;

use error::{R, WSAEFAULT, WSANOTINITIALISED, WsaError};
use ptr::GuestPtr;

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

const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_THREAD_DETACH: u32 = 3;

/// `reserved` of a detach is NULL for an unload, else the process ends: its
/// memory goes with it, and a thread that is gone may hold any lock.
extern "system" fn dll_main(_instance: Ptr, reason: u32, reserved: Ptr) -> u32 {
    match reason {
        DLL_PROCESS_ATTACH => return u32::from(thread::init()),
        DLL_THREAD_DETACH => thread::end(),
        DLL_PROCESS_DETACH if reserved == 0 => thread::unload(),
        _ => {}
    }
    1
}

guest_common::dll_entry!(dll_main);

/// `SOCKET_ERROR`.
pub(crate) const SOCKET_ERROR: i32 = -1;
/// `INVALID_SOCKET`.
pub(crate) const INVALID_SOCKET: u64 = !0;

/// `MinwineSocket(h, operation, input, output, out_len, ret)`: the status.
pub(crate) fn gate(h: u64, operation: u32, input: &[u8], output: u64, out_len: u32, ret: u64) -> u32 {
    let args = [h, u64::from(operation), ptr::buf_addr(input), input.len() as u64, output, u64::from(out_len), ret];
    ptr::gate_call(&RawCall::new(Sysno::MinwineSocket, &args)).0
}

/// `Ok` for a success status, else its Winsock error.
pub(crate) fn check(status: u32) -> R<()> {
    error::check(NtStatus(status))
}

/// Set the last error to `e`.
pub(crate) fn fail(e: WsaError) {
    e.set();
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
extern "system" fn WSAStartup(requested: u16, data: GuestPtr<WsaData>) -> WsaError {
    if data.is_null() {
        return WSAEFAULT;
    }
    let negotiated = startup::negotiate(requested);
    data.write(startup::wsa_data(negotiated.unwrap_or(startup::HIGH_VERSION)));
    match negotiated {
        Ok(_) => {
            STARTED.fetch_add(1, Ordering::AcqRel);
            WsaError::NONE
        }
        Err(e) => e.into(),
    }
}

/// `WSACleanup()`: one `WSAStartup` undone. Open sockets stay open
/// (inferred, D749 item 9).
extern "system" fn WSACleanup() -> i32 {
    let r = STARTED.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
    error::done(r.map(|_| ()).map_err(|_| WSANOTINITIALISED))
}

extern "system" fn WSAGetLastError() -> WsaError {
    WsaError::new(ptr::last_error())
}

extern "system" fn WSASetLastError(e: WsaError) {
    e.set();
}

/// `htonl` and `ntohl`: one function, as on Windows.
extern "system" fn swap_u32(v: u32) -> u32 {
    v.swap_bytes()
}

/// `htons` and `ntohs`.
extern "system" fn swap_u16(v: u16) -> u16 {
    v.swap_bytes()
}
