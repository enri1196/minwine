//! The small functions of the COM library (P14, D1319): proxies' classes,
//! `HRESULT`s in a stream, class objects held back, the authentication
//! services.

use core::sync::atomic::{AtomicU64, Ordering};

use com::guid::IID_ICLIENTSECURITY;
use com::hr;
use guest_common::invoke;
use guest_common::object::{OK, code, query};
use nt_types::abi::{IClientSecurityVtbl, ISequentialStreamVtbl, SoleAuthenticationService};
use nt_types::{Ptr, wide};

use crate::activate::{HKCR, reg_string};
use crate::apt;
use crate::base::{Wide, lock, read_guid, units, write_guid};
use crate::imports as k;
use crate::memory::CoTaskBlock;
use crate::ptr::{GuestPtr, addr_of, write_ptr, write_u32, write_u64};

/// `HRESULT CoFileTimeNow(FILETIME *lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn CoFileTimeNow(out: Ptr) -> u32 {
    let out = wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let mut t = 0u64;
    k::GetSystemTimeAsFileTime(addr_of(&mut t));
    write_u64(out, t);
    hr::S_OK
}

/// `HRESULT CoMarshalHresult(LPSTREAM pstm, HRESULT hresult)`
#[unsafe(no_mangle)]
pub extern "system" fn CoMarshalHresult(stream: Ptr, value: u32) -> u32 {
    let stream = wide(stream);
    if stream == 0 {
        return hr::E_INVALIDARG;
    }
    let (mut value, mut n) = (value, 0u32);
    code(
        invoke!(stream, ISequentialStreamVtbl.write(addr_of(&mut value), 4u32, addr_of(&mut n)))
            .and_then(|_| if n == 4 { OK } else { Err(hr::STG_E_MEDIUMFULL) }),
    )
}

/// `HRESULT CoUnmarshalHresult(LPSTREAM pstm, HRESULT *phresult)`: a stream
/// that ends before it still gives a value.
#[unsafe(no_mangle)]
pub extern "system" fn CoUnmarshalHresult(stream: Ptr, out: Ptr) -> u32 {
    let (stream, out) = (wide(stream), wide(out));
    if stream == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let (mut value, mut n) = (0u32, 0u32);
    // A stream that ends too soon is no error (native run r2). That what it has
    // is the value's first bytes, and the others are 0, is inferred.
    code(invoke!(stream, ISequentialStreamVtbl.read(addr_of(&mut value), 4u32, addr_of(&mut n))).and_then(|_| {
        write_u32(out, value);
        OK
    }))
}

/// `HRESULT CoCopyProxy(IUnknown *pProxy, IUnknown **ppCopy)`: an object
/// that is no proxy has no `IClientSecurity`: `E_NOINTERFACE`. A proxy of
/// minwine's has no settings of its own that a copy would keep apart.
#[unsafe(no_mangle)]
pub extern "system" fn CoCopyProxy(proxy: Ptr, out: Ptr) -> u32 {
    let (proxy, out) = (wide(proxy), wide(out));
    if proxy == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    code(query(proxy, &IID_ICLIENTSECURITY).and_then(|s| invoke!(s.addr(), IClientSecurityVtbl.copy_proxy(proxy, out))))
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
pub extern "system" fn CoQueryAuthenticationServices(count: Ptr, out: Ptr) -> u32 {
    let (count, out) = (wide(count), wide(out));
    if count == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    const RPC_C_AUTHN_WINNT: u32 = 10;
    let Some(b) = CoTaskBlock::new(size_of::<SoleAuthenticationService>() as u64) else { return hr::E_OUTOFMEMORY };
    let one = SoleAuthenticationService { authn: RPC_C_AUTHN_WINNT, ..Default::default() };
    GuestPtr::<SoleAuthenticationService>::new(b.addr()).write(one);
    write_u32(count, 1);
    write_ptr(out, b.into_raw());
    hr::S_OK
}

// ------------------------------------------------------------ proxy classes

/// The classes of `CoRegisterPSClsid`: an interface and a class, each in
/// two halves.
static PROXIES: [[AtomicU64; 4]; 128] = [const { [const { AtomicU64::new(0) }; 4] }; 128];

fn halves(g: &[u8; 16]) -> [u64; 2] {
    let g = u128::from_le_bytes(*g);
    [g as u64, (g >> 64) as u64]
}

/// `HRESULT CoRegisterPSClsid(REFIID riid, REFCLSID rclsid)`: what
/// `CoGetPSClsid` answers in this process. Marshaling does not use it: it
/// has no proxies but its own (D320).
#[unsafe(no_mangle)]
pub extern "system" fn CoRegisterPSClsid(iid: Ptr, clsid: Ptr) -> u32 {
    let (iid, clsid) = (wide(iid), wide(clsid));
    if iid == 0 || clsid == 0 {
        return hr::E_INVALIDARG;
    }
    let ([a, b], [c, d]) = (halves(&read_guid(iid)), halves(&read_guid(clsid)));
    let _g = lock();
    let of = |x: u64, y: u64| {
        PROXIES.iter().find(|p| p[0].load(Ordering::Acquire) == x && p[1].load(Ordering::Acquire) == y)
    };
    let Some(place) = of(a, b).or_else(|| of(0, 0)) else { return hr::E_OUTOFMEMORY };
    for (to, v) in place.iter().zip([a, b, c, d]) {
        to.store(v, Ordering::Release);
    }
    hr::S_OK
}

/// `PSOleInterfaces`, the proxies of COM's own interfaces.
const CLSID_PSOLEINTERFACES: [u8; 16] = com::guid::ole(0x0000_0320);

/// `PSDispatch`, `IDispatch`'s.
const CLSID_PSDISPATCH: [u8; 16] = com::guid::ole(0x0002_0420);

/// The class of an interface of COM's own, for the interfaces native run r1
/// asked for (D1403): `IClassFactory`, `IStream`, `IPersist`, `IDataObject`,
/// `IOleObject` and `IDispatch`. A registry of Windows' has it for them.
/// `IUnknown` and `IMarshal` have none.
fn own_proxies(iid: &[u8; 16]) -> Option<[u8; 16]> {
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
pub extern "system" fn CoGetPSClsid(iid: Ptr, out: Ptr) -> u32 {
    let (iid, out) = (wide(iid), wide(out));
    if iid == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    let g = read_guid(iid);
    let [a, b] = halves(&g);
    let here = {
        let _g = lock();
        PROXIES
            .iter()
            .map(|p| [0, 1, 2, 3].map(|i: usize| p[i].load(Ordering::Acquire)))
            .find(|p| p[..2] == [a, b] && p[..2] != [0, 0])
    };
    let found = match here {
        Some([_, _, c, d]) => Some((u128::from(c) | u128::from(d) << 64).to_le_bytes()),
        None => registered(&g).or_else(|| own_proxies(&g)),
    };
    match found {
        Some(c) => {
            write_guid(out, &c);
            hr::S_OK
        }
        None => {
            write_guid(out, &[0; 16]);
            hr::REGDB_E_IIDNOTREG
        }
    }
}

fn registered(iid: &[u8; 16]) -> Option<[u8; 16]> {
    const KEY_READ: u32 = 0x2_0019;
    let id = com::guid::format(iid);
    let path = "Interface\\".encode_utf16().chain(id[..38].iter().copied()).chain("\\ProxyStubClsid32".encode_utf16());
    let path = Wide::of(path)?;
    let mut key = 0u64;
    if k::RegOpenKeyExW(HKCR, path.addr(), 0, KEY_READ, addr_of(&mut key)) != 0 {
        return None;
    }
    let text = reg_string(key, 0);
    k::RegCloseKey(key);
    let text = text?;
    let mut all = units(text.addr());
    let mut buf = [0u16; 39];
    for (to, from) in buf.iter_mut().zip(&mut all) {
        *to = from;
    }
    let mut g = [0u8; 16];
    com::guid::parse_braced(|i| buf.get(i).copied().unwrap_or(0), &mut g).then_some(g)
}
