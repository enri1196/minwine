//! The small functions of the COM library (P14, D1319): proxies' classes,
//! `HRESULT`s in a stream, class objects held back, the authentication
//! services.

use com::hr;
use guest_common::com::{Guid, IStream};
use guest_common::object::{OK, check, code};
use nt_types::abi::SoleAuthenticationService;

use crate::apt;
use crate::base::{List, path_with};
use crate::guid;
use crate::handle::Key;
use crate::imports::{self as k, RwLock};
use crate::memory::CoTaskBlock;
use crate::ptr::GuestPtr;

/// `HRESULT CoFileTimeNow(FILETIME *lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn CoFileTimeNow(out: GuestPtr<u64>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    let mut now = 0;
    k::GetSystemTimeAsFileTime(GuestPtr::of(&mut now));
    out.write(now);
    hr::S_OK
}

/// `HRESULT CoMarshalHresult(LPSTREAM pstm, HRESULT hresult)`
#[unsafe(no_mangle)]
pub extern "system" fn CoMarshalHresult(stream: GuestPtr<IStream>, mut value: u32) -> u32 {
    if stream.is_null() {
        return hr::E_INVALIDARG;
    }
    const LEN: u32 = size_of::<u32>() as u32;
    let mut written = 0;
    let value = GuestPtr::of(&mut value).cast();
    let answer = check(stream.base().write_bytes(value, LEN, GuestPtr::of(&mut written)));
    code(answer.and(if written == LEN { OK } else { Err(hr::STG_E_MEDIUMFULL) }))
}

/// `HRESULT CoUnmarshalHresult(LPSTREAM pstm, HRESULT *phresult)`: a stream
/// that ends before it still gives a value.
#[unsafe(no_mangle)]
pub extern "system" fn CoUnmarshalHresult(stream: GuestPtr<IStream>, out: GuestPtr<u32>) -> u32 {
    if stream.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    let (mut value, mut read) = (0u32, 0);
    let to = GuestPtr::of(&mut value).cast();
    let answer = check(stream.base().read_bytes(to, size_of::<u32>() as u32, GuestPtr::of(&mut read)));
    // A stream that ends too soon is no error (native run r2). That what it has
    // is the value's first bytes, and the others are 0, is inferred.
    code(answer.and_then(|_| {
        out.write(value);
        OK
    }))
}

/// `HRESULT CoSuspendClassObjects(void)`: no other process can activate a
/// class of this one, before and after. Without an apartment it succeeds too
/// (native run r2; for the other function that is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CoSuspendClassObjects() -> u32 {
    hr::S_OK
}

/// `HRESULT CoResumeClassObjects(void)`: as [`CoSuspendClassObjects`].
#[unsafe(no_mangle)]
pub extern "system" fn CoResumeClassObjects() -> u32 {
    hr::S_OK
}

/// `HRESULT CoQueryAuthenticationServices(DWORD *pcAuthSvc,
/// SOLE_AUTHENTICATION_SERVICE **asAuthSvc)`: NTLM alone, the service
/// minwine's proxies name (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CoQueryAuthenticationServices(
    count: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<SoleAuthenticationService>>,
) -> u32 {
    if count.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    const RPC_C_AUTHN_WINNT: u32 = 10;
    let size = size_of::<SoleAuthenticationService>() as u64;
    let Some(services) = CoTaskBlock::new(size) else { return hr::E_OUTOFMEMORY };
    let services = GuestPtr::new(services.into_raw());
    services.write(SoleAuthenticationService { authn: RPC_C_AUTHN_WINNT, ..Default::default() });
    count.write(1);
    out.write(services);
    hr::S_OK
}

// ------------------------------------------------------------ proxy classes

/// The class of an interface's proxies.
#[derive(Debug)]
struct ProxyClass {
    iid: Guid,
    class: Guid,
}

/// What `CoRegisterPSClsid` registered.
static REGISTERED: RwLock<List<ProxyClass>> = RwLock::new(List::new());

/// `HRESULT CoRegisterPSClsid(REFIID riid, REFCLSID rclsid)`: what
/// `CoGetPSClsid` answers in this process. Marshaling does not use it: it
/// has no proxies but its own (D320).
#[unsafe(no_mangle)]
pub extern "system" fn CoRegisterPSClsid(iid: GuestPtr<Guid>, class: GuestPtr<Guid>) -> u32 {
    if iid.is_null() || class.is_null() {
        return hr::E_INVALIDARG;
    }
    let new = ProxyClass { iid: iid.read(), class: class.read() };
    let mut all = REGISTERED.write();
    if let Some(there) = all.iter_mut().find(|p| p.iid == new.iid) {
        *there = new;
        return hr::S_OK;
    }
    if all.push(new).is_ok() { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

/// `PSOleInterfaces`, the proxies of COM's own interfaces.
const CLSID_PSOLEINTERFACES: Guid = com::guid::ole(0x0000_0320);

/// `PSDispatch`, `IDispatch`'s.
const CLSID_PSDISPATCH: Guid = com::guid::ole(0x0002_0420);

fn registered(iid: &Guid) -> Option<Guid> {
    let all = REGISTERED.read();
    all.iter().find(|p| p.iid == *iid).map(|p| p.class)
}

fn in_registry(iid: &Guid) -> Option<Guid> {
    let key = Key::class(path_with("Interface\\", iid, "\\ProxyStubClsid32"))?;
    guid::parsed(key.string(GuestPtr::null())?.ptr())
}

/// The class of an interface of COM's own, for the interfaces native run r1
/// asked for (D1403): `IClassFactory`, `IStream`, `IPersist`, `IDataObject`,
/// `IOleObject` and `IDispatch`. A registry of Windows' has it for them.
/// `IUnknown` and `IMarshal` have none.
fn own(iid: &Guid) -> Option<Guid> {
    let is = |n: &u32| com::guid::ole(*n) == *iid;
    if is(&0x0002_0400) {
        return Some(CLSID_PSDISPATCH);
    }
    [0x01, 0x0C, 0x10C, 0x10E, 0x112].iter().any(is).then_some(CLSID_PSOLEINTERFACES)
}

/// `HRESULT CoGetPSClsid(REFIID riid, CLSID *pClsid)`: registered in the
/// process, or `Interface\{...}\ProxyStubClsid32`; else
/// `REGDB_E_IIDNOTREG` and the null class. A thread without an apartment gets
/// `CO_E_NOTINITIALIZED` and nothing written (native run r1).
#[unsafe(no_mangle)]
pub extern "system" fn CoGetPSClsid(iid: GuestPtr<Guid>, out: GuestPtr<Guid>) -> u32 {
    if iid.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    let iid = iid.read();
    let class = registered(&iid).or_else(|| in_registry(&iid)).or_else(|| own(&iid));
    out.write(class.unwrap_or_default());
    if class.is_some() { hr::S_OK } else { hr::REGDB_E_IIDNOTREG }
}
