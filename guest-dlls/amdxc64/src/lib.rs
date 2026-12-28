//! Our amdxc64.dll (M11, D857): the extension entry point of AMD's D3D12
//! user-mode driver, `AmdExtD3DCreateInterface`, as AMD GPU Services 6.1
//! finds it. AGS asks D3DKMT for the adapter's D3D12 user-mode driver
//! (`KMTQAITYPE_UMDRIVERNAME`, which gdi32 answers with this DLL's path for
//! an AMD card), loads it, and asks it for its extension interfaces; when it
//! has none, AGS creates the device with `D3D12CreateDevice` and reports no
//! extension (docs/m11-evidence/target-ags/ags-dx12-createdevice.txt).
//!
//! Two extension interfaces are answered (D1021):
//! - `IAmdExtFfxApi`, the FidelityFX API's driver provider override: its
//!   one method goes to `UpdateFfxApiProvider` of AMD's FSR 4 provider,
//!   `System32\amdxcffx64.dll`, which the user installs (D1022). Without
//!   that file the interface is `E_NOINTERFACE`.
//! - `IAmdExtAntiLagApi`, asked of the D3D12 device passed as `pOuter`
//!   (vkd3d-proton has it).
//!
//! Every other interface id is answered `E_NOINTERFACE` with a NULL object,
//! and logged once through minwine's log (D66). The function's signature is
//! AMD's public header's (`AmdExtD3D.h`, GPUOpen-Tools/common_src_amddxext,
//! MIT); `IAmdExtFfxApi`'s is the FidelityFX API loader's (MIT,
//! `ffx_provider.cpp`, read for behaviour only). The statuses for a NULL
//! `riid` or `ppvObject` are COM's conventions (inferred: no native AMD run).
//!
//! The DLL is in `System32` only on a host with an AMD card (D848, D857),
//! and so is the provider (D1022).

#![no_std]
#![allow(non_snake_case)]

use guest_common::atomic::Atomic;
use guest_common::com::{Guid, IUnknown};
use guest_common::log::Once;
use guest_common::object::IID_IUNKNOWN;
use guest_common::ptr::{self, FnPtr, GuestFn, GuestPtr, Heads, VTable, start_of};
use guest_common::sync::SpinLock;
use nt_types::abi::{AnsiString, BuffPtr, KuserSharedData, UnicodeString};

use guest_common::handle::HModule;

mod imports;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;
const E_INVALIDARG: u32 = 0x8007_0057;
const S_OK: u32 = 0;

/// `IID_IAmdExtFfxApi`, `{b58d6601-7401-4234-8180-6febfc0e484c}` (D1021).
const IID_FFX_API: Guid =
    [0x01, 0x66, 0x8D, 0xB5, 0x01, 0x74, 0x34, 0x42, 0x81, 0x80, 0x6F, 0xEB, 0xFC, 0x0E, 0x48, 0x4C];
/// `IID_IAmdExtAntiLagApi`, `{44085fbe-e839-40c5-bf38-0ebc5ab4d0a6}`
/// (D1021; inferred, as every AMD id but `IAmdExtFfxApi`'s).
const IID_ANTI_LAG: Guid =
    [0xBE, 0x5F, 0x08, 0x44, 0x39, 0xE8, 0xC5, 0x40, 0xBF, 0x38, 0x0E, 0xBC, 0x5A, 0xB4, 0xD0, 0xA6];

/// The provider's file in System32 (D1022).
const PROVIDER: &str = "\\System32\\amdxcffx64.dll";
/// Its export behind `IAmdExtFfxApi::UpdateFfxApiProvider`.
const PROVIDER_EXPORT: &[u8] = b"UpdateFfxApiProvider\0";

/// The provider's `UpdateFfxApiProvider(void *pData, UINT dataSizeInBytes)`.
type UpdateFfxApiProvider = extern "system" fn(GuestPtr<u8>, u32) -> u32;

/// The address of the provider's function.
type Provider = FnPtr<UpdateFfxApiProvider>;

/// The provider's function, NULL until it is found. An absent provider is looked
/// for again at the next call: the file may be put in place while the process
/// runs.
static PROVIDER_FN: Atomic<Provider> = Atomic::zero();

/// The once-per-process lines: 1 the provider found, 2 not found.
static NOTED: Once = Once::new();

/// `IAmdExtFfxApi`.
#[repr(C)]
struct FfxApi {
    vtable: Heads<&'static VTable<4>>,
}

/// The one object of the process. It is static, so its reference count is not
/// kept (AddRef and Release answer 1).
static FFX_API: FfxApi = FfxApi { vtable: Heads::new(&FFX_METHODS) };
static FFX_METHODS: VTable<4> = VTable([
    ffx_query_interface as *const (),
    ffx_add_ref as *const (),
    ffx_release as *const (),
    ffx_update_provider as *const (),
]);

/// The interface ids already logged.
static ASKED: SpinLock<([Guid; 16], usize)> = SpinLock::new(([[0; 16]; 16], 0));

/// `iid` in the registry form, `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
fn guid_text(iid: &Guid) -> [u8; 38] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    // Data1, Data2 and Data3 are little-endian; Data4 is bytes in order.
    let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    let mut t = [b'-'; 38];
    t[0] = b'{';
    t[37] = b'}';
    let mut at = 1;
    for (i, &b) in order.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            at += 1;
        }
        t[at] = HEX[usize::from(iid[b] >> 4)];
        t[at + 1] = HEX[usize::from(iid[b] & 15)];
        at += 2;
    }
    t
}

/// Log an interface id, the first time it is asked for.
fn log_asked(iid: &Guid) {
    let mut seen = ASKED.lock();
    let (ids, n) = &mut *seen;
    if ids[..*n].contains(iid) || *n == ids.len() {
        return;
    }
    ids[*n] = *iid;
    *n += 1;
    drop(seen);
    guest_common::log::log(&[
        b"amdxc64: AmdExtD3DCreateInterface(",
        &guid_text(iid),
        b") has no such extension: E_NOINTERFACE (D857)",
    ]);
}

/// The provider's `UpdateFfxApiProvider`, loading `amdxcffx64.dll` from
/// System32 the first time it is there (kept loaded); `None` when it is not
/// there or lacks the export. Two threads may both load it at first: the
/// loader counts the references, and the DLL stays loaded either way.
fn provider() -> Option<GuestFn<UpdateFfxApiProvider>> {
    if let Some(f) = PROVIDER_FN.load().get() {
        return Some(f);
    }
    let Some(f) = load_provider() else {
        NOTED.log(
            2,
            &[b"amdxc64: IAmdExtFfxApi: no System32\\amdxcffx64.dll (minwine fsr4 install, D1022): E_NOINTERFACE"],
        );
        return None;
    };
    PROVIDER_FN.store(f);
    NOTED.log(1, &[b"amdxc64: IAmdExtFfxApi forwards to AMD's provider System32\\amdxcffx64.dll (D1021)"]);
    f.get()
}

/// `LdrLoadDll` of `<NtSystemRoot>\System32\amdxcffx64.dll` and its
/// `UpdateFfxApiProvider`.
fn load_provider() -> Option<Provider> {
    let root = guest_common::field!(ptr::kuser_shared_data(), KuserSharedData.nt_system_root).read();
    let mut path = [0u16; 300];
    let mut n = 0;
    for u in root.iter().copied().take_while(|&u| u != 0).chain(PROVIDER.encode_utf16()) {
        *path.get_mut(n)? = u;
        n += 1;
    }
    let mut name = UnicodeString::terminated(BuffPtr::new(start_of(&path).addr()), n);
    let mut module = HModule::NULL;
    let status =
        imports::LdrLoadDll(GuestPtr::null(), GuestPtr::null(), GuestPtr::of(&mut name), GuestPtr::of(&mut module));
    if status != 0 || module.is_null() {
        return None;
    }
    let len = PROVIDER_EXPORT.len() as u16 - 1;
    let buffer = BuffPtr::new(start_of(PROVIDER_EXPORT).addr());
    let mut export = AnsiString { length: len, maximum_length: len + 1, buffer };
    let mut f = FnPtr::null();
    let status = imports::LdrGetProcedureAddress(module, GuestPtr::of(&mut export), 0, GuestPtr::of(&mut f));
    (status == 0 && !f.is_null()).then_some(f)
}

/// `IAmdExtFfxApi::QueryInterface`: itself for `IUnknown` and
/// `IAmdExtFfxApi`, `E_NOINTERFACE` for any other id (COM's rules).
extern "system" fn ffx_query_interface(
    this: GuestPtr<IUnknown>,
    riid: GuestPtr<Guid>,
    object: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if object.is_null() {
        return E_POINTER;
    }
    object.write(GuestPtr::null());
    if riid.is_null() {
        return E_INVALIDARG;
    }
    let iid = riid.read();
    if iid == IID_IUNKNOWN || iid == IID_FFX_API {
        object.write(this);
        return S_OK;
    }
    E_NOINTERFACE
}

extern "system" fn ffx_add_ref(_this: GuestPtr<IUnknown>) -> u32 {
    1
}

extern "system" fn ffx_release(_this: GuestPtr<IUnknown>) -> u32 {
    1
}

/// `HRESULT IAmdExtFfxApi::UpdateFfxApiProvider(void *pData, UINT
/// dataSizeInBytes)`: the provider's export of that name, as it answers.
/// The provider was found before the object was handed out.
extern "system" fn ffx_update_provider(_this: GuestPtr<IUnknown>, data: GuestPtr<u8>, size: u32) -> u32 {
    match provider() {
        Some(f) => f.call((data, size)),
        None => E_NOINTERFACE,
    }
}

/// `HRESULT AmdExtD3DCreateInterface(IUnknown *pOuter, REFIID riid, void
/// **ppvObject)` (D857, D1021):
/// - `IAmdExtFfxApi`: minwine's object over AMD's FSR 4 provider, when
///   `System32\amdxcffx64.dll` is there; `E_NOINTERFACE` otherwise.
/// - `IAmdExtAntiLagApi`: `pOuter`'s `QueryInterface` for it, as it
///   answers; `E_NOINTERFACE` without a `pOuter`.
/// - Any other id: `E_NOINTERFACE`, logged once.
///
/// A NULL `ppvObject` is `E_POINTER`, a NULL `riid` `E_INVALIDARG`; each
/// failure leaves `*ppvObject` NULL.
#[unsafe(no_mangle)]
pub extern "system" fn AmdExtD3DCreateInterface(
    outer: GuestPtr<IUnknown>,
    riid: GuestPtr<Guid>,
    object: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if object.is_null() {
        return E_POINTER;
    }
    object.write(GuestPtr::null());
    if riid.is_null() {
        return E_INVALIDARG;
    }
    let mut iid = riid.read();
    match iid {
        IID_FFX_API => {
            if provider().is_none() {
                return E_NOINTERFACE;
            }
            object.write(GuestPtr::new(core::ptr::from_ref(&FFX_API) as u64));
            S_OK
        }
        IID_ANTI_LAG if outer.is_null() => E_NOINTERFACE,
        // The id that was looked at, not the program's once more.
        IID_ANTI_LAG => outer.query_interface(GuestPtr::of(&mut iid), object),
        _ => {
            log_asked(&iid);
            E_NOINTERFACE
        }
    }
}
