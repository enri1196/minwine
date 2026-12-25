//! IMFAttributes (MFCreateAttributes) and IMFMediaType (MFCreateMediaType)
//! over one object layout: the vtable, the reference count and the store
//! behind its lock (which its thread may take again, as LockStore requires).

use core::sync::atomic::{AtomicU64, Ordering};

use mfcore::ids::{
    IID_IMFATTRIBUTES, IID_IMFAUDIOMEDIATYPE, IID_IMFMEDIATYPE, IID_IUNKNOWN, MF_MT_ALL_SAMPLES_INDEPENDENT,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_CHANNEL_MASK, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE,
    MF_MT_SUBTYPE, MF_MT_USER_DATA, MFMEDIATYPE_AUDIO,
};
use mfcore::{Guid, equal, hr, match_type};

use crate::com::{self, Pv};
use crate::f;
use crate::imports::{GuestMutex, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::store::Owned;
use guest_common::{field, locked_field};
use nt_types::{Ptr, narrow, wide};

/// What an object's lock protects: its attributes.
#[repr(C)]
pub struct Items {
    /// The [`Store`] box (`ptr::store_new`), reached with `ptr::store`.
    pub store: u64,
}

/// An attribute store or media type, or the start of a sample: a zeroed
/// process-heap block the program holds. `vtbl` is set before the program
/// has it, `refs` changes atomically, and `items` needs its lock (D1331).
#[repr(C)]
pub struct Obj {
    pub vtbl: u64,
    pub refs: u32,
    pub _pad: u32,
    pub items: GuestMutex<Items>,
}

/// The program can see the block's size (D688 rule 3).
const _: () = assert!(size_of::<Obj>() == 64);

static ATTRS_VTBL: AtomicU64 = AtomicU64::new(0);
static TYPE_VTBL: AtomicU64 = AtomicU64::new(0);

/// IMFAttributes' 33 methods after IUnknown's (IUnknown's first).
pub(crate) fn attribute_methods() -> [u64; 33] {
    [
        f!(query_interface),
        f!(add_ref),
        f!(release),
        f!(get_item),
        f!(get_item_type),
        f!(compare_item),
        f!(compare),
        f!(get_u32),
        f!(get_u64),
        f!(get_double),
        f!(get_guid),
        f!(get_string_length),
        f!(get_string),
        f!(get_allocated_string),
        f!(get_blob_size),
        f!(get_blob),
        f!(get_allocated_blob),
        f!(get_unknown),
        f!(set_item),
        f!(delete_item),
        f!(delete_all_items),
        f!(set_u32),
        f!(set_u64),
        f!(set_double),
        f!(set_guid),
        f!(set_string),
        f!(set_blob),
        f!(set_unknown),
        f!(lock_store),
        f!(unlock_store),
        f!(get_count),
        f!(get_item_by_index),
        f!(copy_all_items),
    ]
}

pub fn init() -> bool {
    let a = attribute_methods();
    let mut t = [0u64; 39];
    t[..33].copy_from_slice(&a);
    t[33..].copy_from_slice(&[
        f!(get_major_type),
        f!(is_compressed),
        f!(is_equal),
        f!(get_representation),
        f!(free_representation),
        f!(get_audio_format),
    ]);
    ATTRS_VTBL.store(com::vtable(&a), Ordering::Release);
    TYPE_VTBL.store(com::vtable(&t), Ordering::Release);
    ATTRS_VTBL.load(Ordering::Acquire) != 0 && TYPE_VTBL.load(Ordering::Acquire) != 0
}

/// A new object, one reference; `None` without memory.
fn create(media_type: bool) -> Option<GuestPtr<Obj>> {
    let v = if media_type { &TYPE_VTBL } else { &ATTRS_VTBL };
    let extra = if media_type { WAVE_FORMAT_BYTES } else { 0 };
    create_sized(v.load(Ordering::Acquire), size_of::<Obj>() as u64 + extra)
}

/// A media type's room after its [`Obj`] for the WAVEFORMATEXTENSIBLE
/// that `IMFAudioMediaType::GetAudioFormat` hands out (D1006).
const WAVE_FORMAT_BYTES: u64 = 40;

/// `const WAVEFORMATEX *IMFAudioMediaType::GetAudioFormat()`: the type's
/// audio attributes as a WAVEFORMATEX (PCM, IEEE float or extensible),
/// kept in the type until the next call; NULL for a type that is not audio.
extern "system" fn get_audio_format(this: GuestPtr<Obj>) -> GuestPtr<WaveFormat> {
    let o = this.addr();
    let get_guid_m = com::method(o, 10);
    let get_u32_m = com::method(o, 7);
    let guid_attr = |key: Guid| {
        let (mut k_, mut v) = (key, [0u8; 16]);
        (ptr::call3(get_guid_m, o, ptr::addr_of(&mut k_), ptr::addr_of(&mut v)) as u32 == hr::S_OK).then_some(v)
    };
    let u32_attr = |key: Guid| {
        let (mut k_, mut v) = (key, 0u32);
        (ptr::call3(get_u32_m, o, ptr::addr_of(&mut k_), ptr::addr_of(&mut v)) as u32 == hr::S_OK).then_some(v)
    };
    if guid_attr(MF_MT_MAJOR_TYPE) != Some(MFMEDIATYPE_AUDIO) {
        return GuestPtr::null();
    }
    let sub = guid_attr(MF_MT_SUBTYPE).unwrap_or([0; 16]);
    let tag = u16::from_le_bytes([sub[0], sub[1]]);
    let channels = u32_attr(MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0);
    let rate = u32_attr(MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0);
    let bits = u32_attr(MF_MT_AUDIO_BITS_PER_SAMPLE).unwrap_or(0);
    let align = u32_attr(MF_MT_AUDIO_BLOCK_ALIGNMENT).unwrap_or(channels * bits / 8);
    let avg = u32_attr(MF_MT_AUDIO_AVG_BYTES_PER_SECOND).unwrap_or(align * rate);
    let extensible = channels > 2;
    let f = this.add(1).cast::<WaveFormat>();
    ptr::write_bytes(f.cast(), &[0u8; WAVE_FORMAT_BYTES as usize]);
    field!(f, WaveFormat.tag).write(if extensible { 0xFFFE } else { tag });
    field!(f, WaveFormat.channels).write(channels as u16);
    field!(f, WaveFormat.rate).write(rate);
    field!(f, WaveFormat.avg).write(avg);
    field!(f, WaveFormat.align).write(align as u16);
    field!(f, WaveFormat.bits).write(bits as u16);
    if extensible {
        field!(f, WaveFormat.extra).write(22);
        field!(f, WaveFormat.valid_bits).write(bits as u16);
        field!(f, WaveFormat.mask).write(u32_attr(MF_MT_AUDIO_CHANNEL_MASK).unwrap_or(0));
        ptr::write_bytes(field!(f, WaveFormat.sub).cast(), &sub);
    }
    f
}

/// `WAVEFORMATEXTENSIBLE` (a `WAVEFORMATEX` when `extra` is 0).
#[repr(C, packed(2))]
pub struct WaveFormat {
    pub tag: u16,
    pub channels: u16,
    pub rate: u32,
    pub avg: u32,
    pub align: u16,
    pub bits: u16,
    pub extra: u16,
    pub valid_bits: u16,
    pub mask: u32,
    pub sub: [u8; 16],
}

/// A new object of `size` bytes (at least an [`Obj`], whose fields come
/// first; the rest zeroed) with vtable `vtbl` and one reference; `None`
/// without memory. A sample is one ([`crate::sample`]).
pub(crate) fn create_sized(vtbl: u64, size: u64) -> Option<GuestPtr<Obj>> {
    let store = ptr::store_new()?;
    let Some(o) = HeapBlock::new_zeroed(size.max(size_of::<Obj>() as u64)) else {
        ptr::store_free(store);
        return None;
    };
    let this = GuestPtr::<Obj>::new(o.into_raw());
    ptr::write_ptr(this.addr(), vtbl);
    field!(this, Obj.refs).write(1);
    field!(this, Obj.items).init();
    let items = field!(this, Obj.items).lock();
    locked_field!(items, Items.store).write(store);
    Some(this)
}

/// `HRESULT MFCreateAttributes(IMFAttributes **ppMFAttributes, UINT32 cInitialSize)`.
pub fn create_attributes(out: GuestPtr<Ptr>) -> u32 {
    put_new(out, false)
}

/// `HRESULT MFCreateMediaType(IMFMediaType **ppMFType)`.
pub fn create_media_type(out: GuestPtr<Ptr>) -> u32 {
    put_new(out, true)
}

fn put_new(out: GuestPtr<Ptr>, media_type: bool) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let o = create(media_type);
    out.write(o.map_or(0, GuestPtr::arg));
    if o.is_none() { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

fn is_type(this: GuestPtr<Obj>) -> bool {
    ptr::read_ptr(this.addr()) == TYPE_VTBL.load(Ordering::Acquire)
}

// ------------------------------------------------------------ IUnknown

extern "system" fn query_interface(this: GuestPtr<Obj>, iid: GuestPtr<Guid>, out: GuestPtr<Ptr>) -> u32 {
    if is_type(this) {
        com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFATTRIBUTES, IID_IMFMEDIATYPE, IID_IMFAUDIOMEDIATYPE], add_ref)
    } else {
        com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFATTRIBUTES], add_ref)
    }
}

pub(crate) extern "system" fn add_ref(this: GuestPtr<Obj>) -> u32 {
    ptr::fetch_add_u32(field!(this, Obj.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: GuestPtr<Obj>) -> u32 {
    let n = ptr::fetch_add_u32(field!(this, Obj.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        destroy(this);
    }
    n
}

/// Free an object [`create_sized`] made: its items, its lock, its block.
pub(crate) fn destroy(this: GuestPtr<Obj>) {
    let mut items = field!(this, Obj.items).lock();
    let mut store = ptr::store_take(&mut items);
    drop(items);
    store.clear(com::release);
    drop(store);
    field!(this, Obj.items).delete();
    drop(HeapBlock::from_raw(this.addr()));
}

// ------------------------------------------------------------ getters

/// The value of `key` through `f`, or MF_E_ATTRIBUTENOTFOUND. The object is
/// locked while `f` runs.
fn get<R>(this: GuestPtr<Obj>, key: GuestPtr<Guid>, f: impl FnOnce(&Owned) -> R) -> Result<R, u32> {
    let k = key.read();
    let mut items = field!(this, Obj.items).lock();
    ptr::store(&mut items).get(&k).map(f).ok_or(hr::MF_E_ATTRIBUTENOTFOUND)
}

fn answer(r: Result<u32, u32>) -> u32 {
    r.unwrap_or_else(|e| e)
}

extern "system" fn get_item(this: GuestPtr<Obj>, key: GuestPtr<Guid>, pv: GuestPtr<Pv>) -> u32 {
    answer(get(this, key, |v| if pv.is_null() { hr::S_OK } else { com::write_pv(pv, v) }))
}

extern "system" fn get_item_type(this: GuestPtr<Obj>, key: GuestPtr<Guid>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        out.write(u32::from(v.view().vt()));
        hr::S_OK
    }))
}

extern "system" fn compare_item(this: GuestPtr<Obj>, key: GuestPtr<Guid>, pv: GuestPtr<Pv>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let theirs = match com::read_pv(pv) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let same = get(this, key, |v| v.view().same(&theirs.view())).unwrap_or(false);
    out.write(u32::from(same));
    hr::S_OK
}

/// Whether every item of `a` is in `b` with an equal value, through `b`'s
/// own CompareItem (either may be a program's implementation).
fn contained(a: u64, b: u64) -> Result<bool, u32> {
    let mut n = 0u32;
    let r = ptr::call2(com::method(a, 30), a, ptr::addr_of(&mut n)) as u32;
    if r != hr::S_OK {
        return Err(r);
    }
    for i in 0..n {
        let mut key = [0u8; 16];
        let mut pv = Pv::default();
        let r = ptr::call4(com::method(a, 31), a, u64::from(i), ptr::addr_of(&mut key), ptr::addr_of(&mut pv)) as u32;
        if r != hr::S_OK {
            return Err(r);
        }
        let mut eq = 0u32;
        let r = ptr::call4(com::method(b, 5), b, ptr::addr_of(&mut key), ptr::addr_of(&mut pv), ptr::addr_of(&mut eq))
            as u32;
        com::clear_pv(GuestPtr::of(&mut pv));
        if r != hr::S_OK {
            return Err(r);
        }
        if eq == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

fn count_of(o: u64) -> Result<usize, u32> {
    let mut n = 0u32;
    let r = ptr::call2(com::method(o, 30), o, ptr::addr_of(&mut n)) as u32;
    if r == hr::S_OK { Ok(n as usize) } else { Err(r) }
}

/// Whether the items `a` and `b` share have equal values.
fn common_equal(a: u64, b: u64) -> Result<bool, u32> {
    let n = count_of(a)?;
    for i in 0..n {
        let mut key = [0u8; 16];
        let mut pv = Pv::default();
        let r = ptr::call4(com::method(a, 31), a, i as u64, ptr::addr_of(&mut key), ptr::addr_of(&mut pv)) as u32;
        if r != hr::S_OK {
            return Err(r);
        }
        let present = ptr::call3(com::method(b, 3), b, ptr::addr_of(&mut key), 0) as u32 == hr::S_OK;
        let mut eq = 1u32;
        if present {
            ptr::call4(com::method(b, 5), b, ptr::addr_of(&mut key), ptr::addr_of(&mut pv), ptr::addr_of(&mut eq));
        }
        com::clear_pv(GuestPtr::of(&mut pv));
        if eq == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

extern "system" fn compare(this: GuestPtr<Obj>, theirs: Ptr, kind: u32, out: GuestPtr<u32>) -> u32 {
    let (ours, theirs) = (this.addr(), wide(theirs));
    if out.is_null() || theirs == 0 {
        return hr::E_POINTER;
    }
    let r = (|| -> Result<bool, u32> {
        if kind > match_type::SMALLER {
            return Err(hr::E_INVALIDARG);
        }
        let ours_n = count_of(ours)?;
        let theirs_n = count_of(theirs)?;
        let oit = contained(ours, theirs)?;
        let tio = contained(theirs, ours)?;
        let ce = common_equal(ours, theirs)?;
        mfcore::compare(kind, ours_n, theirs_n, oit, tio, ce).ok_or(hr::E_INVALIDARG)
    })();
    match r {
        Ok(b) => {
            out.write(u32::from(b));
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// A typed getter: `pick` takes the value of the right type.
fn typed<T: ptr::Pod>(
    this: GuestPtr<Obj>,
    key: GuestPtr<Guid>,
    out: GuestPtr<T>,
    pick: impl FnOnce(&Owned) -> Option<T>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    match get(this, key, pick) {
        Ok(Some(v)) => {
            out.write(v);
            hr::S_OK
        }
        Ok(None) => hr::MF_E_INVALIDTYPE,
        Err(e) => e,
    }
}

extern "system" fn get_u32(this: GuestPtr<Obj>, key: GuestPtr<Guid>, out: GuestPtr<u32>) -> u32 {
    typed(this, key, out, |v| if let Owned::U32(x) = v { Some(*x) } else { None })
}

extern "system" fn get_u64(this: GuestPtr<Obj>, key: GuestPtr<Guid>, out: GuestPtr<u64>) -> u32 {
    typed(this, key, out, |v| if let Owned::U64(x) = v { Some(*x) } else { None })
}

/// The double, as its bits.
extern "system" fn get_double(this: GuestPtr<Obj>, key: GuestPtr<Guid>, out: GuestPtr<u64>) -> u32 {
    typed(this, key, out, |v| if let Owned::F64(x) = v { Some(x.to_bits()) } else { None })
}

extern "system" fn get_guid(this: GuestPtr<Obj>, key: GuestPtr<Guid>, out: GuestPtr<Guid>) -> u32 {
    typed(this, key, out, |v| if let Owned::Guid(x) = v { Some(*x) } else { None })
}

extern "system" fn get_string_length(this: GuestPtr<Obj>, key: GuestPtr<Guid>, out: GuestPtr<u32>) -> u32 {
    typed(this, key, out, |v| if let Owned::Str(x) = v { Some(x.len() as u32) } else { None })
}

extern "system" fn get_string(
    this: GuestPtr<Obj>,
    key: GuestPtr<Guid>,
    buf: GuestPtr<u16>,
    cch: u32,
    len_out: GuestPtr<u32>,
) -> u32 {
    if buf.is_null() {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        let Owned::Str(s) = v else { return hr::MF_E_INVALIDTYPE };
        if (cch as usize) < s.len() + 1 {
            return hr::E_NOT_SUFFICIENT_BUFFER;
        }
        GuestSlice::new(buf, s.len()).copy_from(s);
        buf.add(s.len()).write(0);
        if !len_out.is_null() {
            len_out.write(s.len() as u32);
        }
        hr::S_OK
    }))
}

extern "system" fn get_allocated_string(
    this: GuestPtr<Obj>,
    key: GuestPtr<Guid>,
    out: GuestPtr<Ptr>,
    len_out: GuestPtr<u32>,
) -> u32 {
    if out.is_null() || len_out.is_null() {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        let Owned::Str(s) = v else { return hr::MF_E_INVALIDTYPE };
        let p = com::co_wide(s);
        if p == 0 {
            return hr::E_OUTOFMEMORY;
        }
        out.write(narrow(p));
        len_out.write(s.len() as u32);
        hr::S_OK
    }))
}

extern "system" fn get_blob_size(this: GuestPtr<Obj>, key: GuestPtr<Guid>, out: GuestPtr<u32>) -> u32 {
    typed(this, key, out, |v| if let Owned::Blob(x) = v { Some(x.len() as u32) } else { None })
}

extern "system" fn get_blob(
    this: GuestPtr<Obj>,
    key: GuestPtr<Guid>,
    buf: GuestPtr<u8>,
    size: u32,
    got: GuestPtr<u32>,
) -> u32 {
    if buf.is_null() {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        let Owned::Blob(b) = v else { return hr::MF_E_INVALIDTYPE };
        if (size as usize) < b.len() {
            return hr::E_NOT_SUFFICIENT_BUFFER;
        }
        ptr::write_bytes(buf, b);
        if !got.is_null() {
            got.write(b.len() as u32);
        }
        hr::S_OK
    }))
}

extern "system" fn get_allocated_blob(
    this: GuestPtr<Obj>,
    key: GuestPtr<Guid>,
    out: GuestPtr<Ptr>,
    size_out: GuestPtr<u32>,
) -> u32 {
    if out.is_null() || size_out.is_null() {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        let Owned::Blob(b) = v else { return hr::MF_E_INVALIDTYPE };
        let p = com::co_copy(b);
        if p == 0 {
            return hr::E_OUTOFMEMORY;
        }
        out.write(narrow(p));
        size_out.write(b.len() as u32);
        hr::S_OK
    }))
}

extern "system" fn get_unknown(
    this: GuestPtr<Obj>,
    key: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<Ptr>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    // Take a reference under the lock, ask outside it.
    let r = get(this, key, |v| {
        if let Owned::Unknown(p) = v {
            com::add_ref(*p);
            Some(*p)
        } else {
            None
        }
    });
    match r {
        Ok(Some(0)) => {
            out.write(0);
            hr::E_NOINTERFACE
        }
        Ok(Some(p)) => {
            let r = com::query_interface(p, iid.addr(), out.addr());
            com::release(p);
            r
        }
        Ok(None) => hr::MF_E_INVALIDTYPE,
        Err(e) => e,
    }
}

// ------------------------------------------------------------ setters

/// Store `v` under `key` (an interface gets a new reference).
fn put(this: GuestPtr<Obj>, key: GuestPtr<Guid>, v: Owned) -> u32 {
    let held = if let Owned::Unknown(p) = v { p } else { 0 };
    com::add_ref(held);
    let k = key.read();
    let mut items = field!(this, Obj.items).lock();
    let old = ptr::store(&mut items).set(k, v);
    drop(items);
    // The interface that is no longer stored: the old value's, or the new
    // one without memory.
    com::release(old.unwrap_or(held));
    if old.is_some() { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

extern "system" fn set_item(this: GuestPtr<Obj>, key: GuestPtr<Guid>, pv: GuestPtr<Pv>) -> u32 {
    match com::read_pv(pv) {
        Ok(v) => put(this, key, v),
        Err(e) => e,
    }
}

extern "system" fn delete_item(this: GuestPtr<Obj>, key: GuestPtr<Guid>) -> u32 {
    let k = key.read();
    let mut items = field!(this, Obj.items).lock();
    let old = ptr::store(&mut items).delete(&k);
    drop(items);
    com::release(old);
    hr::S_OK
}

extern "system" fn delete_all_items(this: GuestPtr<Obj>) -> u32 {
    let mut held = HeldList::new();
    let mut items = field!(this, Obj.items).lock();
    ptr::store(&mut items).clear(|p| held.push(p));
    drop(items);
    held.release_all();
    hr::S_OK
}

/// Interfaces to release once a lock is dropped.
struct HeldList {
    v: alloc::vec::Vec<u64, crate::imports::ProcessHeap>,
}

impl HeldList {
    fn new() -> Self {
        HeldList { v: alloc::vec::Vec::new_in(crate::imports::ProcessHeap::new()) }
    }
    fn push(&mut self, p: u64) {
        if self.v.try_reserve(1).is_ok() {
            self.v.push(p);
        } else {
            // Without memory the reference leaks rather than being
            // released under the lock.
            com::once(1, &[b"mfplat: an interface reference leaked (no memory)"]);
        }
    }
    fn release_all(self) {
        for p in self.v {
            com::release(p);
        }
    }
}

extern "system" fn set_u32(this: GuestPtr<Obj>, key: GuestPtr<Guid>, v: u32) -> u32 {
    put(this, key, Owned::U32(v))
}

extern "system" fn set_u64(this: GuestPtr<Obj>, key: GuestPtr<Guid>, v: u64) -> u32 {
    put(this, key, Owned::U64(v))
}

/// The double arrives in XMM2 (the third argument): read through the
/// integer register would be wrong, so take it as `f64`.
extern "system" fn set_double(this: GuestPtr<Obj>, key: GuestPtr<Guid>, v: f64) -> u32 {
    put(this, key, Owned::F64(v))
}

extern "system" fn set_guid(this: GuestPtr<Obj>, key: GuestPtr<Guid>, g: GuestPtr<Guid>) -> u32 {
    if g.is_null() {
        return hr::E_POINTER;
    }
    put(this, key, Owned::Guid(g.read()))
}

extern "system" fn set_string(this: GuestPtr<Obj>, key: GuestPtr<Guid>, s: GuestPtr<u16>) -> u32 {
    if s.is_null() {
        return hr::E_POINTER;
    }
    match com::wide_vec(s) {
        Some(v) => put(this, key, Owned::Str(v)),
        None => hr::E_OUTOFMEMORY,
    }
}

extern "system" fn set_blob(this: GuestPtr<Obj>, key: GuestPtr<Guid>, buf: GuestPtr<u8>, size: u32) -> u32 {
    if buf.is_null() && size != 0 {
        return hr::E_POINTER;
    }
    match com::byte_vec(buf, size as usize) {
        Some(v) => put(this, key, Owned::Blob(v)),
        None => hr::E_OUTOFMEMORY,
    }
}

extern "system" fn set_unknown(this: GuestPtr<Obj>, key: GuestPtr<Guid>, p: Ptr) -> u32 {
    put(this, key, Owned::Unknown(wide(p)))
}

extern "system" fn lock_store(this: GuestPtr<Obj>) -> u32 {
    field!(this, Obj.items).lock_for_program();
    hr::S_OK
}

extern "system" fn unlock_store(this: GuestPtr<Obj>) -> u32 {
    field!(this, Obj.items).unlock_for_program();
    hr::S_OK
}

extern "system" fn get_count(this: GuestPtr<Obj>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let mut items = field!(this, Obj.items).lock();
    let n = ptr::store(&mut items).items.len() as u32;
    drop(items);
    out.write(n);
    hr::S_OK
}

extern "system" fn get_item_by_index(
    this: GuestPtr<Obj>,
    index: u32,
    key_out: GuestPtr<Guid>,
    pv: GuestPtr<Pv>,
) -> u32 {
    let mut items = field!(this, Obj.items).lock();
    let Some((key, v)) = ptr::store(&mut items).items.get(index as usize) else { return hr::E_INVALIDARG };
    if !key_out.is_null() {
        key_out.write(*key);
    }
    if pv.is_null() { hr::S_OK } else { com::write_pv(pv, v) }
}

extern "system" fn copy_all_items(this: GuestPtr<Obj>, dest: Ptr) -> u32 {
    if dest == 0 {
        return hr::E_POINTER;
    }
    // Held for the whole copy, so that the items stay the same.
    let items = field!(this, Obj.items).lock();
    let r = copy_items(this, wide(dest));
    drop(items);
    r
}

/// Put every item of `this`, locked by the caller, in the program's `dest`
/// in place of what it has.
fn copy_items(this: GuestPtr<Obj>, dest: u64) -> u32 {
    let r = ptr::call1(com::method(dest, 20), dest) as u32;
    if r != hr::S_OK {
        return r;
    }
    let n = count_of(this.addr()).unwrap_or(0);
    for i in 0..n {
        let mut key = [0u8; 16];
        let mut pv = Pv::default();
        let r = get_item_by_index(this, i as u32, GuestPtr::of(&mut key), GuestPtr::of(&mut pv));
        if r != hr::S_OK {
            return r;
        }
        let r = ptr::call3(com::method(dest, 18), dest, ptr::addr_of(&mut key), ptr::addr_of(&mut pv)) as u32;
        com::clear_pv(GuestPtr::of(&mut pv));
        if r != hr::S_OK {
            return r;
        }
    }
    hr::S_OK
}

// ------------------------------------------------------------ IMFMediaType

extern "system" fn get_major_type(this: GuestPtr<Obj>, out: GuestPtr<Guid>) -> u32 {
    let mut key = MF_MT_MAJOR_TYPE;
    get_guid(this, GuestPtr::of(&mut key), out)
}

/// Compressed unless MF_MT_ALL_SAMPLES_INDEPENDENT is set nonzero;
/// MF_MT_COMPRESSED plays no part (D1006, native run 50537807182). A NULL
/// `out` ends the process on Windows; here it is E_POINTER.
extern "system" fn is_compressed(this: GuestPtr<Obj>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let mut items = field!(this, Obj.items).lock();
    let independent = ptr::store(&mut items).get(&MF_MT_ALL_SAMPLES_INDEPENDENT);
    let c = !matches!(independent, Some(Owned::U32(v)) if *v != 0);
    drop(items);
    out.write(u32::from(c));
    hr::S_OK
}

fn guid_of(o: u64, key: Guid) -> Option<Guid> {
    let mut k = key;
    let mut g = [0u8; 16];
    (ptr::call3(com::method(o, 10), o, ptr::addr_of(&mut k), ptr::addr_of(&mut g)) as u32 == hr::S_OK).then_some(g)
}

/// The same item in both, or absent from both.
fn item_equal(a: u64, b: u64, key: Guid) -> bool {
    let mut k = key;
    let mut pv = Pv::default();
    let ra = ptr::call3(com::method(a, 3), a, ptr::addr_of(&mut k), ptr::addr_of(&mut pv)) as u32;
    let rb = ptr::call3(com::method(b, 3), b, ptr::addr_of(&mut k), 0) as u32;
    let eq = match (ra == hr::S_OK, rb == hr::S_OK) {
        (true, true) => {
            let mut e = 0u32;
            ptr::call4(com::method(b, 5), b, ptr::addr_of(&mut k), ptr::addr_of(&mut pv), ptr::addr_of(&mut e));
            e != 0
        }
        (false, false) => true,
        _ => false,
    };
    if ra == hr::S_OK {
        com::clear_pv(GuestPtr::of(&mut pv));
    }
    eq
}

/// IsEqual: the `MF_MEDIATYPE_EQUAL_*` flags that hold, S_OK when all do.
/// Format data compares every item but the user data (inferred).
extern "system" fn is_equal(this: GuestPtr<Obj>, other: Ptr, out: GuestPtr<u32>) -> u32 {
    let (ours, other) = (this.addr(), wide(other));
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(0);
    if other == 0 {
        return hr::E_INVALIDARG;
    }
    let mut flags = 0;
    let major = guid_of(ours, MF_MT_MAJOR_TYPE);
    if major.is_some() && major == guid_of(other, MF_MT_MAJOR_TYPE) {
        flags |= equal::MAJOR_TYPES;
        let sub = guid_of(ours, MF_MT_SUBTYPE);
        if sub.is_some() && sub == guid_of(other, MF_MT_SUBTYPE) {
            flags |= equal::FORMAT_TYPES;
        }
        if format_data_equal(ours, other) {
            flags |= equal::FORMAT_DATA;
        }
        if item_equal(ours, other, MF_MT_USER_DATA) {
            flags |= equal::FORMAT_USER_DATA;
        }
    }
    out.write(flags);
    let all = equal::MAJOR_TYPES | equal::FORMAT_TYPES | equal::FORMAT_DATA | equal::FORMAT_USER_DATA;
    if flags == all { hr::S_OK } else { hr::S_FALSE }
}

/// Every item but the user data is the same in both.
fn format_data_equal(a: u64, b: u64) -> bool {
    let keys = |o: u64| -> Option<alloc::vec::Vec<Guid, crate::imports::ProcessHeap>> {
        let n = count_of(o).ok()?;
        let mut v = alloc::vec::Vec::new_in(crate::imports::ProcessHeap::new());
        v.try_reserve(n).ok()?;
        for i in 0..n {
            let mut key = [0u8; 16];
            if ptr::call4(com::method(o, 31), o, i as u64, ptr::addr_of(&mut key), 0) as u32 != hr::S_OK {
                return None;
            }
            if key != MF_MT_USER_DATA {
                v.push(key);
            }
        }
        Some(v)
    };
    let (Some(ka), Some(kb)) = (keys(a), keys(b)) else { return false };
    ka.len() == kb.len() && ka.iter().all(|k| item_equal(a, b, *k))
}

/// `HRESULT GetRepresentation(GUID, LPVOID *)`: the GUID is by value, which
/// x64 passes by its address and x86 in four stack slots.
#[cfg(not(target_arch = "x86"))]
extern "system" fn get_representation(_this: GuestPtr<Obj>, _guid: GuestPtr<Guid>, _out: GuestPtr<Ptr>) -> u32 {
    no_representation()
}

#[cfg(target_arch = "x86")]
extern "system" fn get_representation(
    _this: GuestPtr<Obj>,
    _g0: u32,
    _g1: u32,
    _g2: u32,
    _g3: u32,
    _out: GuestPtr<Ptr>,
) -> u32 {
    no_representation()
}

fn no_representation() -> u32 {
    com::once(2, &[b"mfplat: IMFMediaType::GetRepresentation has no representation yet (D1002)"]);
    hr::MF_E_UNSUPPORTED_REPRESENTATION
}

/// `HRESULT FreeRepresentation(GUID, LPVOID)`, as [`get_representation`].
#[cfg(not(target_arch = "x86"))]
extern "system" fn free_representation(_this: GuestPtr<Obj>, _guid: GuestPtr<Guid>, _rep: Ptr) -> u32 {
    hr::MF_E_UNSUPPORTED_REPRESENTATION
}

#[cfg(target_arch = "x86")]
extern "system" fn free_representation(_this: GuestPtr<Obj>, _g0: u32, _g1: u32, _g2: u32, _g3: u32, _rep: Ptr) -> u32 {
    hr::MF_E_UNSUPPORTED_REPRESENTATION
}
