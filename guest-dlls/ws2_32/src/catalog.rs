//! What is installed (P17, D1325): the transport protocols, the name-space
//! providers and the service classes; and the calls for what is not there,
//! quality-of-service templates and Windows Sockets 1.1's blocking hooks.

use core::mem::size_of;
use nt_types::{Ptr, SPtr, narrow};

use nt_types::abi::{Guid, WsaBuf, WsaNamespaceInfo, WsaNamespaceInfoEx, WsaProtocolInfoW, WsaQuerySet};
use winsock::catalog;
use winsock::namespace;

use crate::error::*;
use crate::{SOCKET_ERROR, fail, ptr, sock, started};

/// The GUID at `at`; `None` for NULL.
pub fn guid(at: u64) -> Option<Guid> {
    (at != 0).then(|| ptr::GuestPtr::<Guid>::new(at).read())
}

/// The most protocol numbers of a filter that are looked at; more than four
/// different ones never matter.
const MAX_FILTER: usize = 64;

/// `WSAEnumProtocols`'s work: the protocols of the zero-terminated list at
/// `filter` (NULL: all), each given to `put` with its place; their number.
fn protocols(filter: u64, buffer: u64, len: u64, size: usize, put: impl Fn(u64, &WsaProtocolInfoW)) -> R<i32> {
    started()?;
    if len == 0 {
        return Err(WSAEFAULT);
    }
    let mut wanted = [0i32; MAX_FILTER];
    let mut n = 0;
    if filter != 0 {
        let list = ptr::GuestPtr::<i32>::new(filter);
        while n < MAX_FILTER {
            wanted[n] = list.add(n).read();
            if wanted[n] == 0 {
                break;
            }
            n += 1;
        }
    }
    let filter = (filter != 0).then_some(&wanted[..n]);
    let count = catalog::listed(filter).count();
    let need = (count * size) as u32;
    let room = ptr::read_u32(len);
    ptr::write_u32(len, need);
    if room < need || (buffer == 0 && need != 0) {
        return Err(WSAENOBUFS);
    }
    for (i, (id, protocol)) in catalog::listed(filter).enumerate() {
        put(buffer + (i * size) as u64, &catalog::info(protocol, id, 0));
    }
    Ok(count as i32)
}

/// `int WSAEnumProtocolsW(LPINT lpiProtocols, LPWSAPROTOCOL_INFOW
/// lpProtocolBuffer, LPDWORD lpdwBufferLength)`: the four protocols a socket
/// can have here. The length needed is always written back (Learn).
pub extern "system" fn WSAEnumProtocolsW(filter: Ptr, buffer: Ptr, len: Ptr) -> i32 {
    let (filter, buffer, len) = (nt_types::wide(filter), nt_types::wide(buffer), nt_types::wide(len));
    int(protocols(filter, buffer, len, size_of::<WsaProtocolInfoW>(), |at, w| {
        ptr::GuestPtr::<WsaProtocolInfoW>::new(at).write(*w);
    }))
}

pub extern "system" fn WSAEnumProtocolsA(filter: Ptr, buffer: Ptr, len: Ptr) -> i32 {
    let (filter, buffer, len) = (nt_types::wide(filter), nt_types::wide(buffer), nt_types::wide(len));
    int(protocols(filter, buffer, len, catalog::INFO_A_SIZE, |at, w| ptr::write_out(at, &catalog::narrow(w))))
}

/// `WSAEnumNameSpaceProviders`'s work: the DNS provider as one structure of
/// `size` bytes, its name behind it (Learn). Too little room is `WSAEFAULT`
/// with the length needed.
fn providers(len: u64, buffer: u64, size: usize, wide: bool, put: impl Fn(WsaNamespaceInfo)) -> i32 {
    int((|| {
        started()?;
        if len == 0 {
            return Err(WSAEFAULT);
        }
        let name = namespace::PROVIDER_NAME;
        let need = size + if wide { 2 } else { 1 } * (name.len() + 1);
        let room = ptr::read_u32(len) as usize;
        if buffer == 0 || room < need {
            ptr::write_u32(len, need as u32);
            return Err(WSAEFAULT);
        }
        let at = buffer + size as u64;
        write_text(at, name, wide);
        put(WsaNamespaceInfo {
            provider: namespace::PROVIDER,
            name_space: namespace::NS_DNS,
            active: 1,
            version: 0,
            identifier: narrow(at),
        });
        Ok(1)
    })())
}

/// `s` and its NUL at `at`, in UTF-16 or in bytes.
pub fn write_text(at: u64, s: &str, wide: bool) {
    if wide {
        let to = ptr::GuestPtr::<u16>::new(at);
        for (i, u) in s.encode_utf16().chain([0]).enumerate() {
            to.add(i).write(u);
        }
    } else {
        ptr::write_out(at, s.as_bytes());
        ptr::GuestPtr::<u8>::new(at).add(s.len()).write(0);
    }
}

fn plain_providers(len: Ptr, buffer: Ptr, wide: bool) -> i32 {
    let buffer = nt_types::wide(buffer);
    providers(nt_types::wide(len), buffer, size_of::<WsaNamespaceInfo>(), wide, |info| {
        ptr::GuestPtr::<WsaNamespaceInfo>::new(buffer).write(info);
    })
}

/// The provider has no provider-specific blob; Learn: only NS_EMAIL's has.
fn extended_providers(len: Ptr, buffer: Ptr, wide: bool) -> i32 {
    let buffer = nt_types::wide(buffer);
    providers(nt_types::wide(len), buffer, size_of::<WsaNamespaceInfoEx>(), wide, |info| {
        ptr::GuestPtr::<WsaNamespaceInfoEx>::new(buffer)
            .write(WsaNamespaceInfoEx { info, ..WsaNamespaceInfoEx::default() });
    })
}

/// `INT WSAEnumNameSpaceProvidersW(LPDWORD lpdwBufferLength,
/// LPWSANAMESPACE_INFOW lpnspBuffer)`.
pub extern "system" fn WSAEnumNameSpaceProvidersW(len: Ptr, buffer: Ptr) -> i32 {
    plain_providers(len, buffer, true)
}

pub extern "system" fn WSAEnumNameSpaceProvidersA(len: Ptr, buffer: Ptr) -> i32 {
    plain_providers(len, buffer, false)
}

pub extern "system" fn WSAEnumNameSpaceProvidersExW(len: Ptr, buffer: Ptr) -> i32 {
    extended_providers(len, buffer, true)
}

pub extern "system" fn WSAEnumNameSpaceProvidersExA(len: Ptr, buffer: Ptr) -> i32 {
    extended_providers(len, buffer, false)
}

/// `WSAGetServiceClassInfoA` and `W(lpProviderId, lpServiceClassId,
/// lpdwBufSize, lpServiceClassInfo)`: the DNS provider keeps no service
/// classes, which is Learn's `WSAEOPNOTSUPP`; a NULL argument or another
/// provider is `WSAEINVAL`.
pub extern "system" fn service_class_info(provider: Ptr, class: Ptr, size: Ptr, info: Ptr) -> i32 {
    int(started().and_then(|()| {
        if [class, size, info].contains(&0) || guid(nt_types::wide(provider)) != Some(namespace::PROVIDER) {
            return Err(WSAEINVAL);
        }
        Err(WSAEOPNOTSUPP)
    }))
}

/// `WSAGetServiceClassNameByClassIdA` and `W(lpServiceClassId,
/// lpszServiceClassName, lpdwBufferLength)`: as [`service_class_info`].
pub extern "system" fn service_class_name(class: Ptr, _name: Ptr, len: Ptr) -> i32 {
    int(started().and(Err(if class == 0 || len == 0 { WSA_INVALID_PARAMETER } else { WSAEOPNOTSUPP })))
}

/// `WSAInstallServiceClassA` and `W(lpServiceClassInfo)`: no provider here
/// stores one, which is Learn's `WSAEOPNOTSUPP`.
pub extern "system" fn install_service_class(info: Ptr) -> i32 {
    int(started().and(Err(if info == 0 { WSAEINVAL } else { WSAEOPNOTSUPP })))
}

/// `WSARemoveServiceClass(lpServiceClassId)`: none is installed, so none is
/// found (`WSATYPE_NOT_FOUND`, Learn).
pub extern "system" fn WSARemoveServiceClass(class: Ptr) -> i32 {
    int(started().and(Err(if class == 0 { WSAEINVAL } else { WSATYPE_NOT_FOUND })))
}

/// `WSASetServiceA` and `W(lpqsRegInfo, essOperation, dwControlFlags)`: DNS
/// takes no registration. Learn calls the operation a "NOP for the DNS
/// namespace"; minwine says `WSAEOPNOTSUPP` instead of a success that
/// publishes nothing. A service to remove is not there
/// (`WSASERVICE_NOT_FOUND`, Learn).
pub extern "system" fn set_service(info: Ptr, operation: u32, _flags: u32) -> i32 {
    /// `RNRSERVICE_REGISTER`, `RNRSERVICE_DEREGISTER`, `RNRSERVICE_DELETE`.
    const REGISTER: u32 = 0;
    const DELETE: u32 = 2;
    int(started().and_then(|()| {
        let info = nt_types::wide(info);
        if info == 0 || operation > DELETE {
            return Err(WSAEINVAL);
        }
        let q = ptr::GuestPtr::<WsaQuerySet>::new(info).read();
        if q.size as usize != size_of::<WsaQuerySet>() || q.instance_name == 0 || q.class_id == 0 {
            return Err(WSAEINVAL);
        }
        // Learn: with a provider named, the name space is ignored.
        match guid(nt_types::wide(q.provider)) {
            Some(p) => namespace::select(namespace::NS_ALL, Some(p))?,
            None => namespace::select(q.name_space, None)?,
        }
        Err(if operation == REGISTER { WSAEOPNOTSUPP } else { WSASERVICE_NOT_FOUND })
    }))
}

/// `WSAUnadvertiseProvider(puuidProviderId)`: no provider can be advertised
/// here (`WSAAdvertiseProvider` is absent), so any is `WSAEINVAL`, the one
/// error Learn gives.
pub extern "system" fn WSAUnadvertiseProvider(_provider: Ptr) -> i32 {
    fail(WSAEINVAL);
    SOCKET_ERROR
}

/// `BOOL WSAGetQOSByName(SOCKET s, LPWSABUF lpQOSName, LPQOS lpQOS)`: there
/// are no templates. Asking for their names (an empty string in the buffer)
/// gives the list of none; a name is `WSAEINVAL` (inferred: Learn has no
/// error for a name that is not there).
pub extern "system" fn WSAGetQOSByName(s: SPtr, name: Ptr, qos: Ptr) -> i32 {
    let r = (|| {
        started()?;
        sock::info(crate::handle::Socket::from_wide(nt_types::wide_s(s)))?;
        let name = nt_types::wide(name);
        if name == 0 {
            return Err(WSAEFAULT);
        }
        let b = ptr::GuestPtr::<WsaBuf>::new(name).read();
        if b.buf == 0 || b.len == 0 {
            return Err(WSAEFAULT);
        }
        let text = ptr::GuestPtr::<u8>::new(nt_types::wide(b.buf));
        if text.read() == 0 {
            // The zero-length name that ends the list is there already.
            return Ok(());
        }
        Err(if qos == 0 { WSAEFAULT } else { WSAEINVAL })
    })();
    match r {
        Ok(()) => 1,
        Err(e) => {
            fail(e);
            0
        }
    }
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

/// `WSASetBlockingHook(lpBlockFunc)`: as [`removed_call`], NULL.
pub extern "system" fn WSASetBlockingHook(_hook: Ptr) -> u64 {
    crate::pointer(started().and(Err(WSAEOPNOTSUPP)))
}
