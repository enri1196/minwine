//! IMMDeviceCollection (D480 item 5): a snapshot of the endpoints an
//! EnumAudioEndpoints call admitted.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::field;
use nt_types::abi::{Guid as AbiGuid, IMMDeviceCollectionVtbl};
use wasapi::device::{self, Filter, Flow};
use wasapi::guid::{IID_IMMDEVICECOLLECTION, IID_IUNKNOWN};
use wasapi::hr;

use crate::base::{self, read_guid};
use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice, write_ptr, write_u32};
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
        pub guid: AbiGuid = 0,
        /// Its `EDataFlow`.
        pub flow: u32 = 16,
    }
}

static VTABLE: AtomicU64 = AtomicU64::new(0);

/// Collection `o`'s head.
fn at(o: u64) -> GuestPtr<Collection> {
    GuestPtr::new(o)
}

/// The reference count's address, for its atomic updates.
fn refs(o: u64) -> u64 {
    field!(at(o), Collection.refs).addr()
}

/// Collection `o`'s `count` entries.
fn entries(o: u64, count: u32) -> GuestSlice<Entry> {
    GuestSlice::new(field!(at(o), Collection.entries).cast(), count as usize)
}

/// A new collection of `t`'s endpoints that `filter` admits, into `out`.
pub fn create(t: &Table, filter: &Filter, out: u64) -> u32 {
    let admitted = || (0..t.count()).filter_map(|i| t.get(i)).filter(|e| filter.admits(e.flow, e.state));
    let n = admitted().count();
    let Some(object) = HeapBlock::new_zeroed((size_of::<Collection>() + size_of::<Entry>() * n) as u64) else {
        return hr::E_OUTOFMEMORY;
    };
    let o = at(object.addr());
    field!(o, Collection.vtbl).write(VTABLE.load(Ordering::Acquire));
    field!(o, Collection.refs).write(1);
    field!(o, Collection.count).write(n as u32);
    let list = entries(o.addr(), n as u32);
    for (k, e) in admitted().enumerate() {
        let entry = list.ptr().add(k);
        field!(entry, Entry.guid).write(AbiGuid::from_bytes(e.guid));
        field!(entry, Entry.flow).write(e.flow.edataflow());
    }
    write_ptr(out, base::counted(object));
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
    if g != IID_IUNKNOWN && g != IID_IMMDEVICECOLLECTION {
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

extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(refs(this), u32::MAX).wrapping_sub(1);
    if n == 0 {
        base::free_object(this);
    }
    n
}

/// `HRESULT GetCount(UINT *pcDevices)`.
extern "system" fn get_count(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_u32(out, field!(at(this), Collection.count).read());
    hr::S_OK
}

/// `HRESULT Item(UINT nDevice, IMMDevice **ppDevice)`.
extern "system" fn item(this: Ptr, n: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    write_ptr(out, 0);
    let count = field!(at(this), Collection.count).read();
    let k = match device::item(n, count) {
        Ok(k) => k,
        Err(h) => return h,
    };
    let entry = entries(this, count).ptr().add(k);
    let flow = Flow::from_direction(field!(entry, Entry.flow).read()).unwrap_or(Flow::Render);
    dev::create(flow, &field!(entry, Entry.guid).read().to_bytes(), out)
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
