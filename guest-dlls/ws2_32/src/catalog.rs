//! What is installed (P17, D1325): the transport protocols, the name-space
//! providers and the service classes; and the calls for what is not there,
//! quality-of-service templates and Windows Sockets 1.1's blocking hooks.

use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{Guid, WsaBuf, WsaNamespaceInfo, WsaNamespaceInfoEx, WsaProtocolInfoW, WsaQuerySet};
use winsock::{catalog, namespace};

use crate::error::*;
use crate::handle::Socket;
use crate::ptr::{GuestPtr, GuestSlice, Pod};
use crate::sock::{self, Qos, WsaProtocolInfoA};
use crate::started;
use crate::text::{Place, Unit};

/// The GUID at `at`; `None` for NULL.
pub fn guid(at: GuestPtr<Guid>) -> Option<Guid> {
    (!at.is_null()).then(|| at.read())
}

/// The most protocol numbers of a filter that are looked at; more than four
/// different ones never matter.
const MAX_FILTER: usize = 64;

/// `WSAEnumProtocols`'s work: the protocols of the zero-terminated list at
/// `filter` (NULL: all), each as `of` makes it; their number.
fn protocols<T: Pod>(
    filter: GuestPtr<i32>,
    buffer: GuestPtr<T>,
    len: GuestPtr<u32>,
    of: impl Fn(WsaProtocolInfoW) -> T,
) -> i32 {
    int(started().and_then(|()| {
        if len.is_null() {
            return Err(WSAEFAULT);
        }
        let mut wanted = [0i32; MAX_FILTER];
        let mut n = 0;
        while !filter.is_null() && n < MAX_FILTER {
            wanted[n] = filter.add(n).read();
            if wanted[n] == 0 {
                break;
            }
            n += 1;
        }
        let filter = (!filter.is_null()).then_some(&wanted[..n]);
        let count = catalog::listed(filter).count();
        let need = (count * size_of::<T>()) as u32;
        let room = len.read();
        len.write(need);
        if room < need || (buffer.is_null() && need != 0) {
            return Err(WSAENOBUFS);
        }
        for (i, (id, protocol)) in catalog::listed(filter).enumerate() {
            buffer.add(i).write(of(catalog::info(protocol, id, 0)));
        }
        Ok(count as i32)
    }))
}

/// `int WSAEnumProtocolsW(LPINT lpiProtocols, LPWSAPROTOCOL_INFOW
/// lpProtocolBuffer, LPDWORD lpdwBufferLength)`: the four protocols a socket
/// can have here. The length needed is always written back (Learn).
pub extern "system" fn WSAEnumProtocolsW(
    filter: GuestPtr<i32>,
    buffer: GuestPtr<WsaProtocolInfoW>,
    len: GuestPtr<u32>,
) -> i32 {
    protocols(filter, buffer, len, |w| w)
}

pub extern "system" fn WSAEnumProtocolsA(
    filter: GuestPtr<i32>,
    buffer: GuestPtr<WsaProtocolInfoA>,
    len: GuestPtr<u32>,
) -> i32 {
    protocols(filter, buffer, len, |w| WsaProtocolInfoA(catalog::narrow(&w)))
}

/// `WSAEnumNameSpaceProviders`'s work: the DNS provider as one structure that
/// `of` makes, its name behind it in `T`'s characters (Learn). Too little room
/// is `WSAEFAULT` with the length needed.
fn providers<T: Unit, S: Pod>(len: GuestPtr<u32>, buffer: GuestPtr<S>, of: impl Fn(WsaNamespaceInfo) -> S) -> i32 {
    int(started().and_then(|()| {
        if len.is_null() {
            return Err(WSAEFAULT);
        }
        let name = namespace::PROVIDER_NAME;
        let name_at = size_of::<S>();
        let need = name_at + (T::count(name) + 1) * size_of::<T>();
        if buffer.is_null() || (len.read() as usize) < need {
            len.write(need as u32);
            return Err(WSAEFAULT);
        }
        let place = Place::here(GuestSlice::new(buffer.cast(), need));
        place.put_text::<T>(name_at, name);
        buffer.write(of(WsaNamespaceInfo {
            provider: namespace::PROVIDER,
            name_space: namespace::NS_DNS,
            active: 1,
            version: 0,
            identifier: place.pointer(name_at),
        }));
        Ok(1)
    }))
}

/// The provider has no provider-specific blob; Learn: only NS_EMAIL's has.
fn extended(info: WsaNamespaceInfo) -> WsaNamespaceInfoEx {
    WsaNamespaceInfoEx { info, ..WsaNamespaceInfoEx::default() }
}

/// `INT WSAEnumNameSpaceProvidersW(LPDWORD lpdwBufferLength,
/// LPWSANAMESPACE_INFOW lpnspBuffer)`.
pub extern "system" fn WSAEnumNameSpaceProvidersW(len: GuestPtr<u32>, buffer: GuestPtr<WsaNamespaceInfo>) -> i32 {
    providers::<u16, _>(len, buffer, |info| info)
}

pub extern "system" fn WSAEnumNameSpaceProvidersA(len: GuestPtr<u32>, buffer: GuestPtr<WsaNamespaceInfo>) -> i32 {
    providers::<u8, _>(len, buffer, |info| info)
}

pub extern "system" fn WSAEnumNameSpaceProvidersExW(len: GuestPtr<u32>, buffer: GuestPtr<WsaNamespaceInfoEx>) -> i32 {
    providers::<u16, _>(len, buffer, extended)
}

pub extern "system" fn WSAEnumNameSpaceProvidersExA(len: GuestPtr<u32>, buffer: GuestPtr<WsaNamespaceInfoEx>) -> i32 {
    providers::<u8, _>(len, buffer, extended)
}

/// A `WSASERVICECLASSINFO`, which no call here looks into.
pub struct ServiceClassInfo;

/// `WSAGetServiceClassInfoA` and `W(lpProviderId, lpServiceClassId,
/// lpdwBufSize, lpServiceClassInfo)`: the DNS provider keeps no service
/// classes, which is Learn's `WSAEOPNOTSUPP`; a NULL argument or another
/// provider is `WSAEINVAL`.
pub extern "system" fn service_class_info(
    provider: GuestPtr<Guid>,
    class: GuestPtr<Guid>,
    size: GuestPtr<u32>,
    info: GuestPtr<ServiceClassInfo>,
) -> i32 {
    int(started().and_then(|()| {
        if class.is_null() || size.is_null() || info.is_null() || guid(provider) != Some(namespace::PROVIDER) {
            return Err(WSAEINVAL);
        }
        Err(WSAEOPNOTSUPP)
    }))
}

/// `WSAGetServiceClassNameByClassIdA` and `W(lpServiceClassId,
/// lpszServiceClassName, lpdwBufferLength)`: as [`service_class_info`].
pub extern "system" fn service_class_name(class: GuestPtr<Guid>, _name: Ptr, len: GuestPtr<u32>) -> i32 {
    let missing = class.is_null() || len.is_null();
    int(started().and(Err(if missing { WSA_INVALID_PARAMETER } else { WSAEOPNOTSUPP })))
}

/// `WSAInstallServiceClassA` and `W(lpServiceClassInfo)`: no provider here
/// stores one, which is Learn's `WSAEOPNOTSUPP`.
pub extern "system" fn install_service_class(info: GuestPtr<ServiceClassInfo>) -> i32 {
    int(started().and(Err(if info.is_null() { WSAEINVAL } else { WSAEOPNOTSUPP })))
}

/// `WSARemoveServiceClass(lpServiceClassId)`: none is installed, so none is
/// found (`WSATYPE_NOT_FOUND`, Learn).
pub extern "system" fn WSARemoveServiceClass(class: GuestPtr<Guid>) -> i32 {
    int(started().and(Err(if class.is_null() { WSAEINVAL } else { WSATYPE_NOT_FOUND })))
}

/// The error of a registration in `name_space`: DNS takes none, and nothing else
/// is there (native run B12).
pub fn unregistered(name_space: u32, provider: Option<Guid>) -> WsaError {
    match namespace::select(name_space, provider).map_err(WsaError::from) {
        Ok(()) => ERROR_NOT_SUPPORTED,
        Err(WSASERVICE_NOT_FOUND) => WSANO_DATA,
        Err(e) => e,
    }
}

/// `WSASetServiceA` and `W(lpqsRegInfo, essOperation, dwControlFlags)`: DNS
/// takes no registration. Learn calls the operation a "NOP for the DNS
/// namespace"; Windows refuses it.
pub extern "system" fn set_service(info: GuestPtr<WsaQuerySet>, operation: u32, _flags: u32) -> i32 {
    /// `RNRSERVICE_REGISTER`, `RNRSERVICE_DEREGISTER`, `RNRSERVICE_DELETE`.
    const DELETE: u32 = 2;
    int(started().and_then(|()| {
        if info.is_null() {
            return Err(WSAEFAULT);
        }
        if operation > DELETE {
            return Err(WSAEINVAL);
        }
        let q = info.read();
        // Learn: with a provider named, the name space is ignored.
        let provider = guid(GuestPtr::new(nt_types::wide(q.provider)));
        Err(unregistered(if provider.is_some() { namespace::NS_ALL } else { q.name_space }, provider))
    }))
}

/// `WSAUnadvertiseProvider(puuidProviderId)`: no provider can be advertised
/// here (`WSAAdvertiseProvider` is absent), so there is none (the error is of
/// native run B11).
pub extern "system" fn WSAUnadvertiseProvider(_provider: GuestPtr<Guid>) -> i32 {
    int(Err(WSASERVICE_NOT_FOUND))
}

/// `BOOL WSAGetQOSByName(SOCKET s, LPWSABUF lpQOSName, LPQOS lpQOS)`: there
/// are no templates. Asking for their names (an empty string in the buffer)
/// gives the list of none; a name is `WSAEINVAL` (inferred: Learn has no
/// error for a name that is not there).
pub extern "system" fn WSAGetQOSByName(s: Socket, name: GuestPtr<WsaBuf>, qos: GuestPtr<Qos>) -> i32 {
    boolean(started().and_then(|()| {
        sock::info(s)?;
        if name.is_null() {
            return Err(WSAEFAULT);
        }
        let text = GuestPtr::<u8>::new(nt_types::wide(field!(name, WsaBuf.buf).read()));
        if text.is_null() || field!(name, WsaBuf.len).read() == 0 {
            return Err(WSAEFAULT);
        }
        if text.read() == 0 {
            // The zero-length name that ends the list is there already.
            return Ok(());
        }
        Err(if qos.is_null() { WSAEFAULT } else { WSAEINVAL })
    }))
}

/// `WSAIsBlocking()`: Windows Sockets 2 has no blocking hooks (Learn), so
/// no code of a thread runs while the thread is in a blocking call: FALSE.
pub extern "system" fn WSAIsBlocking() -> i32 {
    0
}

/// `WSACancelBlockingCall()` and `WSAUnhookBlockingHook()`: removed in
/// Windows Sockets 2 (Learn); `WSAEOPNOTSUPP` (inferred).
pub extern "system" fn removed_call() -> i32 {
    int(started().and(Err(WSAEOPNOTSUPP)))
}

/// `FARPROC WSASetBlockingHook(FARPROC lpBlockFunc)`: as [`removed_call`],
/// NULL.
pub extern "system" fn WSASetBlockingHook(_hook: Ptr) -> Ptr {
    int(started().and(Err(WSAEOPNOTSUPP)));
    0
}
