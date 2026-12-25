//! IMMDeviceCollection (D480 item 5): a snapshot of the endpoints an
//! EnumAudioEndpoints call admitted.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{IMMDevice, IMMDeviceCollection, IUnknown};
use guest_common::field;
use nt_types::abi::IMMDeviceCollectionVtbl;
use wasapi::device::{self, Filter, Flow};
use wasapi::guid::{Guid, IID_IMMDEVICECOLLECTION, IID_IUNKNOWN};
use wasapi::hr;

use crate::base;
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::table::Table;
use crate::{dev, f};

nt_types::abi_struct! {
    // Before: `REFS` 8, `COUNT` 12, `ENTRIES` 16.
    #[layout(size = 16, no_padding)]
    /// A collection's head: a zeroed process-heap block of 16 bytes plus
    /// one [`Entry`] per endpoint, whose address the program holds as its
    /// IMMDeviceCollection pointer. The program may hold it, so it is
    /// reached only through `GuestPtr` projections; `refs` changes only
    /// atomically, through its field's address.
    #[repr(C)]
    pub struct Collection {
        pub vtbl: u64 = 0,
        pub refs: u32 = 8,
        /// The entries that follow.
        pub count: u32 = 12,
        /// `count` entries.
        pub entries: [Entry; 0] = 16,
    }
}

nt_types::abi_struct! {
    // Before: `ENTRY` 20, the flow at 16.
    #[layout(size = 20, no_padding)]
    /// One endpoint of the snapshot.
    #[repr(C)]
    pub struct Entry {
        pub guid: Guid = 0,
        /// Its `EDataFlow`.
        pub flow: u32 = 16,
    }
}

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// The reference count's address, for its atomic updates.
fn refs(o: GuestPtr<Collection>) -> u64 {
    field!(o, Collection.refs).addr()
}

/// Collection `o`'s `count` entries.
fn entries(o: GuestPtr<Collection>, count: u32) -> GuestSlice<Entry> {
    GuestSlice::new(field!(o, Collection.entries).cast(), count as usize)
}

/// A new collection of `t`'s endpoints that `filter` admits, into `out`.
pub fn create(t: &Table, filter: &Filter, out: GuestPtr<GuestPtr<IMMDeviceCollection>>) -> u32 {
    let admitted = || (0..t.count()).filter_map(|i| t.get(i)).filter(|e| filter.admits(e.flow, e.state));
    let n = admitted().count();
    let Some(object) = HeapBlock::new_zeroed((size_of::<Collection>() + size_of::<Entry>() * n) as u64) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = GuestPtr::<Collection>::new(object.addr());
    field!(o, Collection.vtbl).write(VTABLE.load(Ordering::Acquire));
    field!(o, Collection.refs).write(1);
    field!(o, Collection.count).write(n as u32);
    let list = entries(o, n as u32);
    for (k, e) in admitted().enumerate() {
        let entry = list.ptr().add(k);
        field!(entry, Entry.guid).write(e.guid);
        field!(entry, Entry.flow).write(e.flow.edataflow());
    }
    out.write(base::counted(object));
    hr::S_OK
}

extern "system" fn query_interface(
    this: GuestPtr<Collection>,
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
    if g != IID_IUNKNOWN && g != IID_IMMDEVICECOLLECTION {
        out.write(GuestPtr::null());
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    out.write(this.cast());
    hr::S_OK
}

extern "system" fn add_ref(this: GuestPtr<Collection>) -> u32 {
    ptr::fetch_add_u32(refs(this), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<Collection>) -> u32 {
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::free_object(this);
    }
    n
}

/// `HRESULT GetCount(UINT *pcDevices)`.
extern "system" fn get_count(this: GuestPtr<Collection>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(field!(this, Collection.count).read());
    hr::S_OK
}

/// `HRESULT Item(UINT nDevice, IMMDevice **ppDevice)`.
extern "system" fn item(this: GuestPtr<Collection>, n: u32, out: GuestPtr<GuestPtr<IMMDevice>>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    let count = field!(this, Collection.count).read();
    let k = match device::item(n, count) {
        Ok(k) => k,
        Err(h) => return h,
    };
    let entry = entries(this, count).ptr().add(k);
    let flow = Flow::from_direction(field!(entry, Entry.flow).read()).unwrap_or(Flow::Render);
    dev::create(flow, &field!(entry, Entry.guid).read(), out)
}

pub fn init() -> bool {
    let v = base::vtable_of(IMMDeviceCollectionVtbl {
        unknown: base::unknown(f!(query_interface), f!(add_ref), f!(release)),
        get_count: nt_types::narrow(f!(get_count)),
        item: nt_types::narrow(f!(item)),
    });
    VTABLE.store(v, Ordering::Release);
    v != 0
}
