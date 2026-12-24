//! IMMDeviceEnumerator (D480 item 4): enumeration, the defaults, GetDevice
//! and the notification registrations (D481).
//!
//! One enumerator per process (D507): Windows hands the same object to
//! every CoCreateInstance (native runs r1 and r2 `cocreate-*-second same`)
//! and keeps a reference of its own (`cocreate-*-release 1`). minwine's is
//! made on the first CreateInstance, holds the DLL's reference, is never
//! freed, and does not count for DllCanUnloadNow (run r2's `m9_mmdevice`:
//! `S_OK` while the program holds it); the DLL is pinned when it is made,
//! so CoFreeUnusedLibraries never unloads the code under it.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use nt_types::abi::IMMDeviceEnumeratorVtbl;
use wasapi::device;
use wasapi::guid::{Guid, IID_IMARSHAL, IID_IMMDEVICEENUMERATOR, IID_IUNKNOWN};
use wasapi::hr;
use wasapi::id;

use crate::base::{self, read_guid};
use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, write_ptr};
use crate::table::Table;
use crate::{collection, dev, f, notify};

nt_types::abi_struct! {
    // Before: `REFS` 8, `FTM` 16 and `SIZE` 24.
    #[layout(size = 24, no_padding)]
    /// The enumerator: a zeroed 24-byte process-heap block whose address
    /// the program holds as its IMMDeviceEnumerator pointer. The program
    /// may hold it, so it is reached only through `GuestPtr` projections;
    /// `refs` changes only atomically, through its field's address.
    #[repr(C)]
    pub struct Enumerator {
        pub vtbl: u64 = 0,
        pub refs: u32 = 8,
        /// Never written (zero).
        pub _reserved: u32 = 12,
        /// The aggregated free-threaded marshaler's inner IUnknown.
        pub ftm: u64 = 16,
    }
}

/// Enumerator `o`'s fields.
fn at(o: u64) -> GuestPtr<Enumerator> {
    GuestPtr::new(o)
}

/// The reference count's address, for its atomic updates.
fn refs(o: u64) -> u64 {
    field!(at(o), Enumerator.refs).addr()
}

static VTABLE: AtomicU64 = AtomicU64::new(0);
/// The process's enumerator, 0 until the first CreateInstance (D507).
static THE: AtomicU64 = AtomicU64::new(0);

/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;

/// A new enumerator object holding the DLL's reference.
fn make() -> Option<HeapBlock> {
    let object = HeapBlock::new_zeroed(size_of::<Enumerator>() as u64)?;
    let o = at(object.addr());
    field!(o, Enumerator.vtbl).write(VTABLE.load(Ordering::Acquire));
    field!(o, Enumerator.refs).write(1);
    let inner = base::ftm(o.addr());
    if inner == 0 {
        return None;
    }
    field!(o, Enumerator.ftm).write(inner);
    Some(object)
}

/// The process's enumerator answering `iid` into `out` (`*out` is already
/// NULL), made on the first call (D507).
pub fn create(iid: &Guid, out: u64) -> u32 {
    if *iid != IID_IUNKNOWN && *iid != IID_IMMDEVICEENUMERATOR {
        return hr::E_NOINTERFACE;
    }
    let mut o = THE.load(Ordering::Acquire);
    if o == 0 {
        let Some(made) = make() else {
            return hr::E_OUTOFMEMORY;
        };
        let n = made.addr();
        match THE.compare_exchange(0, n, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => {
                // The process's, never freed (D507).
                o = made.into_raw();
                // Unpinned, the DLL could be unloaded under the program's
                // reference once DllCanUnloadNow answers S_OK.
                let mut module = 0u64;
                k::GetModuleHandleExW(PIN_FROM_ADDRESS, f!(query_interface), ptr::addr_of(&mut module));
            }
            Err(won) => {
                // Another thread made it first.
                base::release(field!(at(n), Enumerator.ftm).read());
                drop(made);
                o = won;
            }
        }
    }
    add_ref(nt_types::narrow(o));
    write_ptr(out, o);
    hr::S_OK
}

extern "system" fn query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    if iid == 0 {
        write_ptr(out, 0);
        return hr::E_POINTER;
    }
    let g = read_guid(iid);
    if g == IID_IMARSHAL {
        return base::ftm_marshal(field!(at(this), Enumerator.ftm).read(), iid, out);
    }
    if g != IID_IUNKNOWN && g != IID_IMMDEVICEENUMERATOR {
        write_ptr(out, 0);
        return hr::E_NOINTERFACE;
    }
    add_ref(nt_types::narrow(this));
    write_ptr(out, this);
    hr::S_OK
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(refs(this), 1).wrapping_add(1)
}

/// Does the program hold the process's enumerator: a reference beyond the
/// DLL's own (DllCanUnloadNow, D516)?
pub fn held() -> bool {
    let o = THE.load(Ordering::Acquire);
    o != 0 && ptr::load_u32(refs(o)) > 1
}

/// The DLL keeps its own reference: the object is never freed (D507).
extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1)
}

/// `HRESULT EnumAudioEndpoints(EDataFlow, DWORD dwStateMask,
/// IMMDeviceCollection **)`.
extern "system" fn enum_audio_endpoints(_this: Ptr, flow: u32, mask: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    let filter = match device::enum_args(flow, mask) {
        Ok(f) => f,
        Err(h) => return h,
    };
    let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
    collection::create(&t, &filter, out)
}

/// `HRESULT GetDefaultAudioEndpoint(EDataFlow, ERole, IMMDevice **)`.
extern "system" fn get_default_audio_endpoint(_this: Ptr, flow: u32, role: u32, out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    // A role out of range leaves `*out` untouched (D507).
    if let Err(h) = device::default_role(role) {
        return h;
    }
    write_ptr(out, 0);
    let flow = match device::default_args(flow, role) {
        Ok(f) => f,
        Err(h) => return h,
    };
    let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
    match t.default(flow) {
        Some(e) => dev::create(e.flow, &e.guid, out),
        None => hr::E_NOTFOUND,
    }
}

/// `HRESULT GetDevice(LPCWSTR pwstrId, IMMDevice **)`.
extern "system" fn get_device(_this: Ptr, id_text: Ptr, out: Ptr) -> u32 {
    let id_text = nt_types::wide(id_text);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    if id_text == 0 {
        return hr::E_POINTER;
    }
    // A malformed ID is E_INVALIDARG, an unknown one E_NOTFOUND (D507).
    let text = GuestPtr::<u16>::new(id_text);
    let (flow, guid) = match id::parse_for_get_device(|i| text.add(i).read()) {
        Ok(p) => p,
        Err(h) => return h,
    };
    let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
    match t.find(flow, &guid) {
        Some(_) => dev::create(flow, &guid, out),
        None => hr::E_NOTFOUND,
    }
}

/// `HRESULT RegisterEndpointNotificationCallback(IMMNotificationClient *)`.
extern "system" fn register(_this: Ptr, client: Ptr) -> u32 {
    let client = nt_types::wide(client);
    notify::register(client)
}

/// `HRESULT UnregisterEndpointNotificationCallback(IMMNotificationClient *)`.
extern "system" fn unregister(_this: Ptr, client: Ptr) -> u32 {
    let client = nt_types::wide(client);
    notify::unregister(client)
}

pub fn init() -> bool {
    let v = base::vtable_of(IMMDeviceEnumeratorVtbl {
        unknown: base::unknown(f!(query_interface), f!(add_ref), f!(release)),
        enum_audio_endpoints: nt_types::narrow(f!(enum_audio_endpoints)),
        get_default_audio_endpoint: nt_types::narrow(f!(get_default_audio_endpoint)),
        get_device: nt_types::narrow(f!(get_device)),
        register_endpoint_notification_callback: nt_types::narrow(f!(register)),
        unregister_endpoint_notification_callback: nt_types::narrow(f!(unregister)),
    });
    VTABLE.store(v, Ordering::Release);
    v != 0
}
