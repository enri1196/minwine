//! The endpoint's read-only IPropertyStore (D480 item 7, D490 item 3). It
//! reads the endpoint at each call.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{IPropertyStore, IUnknown};
use guest_common::field;
use nt_types::abi::{IPropertyStoreVtbl, PropVariant, PropertyKey};
use wasapi::device::Flow;
use wasapi::guid::{Guid, IID_IPROPERTYSTORE, IID_IUNKNOWN};
use wasapi::props::{self, Prop};
use wasapi::{format, hr};

use crate::base;
use crate::f;
use crate::imports::{CoTaskBlock, HeapBlock};
use crate::ptr::{self, GuestPtr};
use crate::table::Table;

nt_types::abi_struct! {
    // Before: `REFS` 8, `FLOW` 12, `GUID` 16 and `SIZE` 32.
    #[layout(size = 32, no_padding)]
    /// A store: a zeroed 32-byte process-heap block whose address the
    /// program holds as its IPropertyStore pointer. The program may hold
    /// it, so it is reached only through `GuestPtr` projections; `refs`
    /// changes only atomically, through its field's address.
    #[repr(C)]
    pub struct PropertyStore {
        pub vtbl: u64 = 0,
        pub refs: u32 = 8,
        /// The endpoint's `EDataFlow`.
        pub flow: u32 = 12,
        /// The endpoint's GUID.
        pub guid: Guid = 16,
    }
}

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// The reference count's address, for its atomic updates.
fn refs(o: GuestPtr<PropertyStore>) -> u64 {
    field!(o, PropertyStore.refs).addr()
}

/// A new store for endpoint `guid` of `flow`, into `out`.
pub fn create(flow: Flow, guid: &Guid, out: GuestPtr<GuestPtr<IPropertyStore>>) -> u32 {
    let Some(object) = HeapBlock::new_zeroed(size_of::<PropertyStore>() as u64) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = GuestPtr::<PropertyStore>::new(object.addr());
    field!(o, PropertyStore.vtbl).write(VTABLE.load(Ordering::Acquire));
    field!(o, PropertyStore.refs).write(1);
    field!(o, PropertyStore.flow).write(flow.edataflow());
    field!(o, PropertyStore.guid).write(*guid);
    out.write(base::counted(object));
    hr::S_OK
}

/// The endpoint store `o` reads: its flow and GUID.
fn endpoint(o: GuestPtr<PropertyStore>) -> (Flow, Guid) {
    let flow = Flow::from_direction(field!(o, PropertyStore.flow).read()).unwrap_or(Flow::Render);
    (flow, field!(o, PropertyStore.guid).read())
}

extern "system" fn query_interface(
    this: GuestPtr<PropertyStore>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    if iid.is_null() {
        out.write(GuestPtr::null());
        return hr::E_POINTER;
    }
    let g = iid.read();
    if g != IID_IUNKNOWN && g != IID_IPROPERTYSTORE {
        out.write(GuestPtr::null());
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    out.write(this.cast());
    hr::S_OK
}

extern "system" fn add_ref(this: GuestPtr<PropertyStore>) -> u32 {
    ptr::fetch_add_u32(refs(this), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<PropertyStore>) -> u32 {
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::free_object(this);
    }
    n
}

/// `HRESULT GetCount(DWORD *cProps)`.
extern "system" fn get_count(_this: GuestPtr<PropertyStore>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(props::count());
    hr::S_OK
}

/// `HRESULT GetAt(DWORD iProp, PROPERTYKEY *pkey)`.
extern "system" fn get_at(_this: GuestPtr<PropertyStore>, i: u32, out: GuestPtr<PropertyKey>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    match props::key_at(i) {
        Ok(k) => {
            out.write(k);
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `HRESULT GetValue(REFPROPERTYKEY key, PROPVARIANT *pv)`: a key the
/// store lacks is S_OK with VT_EMPTY; a string is a CoTaskMem block, which
/// PropVariantClear frees.
extern "system" fn get_value(
    this: GuestPtr<PropertyStore>,
    key: GuestPtr<PropertyKey>,
    pv: GuestPtr<PropVariant>,
) -> u32 {
    if key.is_null() || pv.is_null() {
        return hr::E_POINTER;
    }
    // VT_EMPTY first: all 24 bytes zero.
    pv.write(PropVariant::default());
    let k = key.read();
    let Some(prop) = props::lookup(&k) else { return hr::S_OK };
    match prop {
        Prop::FriendlyName => {
            let (flow, guid) = endpoint(this);
            let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
            let Some(i) = t.find(flow, &guid) else { return hr::S_OK };
            let Some(s) = CoTaskBlock::from_units(t.name(i)) else {
                return hr::E_OUTOFMEMORY;
            };
            field!(pv, PropVariant.vt).write(props::VT_LPWSTR);
            field!(pv, PropVariant.value).write(nt_types::narrow(s.into_raw()));
            hr::S_OK
        }
        // The mix format as a VT_BLOB (D490 item 3); PropVariantClear frees
        // the CoTaskMem block.
        Prop::DeviceFormat => {
            let (flow, guid) = endpoint(this);
            let Some(t) = Table::read() else { return hr::E_OUTOFMEMORY };
            let Some(i) = t.find(flow, &guid) else { return hr::S_OK };
            let dev = t.device_format(i);
            let blob = format::mix(dev.map_or(0, |d| d.channels)).extensible();
            let Some(p) = CoTaskBlock::from_bytes(&blob) else {
                return hr::E_OUTOFMEMORY;
            };
            field!(pv, PropVariant.vt).write(props::VT_BLOB);
            // `blob.cbSize`, the union's first ULONG: 4 bytes, as before.
            field!(pv, PropVariant.value).cast::<u32>().write(blob.len() as u32);
            field!(pv, PropVariant.data).write(nt_types::narrow(p.into_raw()));
            hr::S_OK
        }
    }
}

/// `HRESULT SetValue(REFPROPERTYKEY, REFPROPVARIANT)`: read-only (D516).
extern "system" fn set_value(
    _this: GuestPtr<PropertyStore>,
    _key: GuestPtr<PropertyKey>,
    _pv: GuestPtr<PropVariant>,
) -> u32 {
    props::SET_VALUE
}

/// `HRESULT Commit(void)`: nothing to write (D516).
extern "system" fn commit(_this: GuestPtr<PropertyStore>) -> u32 {
    props::COMMIT
}

pub fn init() -> bool {
    let v = base::vtable_of(IPropertyStoreVtbl {
        unknown: base::unknown(f!(query_interface), f!(add_ref), f!(release)),
        get_count: nt_types::narrow(f!(get_count)),
        get_at: nt_types::narrow(f!(get_at)),
        get_value: nt_types::narrow(f!(get_value)),
        set_value: nt_types::narrow(f!(set_value)),
        commit: nt_types::narrow(f!(commit)),
    });
    VTABLE.store(v, Ordering::Release);
    v != 0
}
