//! IMFAttributes (MFCreateAttributes) and IMFMediaType (MFCreateMediaType)
//! over one object layout: the vtable, the reference count, the store and
//! a critical section (LockStore makes it reentrant on its thread, as the
//! interface requires).

use core::sync::atomic::{AtomicU64, Ordering};

use mfcore::ids::{
    IID_IMFATTRIBUTES, IID_IMFAUDIOMEDIATYPE, IID_IMFMEDIATYPE, IID_IUNKNOWN, MF_MT_ALL_SAMPLES_INDEPENDENT,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_CHANNEL_MASK, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE,
    MF_MT_SUBTYPE, MF_MT_USER_DATA, MFMEDIATYPE_AUDIO,
};
use mfcore::{Guid, equal, hr, match_type};

use crate::com;
use crate::f;
use crate::imports::HeapBlock;
use crate::ptr;
use crate::ptr::GuestPtr;
use crate::store::{Owned, Store};
use guest_common::field;
use nt_types::narrow;

/// An attribute store or media type, a zeroed process-heap block whose
/// address the program holds; reached only through `GuestPtr` projections.
#[repr(C)]
pub struct Obj {
    pub vtbl: u64,
    pub refs: u32,
    pub _pad: u32,
    /// The [`Store`] box (`ptr::store_new`).
    pub store: u64,
    pub cs: [u8; 40],
}

fn at(o: u64) -> GuestPtr<Obj> {
    GuestPtr::new(o)
}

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

/// A new object, one reference; 0 without memory.
fn create(media_type: bool) -> u64 {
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
extern "system" fn get_audio_format(this: nt_types::Ptr) -> u64 {
    let this = nt_types::wide(this);
    let get_guid_m = com::method(this, 10);
    let get_u32_m = com::method(this, 7);
    let guid_attr = |key: Guid| {
        let (mut k_, mut v) = (key, [0u8; 16]);
        (ptr::call3(get_guid_m, this, ptr::addr_of(&mut k_), ptr::addr_of(&mut v)) as u32 == hr::S_OK).then_some(v)
    };
    let u32_attr = |key: Guid| {
        let (mut k_, mut v) = (key, 0u32);
        (ptr::call3(get_u32_m, this, ptr::addr_of(&mut k_), ptr::addr_of(&mut v)) as u32 == hr::S_OK).then_some(v)
    };
    if guid_attr(MF_MT_MAJOR_TYPE) != Some(MFMEDIATYPE_AUDIO) {
        return 0;
    }
    let sub = guid_attr(MF_MT_SUBTYPE).unwrap_or([0; 16]);
    let tag = u16::from_le_bytes([sub[0], sub[1]]);
    let channels = u32_attr(MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0);
    let rate = u32_attr(MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0);
    let bits = u32_attr(MF_MT_AUDIO_BITS_PER_SAMPLE).unwrap_or(0);
    let align = u32_attr(MF_MT_AUDIO_BLOCK_ALIGNMENT).unwrap_or(channels * bits / 8);
    let avg = u32_attr(MF_MT_AUDIO_AVG_BYTES_PER_SECOND).unwrap_or(align * rate);
    let w = this + size_of::<Obj>() as u64;
    let extensible = channels > 2;
    let f = GuestPtr::<WaveFormat>::new(w);
    ptr::write_bytes(GuestPtr::new(w), &[0u8; WAVE_FORMAT_BYTES as usize]);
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
    w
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
/// first; the rest zeroed) with vtable `vtbl` and one reference; 0
/// without memory. A sample is one ([`crate::sample`]).
pub(crate) fn create_sized(vtbl: u64, size: u64) -> u64 {
    let store = ptr::store_new();
    if store == 0 {
        return 0;
    }
    let Some(o) = HeapBlock::new_zeroed(size.max(size_of::<Obj>() as u64)) else {
        ptr::store_free(store);
        return 0;
    };
    let o = o.into_raw();
    ptr::write_ptr(o, vtbl);
    field!(at(o), Obj.refs).write(1);
    field!(at(o), Obj.store).write(store);
    com::cs_init(field!(at(o), Obj.cs).addr());
    o
}

/// `HRESULT MFCreateAttributes(IMFAttributes **ppMFAttributes, UINT32 cInitialSize)`.
pub fn create_attributes(out: u64) -> u32 {
    put_new(out, false)
}

/// `HRESULT MFCreateMediaType(IMFMediaType **ppMFType)`.
pub fn create_media_type(out: u64) -> u32 {
    put_new(out, true)
}

fn put_new(out: u64, media_type: bool) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let o = create(media_type);
    ptr::write_ptr(out, o);
    if o == 0 { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

/// Run `f` on `this`'s store under its critical section.
fn with<R>(this: u64, f: impl FnOnce(&mut Store) -> R) -> R {
    com::cs_enter(field!(at(this), Obj.cs).addr());
    let r = ptr::with_store(field!(at(this), Obj.store).read(), f);
    com::cs_leave(field!(at(this), Obj.cs).addr());
    r
}

fn is_type(this: u64) -> bool {
    ptr::read_ptr(this) == TYPE_VTBL.load(Ordering::Acquire)
}

// ------------------------------------------------------------ IUnknown

extern "system" fn query_interface(this: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, iid, out) = (nt_types::wide(this), nt_types::wide(iid), nt_types::wide(out));
    if is_type(this) {
        com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFATTRIBUTES, IID_IMFMEDIATYPE, IID_IMFAUDIOMEDIATYPE], add_ref)
    } else {
        com::qi(this, iid, out, &[IID_IUNKNOWN, IID_IMFATTRIBUTES], add_ref)
    }
}

pub(crate) extern "system" fn add_ref(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    ptr::fetch_add_u32(field!(at(this), Obj.refs).addr(), 1).wrapping_add(1)
}

extern "system" fn release(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    let n = ptr::fetch_add_u32(field!(at(this), Obj.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        destroy(this);
    }
    n
}

/// Free an object [`create_sized`] made: its items, its lock, its block.
pub(crate) fn destroy(this: u64) {
    let store = field!(at(this), Obj.store).read();
    ptr::with_store(store, |s| s.clear(com::release));
    ptr::store_free(store);
    com::cs_delete(field!(at(this), Obj.cs).addr());
    drop(HeapBlock::from_raw(this));
}

// ------------------------------------------------------------ getters

/// The value of `key` through `f`, or MF_E_ATTRIBUTENOTFOUND.
fn get<R>(this: u64, key: u64, f: impl FnOnce(&Owned) -> R) -> Result<R, u32> {
    let k = com::read_guid(key);
    with(this, |s| s.get(&k).map(f).ok_or(hr::MF_E_ATTRIBUTENOTFOUND))
}

fn answer(r: Result<u32, u32>) -> u32 {
    r.unwrap_or_else(|e| e)
}

extern "system" fn get_item(this: nt_types::Ptr, key: nt_types::Ptr, pv: nt_types::Ptr) -> u32 {
    let (this, key, pv) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(pv));
    answer(get(this, key, |v| if pv == 0 { hr::S_OK } else { com::write_pv(pv, v) }))
}

extern "system" fn get_item_type(this: nt_types::Ptr, key: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        ptr::write_u32(out, u32::from(v.view().vt()));
        hr::S_OK
    }))
}

extern "system" fn compare_item(this: nt_types::Ptr, key: nt_types::Ptr, pv: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, pv, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(pv), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let theirs = match com::read_pv(pv) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let k = com::read_guid(key);
    let same = with(this, |s| s.get(&k).is_some_and(|v| v.view().same(&theirs.view())));
    ptr::write_u32(out, u32::from(same));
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
        let mut pv = [0u64; 3];
        let r = ptr::call4(com::method(a, 31), a, u64::from(i), ptr::addr_of(&mut key), ptr::addr_of(&mut pv)) as u32;
        if r != hr::S_OK {
            return Err(r);
        }
        let mut eq = 0u32;
        let r = ptr::call4(com::method(b, 5), b, ptr::addr_of(&mut key), ptr::addr_of(&mut pv), ptr::addr_of(&mut eq))
            as u32;
        com::clear_pv(ptr::addr_of(&mut pv));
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
        let mut pv = [0u64; 3];
        let r = ptr::call4(com::method(a, 31), a, i as u64, ptr::addr_of(&mut key), ptr::addr_of(&mut pv)) as u32;
        if r != hr::S_OK {
            return Err(r);
        }
        let present = ptr::call3(com::method(b, 3), b, ptr::addr_of(&mut key), 0) as u32 == hr::S_OK;
        let mut eq = 1u32;
        if present {
            ptr::call4(com::method(b, 5), b, ptr::addr_of(&mut key), ptr::addr_of(&mut pv), ptr::addr_of(&mut eq));
        }
        com::clear_pv(ptr::addr_of(&mut pv));
        if eq == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

extern "system" fn compare(this: nt_types::Ptr, theirs: nt_types::Ptr, kind: u32, out: nt_types::Ptr) -> u32 {
    let (this, theirs, out) = (nt_types::wide(this), nt_types::wide(theirs), nt_types::wide(out));
    if out == 0 || theirs == 0 {
        return hr::E_POINTER;
    }
    let r = (|| -> Result<bool, u32> {
        if kind > match_type::SMALLER {
            return Err(hr::E_INVALIDARG);
        }
        let ours_n = count_of(this)?;
        let theirs_n = count_of(theirs)?;
        let oit = contained(this, theirs)?;
        let tio = contained(theirs, this)?;
        let ce = common_equal(this, theirs)?;
        mfcore::compare(kind, ours_n, theirs_n, oit, tio, ce).ok_or(hr::E_INVALIDARG)
    })();
    match r {
        Ok(b) => {
            ptr::write_u32(out, u32::from(b));
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// A typed getter: `pick` takes the value of the right type.
fn typed<T>(this: u64, key: u64, out: u64, pick: impl FnOnce(&Owned) -> Option<T>, put: impl FnOnce(u64, T)) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    match get(this, key, pick) {
        Ok(Some(v)) => {
            put(out, v);
            hr::S_OK
        }
        Ok(None) => hr::MF_E_INVALIDTYPE,
        Err(e) => e,
    }
}

extern "system" fn get_u32(this: nt_types::Ptr, key: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out));
    typed(this, key, out, |v| if let Owned::U32(x) = v { Some(*x) } else { None }, ptr::write_u32)
}

extern "system" fn get_u64(this: nt_types::Ptr, key: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out));
    typed(this, key, out, |v| if let Owned::U64(x) = v { Some(*x) } else { None }, ptr::write_u64)
}

extern "system" fn get_double(this: nt_types::Ptr, key: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out));
    typed(this, key, out, |v| if let Owned::F64(x) = v { Some(x.to_bits()) } else { None }, ptr::write_u64)
}

extern "system" fn get_guid(this: nt_types::Ptr, key: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out));
    typed(this, key, out, |v| if let Owned::Guid(x) = v { Some(*x) } else { None }, |o, g| com::write_guid(o, &g))
}

extern "system" fn get_string_length(this: nt_types::Ptr, key: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out));
    typed(this, key, out, |v| if let Owned::Str(s) = v { Some(s.len() as u32) } else { None }, ptr::write_u32)
}

extern "system" fn get_string(
    this: nt_types::Ptr,
    key: nt_types::Ptr,
    buf: nt_types::Ptr,
    cch: u32,
    len_out: nt_types::Ptr,
) -> u32 {
    let (this, key, buf, len_out) =
        (nt_types::wide(this), nt_types::wide(key), nt_types::wide(buf), nt_types::wide(len_out));
    if buf == 0 {
        return hr::E_POINTER;
    }
    let r = get(this, key, |v| {
        let Owned::Str(s) = v else { return hr::MF_E_INVALIDTYPE };
        if (cch as usize) < s.len() + 1 {
            return hr::E_NOT_SUFFICIENT_BUFFER;
        }
        let w = GuestPtr::<u16>::new(buf);
        ptr::GuestSlice::new(w, s.len()).copy_from(s);
        w.add(s.len()).write(0);
        if len_out != 0 {
            ptr::write_u32(len_out, s.len() as u32);
        }
        hr::S_OK
    });
    answer(r)
}

extern "system" fn get_allocated_string(
    this: nt_types::Ptr,
    key: nt_types::Ptr,
    out: nt_types::Ptr,
    len_out: nt_types::Ptr,
) -> u32 {
    let (this, key, out, len_out) =
        (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out), nt_types::wide(len_out));
    if out == 0 || len_out == 0 {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        let Owned::Str(s) = v else { return hr::MF_E_INVALIDTYPE };
        let p = com::co_wide(s);
        if p == 0 {
            return hr::E_OUTOFMEMORY;
        }
        ptr::write_ptr(out, p);
        ptr::write_u32(len_out, s.len() as u32);
        hr::S_OK
    }))
}

extern "system" fn get_blob_size(this: nt_types::Ptr, key: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out));
    typed(this, key, out, |v| if let Owned::Blob(b) = v { Some(b.len() as u32) } else { None }, ptr::write_u32)
}

extern "system" fn get_blob(
    this: nt_types::Ptr,
    key: nt_types::Ptr,
    buf: nt_types::Ptr,
    size: u32,
    got: nt_types::Ptr,
) -> u32 {
    let (this, key, buf, got) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(buf), nt_types::wide(got));
    if buf == 0 {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        let Owned::Blob(b) = v else { return hr::MF_E_INVALIDTYPE };
        if (size as usize) < b.len() {
            return hr::E_NOT_SUFFICIENT_BUFFER;
        }
        ptr::write_bytes(ptr::GuestPtr::new(buf), b);
        if got != 0 {
            ptr::write_u32(got, b.len() as u32);
        }
        hr::S_OK
    }))
}

extern "system" fn get_allocated_blob(
    this: nt_types::Ptr,
    key: nt_types::Ptr,
    out: nt_types::Ptr,
    size_out: nt_types::Ptr,
) -> u32 {
    let (this, key, out, size_out) =
        (nt_types::wide(this), nt_types::wide(key), nt_types::wide(out), nt_types::wide(size_out));
    if out == 0 || size_out == 0 {
        return hr::E_POINTER;
    }
    answer(get(this, key, |v| {
        let Owned::Blob(b) = v else { return hr::MF_E_INVALIDTYPE };
        let p = com::co_copy(b);
        if p == 0 {
            return hr::E_OUTOFMEMORY;
        }
        ptr::write_ptr(out, p);
        ptr::write_u32(size_out, b.len() as u32);
        hr::S_OK
    }))
}

extern "system" fn get_unknown(this: nt_types::Ptr, key: nt_types::Ptr, iid: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, key, iid, out) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(iid), nt_types::wide(out));
    if out == 0 {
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
            ptr::write_ptr(out, 0);
            hr::E_NOINTERFACE
        }
        Ok(Some(p)) => {
            let r = com::query_interface(p, iid, out);
            com::release(p);
            r
        }
        Ok(None) => hr::MF_E_INVALIDTYPE,
        Err(e) => e,
    }
}

// ------------------------------------------------------------ setters

/// Store `v` under `key` (an interface gets a new reference).
fn put(this: u64, key: u64, v: Owned) -> u32 {
    if let Owned::Unknown(p) = v {
        com::add_ref(p);
    }
    let k = com::read_guid(key);
    let held = if let Owned::Unknown(p) = v { p } else { 0 };
    match with(this, |s| s.set(k, v)) {
        Some(old) => {
            com::release(old);
            hr::S_OK
        }
        None => {
            com::release(held);
            hr::E_OUTOFMEMORY
        }
    }
}

extern "system" fn set_item(this: nt_types::Ptr, key: nt_types::Ptr, pv: nt_types::Ptr) -> u32 {
    let (this, key, pv) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(pv));
    match com::read_pv(pv) {
        Ok(v) => put(this, key, v),
        Err(e) => e,
    }
}

extern "system" fn delete_item(this: nt_types::Ptr, key: nt_types::Ptr) -> u32 {
    let (this, key) = (nt_types::wide(this), nt_types::wide(key));
    let k = com::read_guid(key);
    com::release(with(this, |s| s.delete(&k)));
    hr::S_OK
}

extern "system" fn delete_all_items(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    let mut held = HeldList::new();
    with(this, |s| s.clear(|p| held.push(p)));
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

extern "system" fn set_u32(this: nt_types::Ptr, key: nt_types::Ptr, v: u32) -> u32 {
    let (this, key) = (nt_types::wide(this), nt_types::wide(key));
    put(this, key, Owned::U32(v))
}

extern "system" fn set_u64(this: nt_types::Ptr, key: nt_types::Ptr, v: u64) -> u32 {
    let (this, key) = (nt_types::wide(this), nt_types::wide(key));
    put(this, key, Owned::U64(v))
}

/// The double arrives in XMM2 (the third argument): read through the
/// integer register would be wrong, so take it as `f64`.
extern "system" fn set_double(this: nt_types::Ptr, key: nt_types::Ptr, v: f64) -> u32 {
    let (this, key) = (nt_types::wide(this), nt_types::wide(key));
    put(this, key, Owned::F64(v))
}

extern "system" fn set_guid(this: nt_types::Ptr, key: nt_types::Ptr, g: nt_types::Ptr) -> u32 {
    let (this, key, g) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(g));
    if g == 0 {
        return hr::E_POINTER;
    }
    put(this, key, Owned::Guid(com::read_guid(g)))
}

extern "system" fn set_string(this: nt_types::Ptr, key: nt_types::Ptr, s: nt_types::Ptr) -> u32 {
    let (this, key, s) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(s));
    if s == 0 {
        return hr::E_POINTER;
    }
    match com::wide_vec(s, ptr::wcslen(s)) {
        Some(v) => put(this, key, Owned::Str(v)),
        None => hr::E_OUTOFMEMORY,
    }
}

extern "system" fn set_blob(this: nt_types::Ptr, key: nt_types::Ptr, buf: nt_types::Ptr, size: u32) -> u32 {
    let (this, key, buf) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(buf));
    if buf == 0 && size != 0 {
        return hr::E_POINTER;
    }
    match com::byte_vec(buf, size as usize) {
        Some(v) => put(this, key, Owned::Blob(v)),
        None => hr::E_OUTOFMEMORY,
    }
}

extern "system" fn set_unknown(this: nt_types::Ptr, key: nt_types::Ptr, p: nt_types::Ptr) -> u32 {
    let (this, key, p) = (nt_types::wide(this), nt_types::wide(key), nt_types::wide(p));
    put(this, key, Owned::Unknown(p))
}

extern "system" fn lock_store(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    com::cs_enter(field!(at(this), Obj.cs).addr());
    hr::S_OK
}

extern "system" fn unlock_store(this: nt_types::Ptr) -> u32 {
    let this = nt_types::wide(this);
    com::cs_leave(field!(at(this), Obj.cs).addr());
    hr::S_OK
}

extern "system" fn get_count(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let n = with(this, |s| s.items.len() as u32);
    ptr::write_u32(out, n);
    hr::S_OK
}

extern "system" fn get_item_by_index(
    this: nt_types::Ptr,
    index: u32,
    key_out: nt_types::Ptr,
    pv: nt_types::Ptr,
) -> u32 {
    let (this, key_out, pv) = (nt_types::wide(this), nt_types::wide(key_out), nt_types::wide(pv));
    with(this, |s| match s.items.get(index as usize) {
        Some((key, v)) => {
            if key_out != 0 {
                com::write_guid(key_out, key);
            }
            if pv != 0 { com::write_pv(pv, v) } else { hr::S_OK }
        }
        None => hr::E_INVALIDARG,
    })
}

extern "system" fn copy_all_items(this: nt_types::Ptr, dest: nt_types::Ptr) -> u32 {
    let (this, dest) = (nt_types::wide(this), nt_types::wide(dest));
    if dest == 0 {
        return hr::E_POINTER;
    }
    com::cs_enter(field!(at(this), Obj.cs).addr());
    let r = (|| {
        let r = ptr::call1(com::method(dest, 20), dest) as u32;
        if r != hr::S_OK {
            return r;
        }
        let n = count_of(this).unwrap_or(0);
        for i in 0..n {
            let mut key = [0u8; 16];
            let mut pv = [0u64; 3];
            let r = get_item_by_index(
                narrow(this),
                i as u32,
                narrow(ptr::addr_of(&mut key)),
                narrow(ptr::addr_of(&mut pv)),
            );
            if r != hr::S_OK {
                return r;
            }
            let r = ptr::call3(com::method(dest, 18), dest, ptr::addr_of(&mut key), ptr::addr_of(&mut pv)) as u32;
            com::clear_pv(ptr::addr_of(&mut pv));
            if r != hr::S_OK {
                return r;
            }
        }
        hr::S_OK
    })();
    com::cs_leave(field!(at(this), Obj.cs).addr());
    r
}

// ------------------------------------------------------------ IMFMediaType

extern "system" fn get_major_type(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    let mut key = MF_MT_MAJOR_TYPE;
    get_guid(narrow(this), narrow(ptr::addr_of(&mut key)), narrow(out))
}

/// Compressed unless MF_MT_ALL_SAMPLES_INDEPENDENT is set nonzero;
/// MF_MT_COMPRESSED plays no part (D1006, native run 50537807182). A NULL
/// `out` ends the process on Windows; here it is E_POINTER.
extern "system" fn is_compressed(this: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, out) = (nt_types::wide(this), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    let c = with(this, |s| !matches!(s.get(&MF_MT_ALL_SAMPLES_INDEPENDENT), Some(Owned::U32(v)) if *v != 0));
    ptr::write_u32(out, u32::from(c));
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
    let mut pv = [0u64; 3];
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
        com::clear_pv(ptr::addr_of(&mut pv));
    }
    eq
}

/// IsEqual: the `MF_MEDIATYPE_EQUAL_*` flags that hold, S_OK when all do.
/// Format data compares every item but the user data (inferred).
extern "system" fn is_equal(this: nt_types::Ptr, other: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (this, other, out) = (nt_types::wide(this), nt_types::wide(other), nt_types::wide(out));
    if out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u32(out, 0);
    if other == 0 {
        return hr::E_INVALIDARG;
    }
    let mut flags = 0;
    let major = guid_of(this, MF_MT_MAJOR_TYPE);
    if major.is_some() && major == guid_of(other, MF_MT_MAJOR_TYPE) {
        flags |= equal::MAJOR_TYPES;
        let sub = guid_of(this, MF_MT_SUBTYPE);
        if sub.is_some() && sub == guid_of(other, MF_MT_SUBTYPE) {
            flags |= equal::FORMAT_TYPES;
        }
        if format_data_equal(this, other) {
            flags |= equal::FORMAT_DATA;
        }
        if item_equal(this, other, MF_MT_USER_DATA) {
            flags |= equal::FORMAT_USER_DATA;
        }
    }
    ptr::write_u32(out, flags);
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
extern "system" fn get_representation(_this: nt_types::Ptr, _guid: nt_types::Ptr, _out: nt_types::Ptr) -> u32 {
    no_representation()
}

#[cfg(target_arch = "x86")]
extern "system" fn get_representation(
    _this: nt_types::Ptr,
    _g0: u32,
    _g1: u32,
    _g2: u32,
    _g3: u32,
    _out: nt_types::Ptr,
) -> u32 {
    no_representation()
}

fn no_representation() -> u32 {
    com::once(2, &[b"mfplat: IMFMediaType::GetRepresentation has no representation yet (D1002)"]);
    hr::MF_E_UNSUPPORTED_REPRESENTATION
}

/// `HRESULT FreeRepresentation(GUID, LPVOID)`, as [`get_representation`].
#[cfg(not(target_arch = "x86"))]
extern "system" fn free_representation(_this: nt_types::Ptr, _guid: nt_types::Ptr, _rep: nt_types::Ptr) -> u32 {
    hr::MF_E_UNSUPPORTED_REPRESENTATION
}

#[cfg(target_arch = "x86")]
extern "system" fn free_representation(
    _this: nt_types::Ptr,
    _g0: u32,
    _g1: u32,
    _g2: u32,
    _g3: u32,
    _rep: nt_types::Ptr,
) -> u32 {
    hr::MF_E_UNSUPPORTED_REPRESENTATION
}
