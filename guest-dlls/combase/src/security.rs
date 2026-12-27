//! COM's security (D320, D780): the calls stay in the process and are not
//! authenticated, so the settings are accepted and change nothing; a proxy
//! answers with what Windows' has in a process (run r3).

use core::sync::atomic::{AtomicU32, Ordering};

use com::hr;
use guest_common::com::{IClientSecurity, IUnknown};
use guest_common::object::{Answer, OK, check, code};

use crate::apt;
use crate::ptr::GuestPtr;

/// Whether the process's COM security is set: by `CoInitializeSecurity`,
/// or by the first interface marshaled or unmarshaled (Learn: COM then
/// calls it with the registry's defaults).
static SET: AtomicU32 = AtomicU32::new(0);

/// An interface is marshaled or unmarshaled.
pub fn begun() {
    SET.store(1, Ordering::Release);
}

/// A `SECURITY_DESCRIPTOR`, `SOLE_AUTHENTICATION_SERVICE`s or an authentication
/// list, which nothing here looks into.
pub enum Settings {}

/// `HRESULT CoInitializeSecurity(PSECURITY_DESCRIPTOR pSecDesc, LONG
/// cAuthSvc, SOLE_AUTHENTICATION_SERVICE *asAuthSvc, void *pReserved1, DWORD
/// dwAuthnLevel, DWORD dwImpLevel, void *pAuthList, DWORD dwCapabilities,
/// void *pReserved3)` (M10, D780): once per process (Learn): S_OK the first
/// time, RPC_E_TOO_LATE after that or once an interface was marshaled or
/// unmarshaled. A thread with no
/// apartment is CO_E_NOTINITIALIZED (inferred; m10_witcher_imports
/// observes it); the arguments are not checked (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CoInitializeSecurity(
    _descriptor: GuestPtr<Settings>,
    _services: i32,
    _service_list: GuestPtr<Settings>,
    _reserved1: GuestPtr<u8>,
    _authn_level: u32,
    _imp_level: u32,
    _auth_list: GuestPtr<Settings>,
    _capabilities: u32,
    _reserved3: GuestPtr<u8>,
) -> u32 {
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    if SET.swap(1, Ordering::AcqRel) != 0 { hr::RPC_E_TOO_LATE } else { hr::S_OK }
}

/// A proxy's `IClientSecurity::QueryBlanket` (run r3).
pub fn give_blanket(
    [authn, authz, level, imp, caps]: [GuestPtr<u32>; 5],
    name: GuestPtr<GuestPtr<u16>>,
    identity: GuestPtr<GuestPtr<u8>>,
) -> Answer {
    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;
    const RPC_C_AUTHN_LEVEL_PKT_PRIVACY: u32 = 6;
    const RPC_C_IMP_LEVEL_IDENTIFY: u32 = 2;
    for (out, value) in [
        (authn, RPC_C_AUTHN_WINNT),
        (authz, RPC_C_AUTHZ_NONE),
        (level, RPC_C_AUTHN_LEVEL_PKT_PRIVACY),
        (imp, RPC_C_IMP_LEVEL_IDENTIFY),
        (caps, 0),
    ] {
        if !out.is_null() {
            out.write(value);
        }
    }
    if !name.is_null() {
        name.write(GuestPtr::null());
    }
    if !identity.is_null() {
        identity.write(GuestPtr::null());
    }
    OK
}

/// `HRESULT CoQueryProxyBlanket(IUnknown *pProxy, DWORD *pwAuthnSvc, DWORD *pAuthzSvc,
/// LPOLESTR *pServerPrincName, DWORD *pAuthnLevel, DWORD *pImpLevel,
/// RPC_AUTH_IDENTITY_HANDLE *pAuthInfo, DWORD *pCapabilites)`
#[unsafe(no_mangle)]
pub extern "system" fn CoQueryProxyBlanket(
    proxy: GuestPtr<IUnknown>,
    authn: GuestPtr<u32>,
    authz: GuestPtr<u32>,
    name: GuestPtr<GuestPtr<u16>>,
    level: GuestPtr<u32>,
    imp: GuestPtr<u32>,
    identity: GuestPtr<GuestPtr<u8>>,
    caps: GuestPtr<u32>,
) -> u32 {
    if proxy.is_null() {
        return hr::E_INVALIDARG;
    }
    code(proxy.query::<IClientSecurity>().and_then(|security| {
        check(security.ptr().query_blanket(proxy, authn, authz, name, level, imp, identity, caps))
    }))
}

/// `HRESULT CoSetProxyBlanket(IUnknown *pProxy, DWORD dwAuthnSvc, DWORD dwAuthzSvc,
/// OLECHAR *pServerPrincName, DWORD dwAuthnLevel, DWORD dwImpLevel,
/// RPC_AUTH_IDENTITY_HANDLE pAuthInfo, DWORD dwCapabilities)`: accepted;
/// in-process calls are not authenticated.
#[unsafe(no_mangle)]
pub extern "system" fn CoSetProxyBlanket(
    proxy: GuestPtr<IUnknown>,
    _authn: u32,
    _authz: u32,
    _name: GuestPtr<u16>,
    _level: u32,
    _imp: u32,
    _identity: GuestPtr<u8>,
    _caps: u32,
) -> u32 {
    if proxy.is_null() {
        return hr::E_INVALIDARG;
    }
    code(proxy.query::<IClientSecurity>().and(OK))
}

/// `HRESULT CoCopyProxy(IUnknown *pProxy, IUnknown **ppCopy)`: an object
/// that is no proxy has no `IClientSecurity`: `E_NOINTERFACE`. A proxy of
/// minwine's has no settings of its own that a copy would keep apart.
#[unsafe(no_mangle)]
pub extern "system" fn CoCopyProxy(proxy: GuestPtr<IUnknown>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    if proxy.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    code(proxy.query::<IClientSecurity>().and_then(|security| check(security.ptr().copy_proxy(proxy, out))))
}
