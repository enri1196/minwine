//! PROPVARIANTs in the program's memory, and the values of a property set
//! (`ole_core::propset::Value`) made from and into them (D1318).

use com::bstr::{self, Header};
use com::hr;
use com::propvariant as pv;
use guest_common::field;
use guest_common::object::Com;
use nt_types::Ptr;
use nt_types::abi::{ClipData, Guid, PropVariant, SafeArray, SafeArrayBound, VersionedStream};
use ole_core::propset::{Codec, Text, UNSUPPORTED, Value, vt, width};

use crate::base::{self, HEAP, Vector, copied, push, to_bytes, to_units};
use crate::imports::{self as k, CoTaskBlock, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, addr_of};

pub const SIZE: u64 = pv::SIZE;
type Val = Value<ProcessHeap>;

/// How deep vectors of variants go in a call; deeper ones are refused.
const MAX_DEPTH: u32 = 8;

/// The system's code page conversions.
#[derive(Debug)]
pub struct System;

impl Text<ProcessHeap> for System {
    fn wide(&self, cp: u16, bytes: &[u8]) -> Result<Vector<u16>, u32> {
        to_units(u32::from(cp), bytes)
    }
    fn bytes(&self, cp: u16, units: &[u16]) -> Result<Vector<u8>, u32> {
        to_bytes(u32::from(cp), units)
    }
    fn ansi(&self) -> u16 {
        k::GetACP() as u16
    }
}

/// Where the streams and storages of a property set are kept.
pub trait Elements {
    /// Keep a copy of the stream or storage at `from` (0: an empty one);
    /// its name.
    fn keep(&self, t: u16, from: u64) -> Result<Vector<u16>, u32>;
    fn open(&self, t: u16, name: &[u16]) -> Result<Com, u32>;
}

/// A set without any.
#[derive(Debug)]
pub struct NoElements;

impl Elements for NoElements {
    fn keep(&self, _t: u16, _from: u64) -> Result<Vector<u16>, u32> {
        Err(hr::STG_E_PROPSETMISMATCHED)
    }
    fn open(&self, _t: u16, _name: &[u16]) -> Result<Com, u32> {
        Err(hr::STG_E_PROPSETMISMATCHED)
    }
}

fn at(p: u64) -> GuestPtr<PropVariant> {
    GuestPtr::new(p)
}

/// Where the variant's value is.
fn value_at(p: u64) -> u64 {
    field!(at(p), PropVariant.value).addr()
}

fn read_bytes(p: u64, n: u64) -> Result<Vector<u8>, u32> {
    if p == 0 && n != 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let mut v = base::zeroed(usize::try_from(n).map_err(|_| hr::E_OUTOFMEMORY)?)?;
    ptr::copy(v.as_mut_ptr() as u64, p, n);
    Ok(v)
}

/// The value of type `t` whose own bytes are at `p`: of an element of a
/// vector or array, or of a variant's value.
fn element(t: u16, p: u64, depth: u32) -> Result<Val, u32> {
    Ok(match t {
        vt::BSTR => {
            let p = ptr::read_ptr(p);
            let len =
                if p == 0 { 0 } else { field!(GuestPtr::<Header>::new(p - bstr::HEADER), Header.byte_len).read() };
            let mut v = Vector::new_in(HEAP);
            for c in base::array::<u16>(p, len as usize / 2).iter() {
                push(&mut v, c)?;
            }
            Value::Wide(t, v)
        }
        vt::LPWSTR => match ptr::read_ptr(p) {
            0 => Value::Wide(t, copied(&[])?),
            p => Value::Wide(t, base::text(p)?),
        },
        vt::LPSTR => match ptr::read_ptr(p) {
            0 => Value::Ansi(copied(&[])?),
            p => Value::Ansi(read_bytes(p, ptr::strlen(p) as u64)?),
        },
        vt::CF => {
            let c = GuestPtr::<ClipData>::new(p).read();
            let n = c.size.checked_sub(4).ok_or(hr::STG_E_INVALIDPARAMETER)?;
            Value::Clip(c.clip_fmt as u32, read_bytes(nt_types::wide(c.clip_data), u64::from(n))?)
        }
        vt::VARIANT => value_of(p, &NoElements, depth + 1)?,
        _ => {
            let n = width(t).ok_or(UNSUPPORTED)?;
            let mut b = [0; 16];
            ptr::copy(b.as_mut_ptr() as u64, p, n as u64);
            if t == vt::DECIMAL {
                // The first word is the variant's type.
                b[..2].fill(0);
            }
            Value::Fixed(t, b)
        }
    })
}

fn elements(t: u16, p: u64, n: u64, stride: u64, depth: u32) -> Result<Vector<Val>, u32> {
    if p == 0 && n != 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let mut v = Vector::new_in(HEAP);
    for i in 0..n {
        push(&mut v, element(t, p + i * stride, depth)?)?;
    }
    Ok(v)
}

const VT_DISPATCH: u16 = 9;
const VT_UNKNOWN: u16 = 13;
const ERROR_INVALID_DATA: u32 = 13;

/// The value of the variant at `p`. A type no property set holds is
/// `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`.
pub fn value_of(p: u64, places: &dyn Elements, depth: u32) -> Result<Val, u32> {
    let t = field!(at(p), PropVariant.vt).read();
    // An object has another error (run r1 for `VT_DISPATCH`; that
    // `VT_UNKNOWN` answers the same is inferred).
    if matches!(t, VT_DISPATCH | VT_UNKNOWN) {
        return Err(hr::from_win32(ERROR_INVALID_DATA));
    }
    let plan = pv::plan(t).filter(|_| depth <= MAX_DEPTH && t & pv::VT_BYREF == 0).ok_or(UNSUPPORTED)?;
    let count = u64::from(field!(at(p), PropVariant.value).cast::<u32>().read());
    let data = nt_types::wide(field!(at(p), PropVariant.data).read());
    let pointer = || ptr::read_ptr(value_at(p));
    let e = t & 0xFFF;
    Ok(match plan {
        pv::Plan::Vector { size, .. } => Value::Vector(e, elements(e, data, count, size, depth)?),
        pv::Plan::SafeArray => array_of(e, pointer(), depth)?,
        pv::Plan::Blob => Value::Blob(t, read_bytes(data, count)?),
        _ => match t {
            vt::EMPTY | vt::NULL => Value::None(t),
            vt::CLSID | vt::CF if pointer() == 0 => return Err(hr::STG_E_INVALIDPARAMETER),
            vt::CLSID | vt::CF => element(t, pointer(), depth)?,
            vt::DECIMAL => element(t, p, depth)?,
            vt::STREAM | vt::STORAGE | vt::STREAMED_OBJECT | vt::STORED_OBJECT => {
                Value::Element(t, [0; 16], places.keep(t, pointer())?)
            }
            vt::VERSIONED_STREAM => {
                let v = match pointer() {
                    0 => VersionedStream::default(),
                    p => GuestPtr::<VersionedStream>::new(p).read(),
                };
                Value::Element(t, v.guid_version.to_bytes(), places.keep(t, nt_types::wide(v.stream))?)
            }
            _ => element(t, value_at(p), depth)?,
        },
    })
}

fn bound(i: u16) -> u64 {
    core::mem::offset_of!(SafeArray, bounds) as u64 + u64::from(i) * size_of::<SafeArrayBound>() as u64
}

/// The SAFEARRAY at `p`; its descriptor has the last dimension first
/// (D321), the value the first.
fn array_of(t: u16, p: u64, depth: u32) -> Result<Val, u32> {
    if p == 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let a = GuestPtr::<SafeArray>::new(p).read();
    let (mut bounds, mut n) = (Vector::new_in(HEAP), 1u64);
    for i in (0..a.dims).rev() {
        let b = GuestPtr::<SafeArrayBound>::new(p + bound(i)).read();
        push(&mut bounds, (b.elements, b.lbound))?;
        n = n.checked_mul(u64::from(b.elements)).ok_or(hr::STG_E_INVALIDPARAMETER)?;
    }
    let v = elements(t, nt_types::wide(a.data), n, u64::from(a.element_size), depth)?;
    Ok(Value::Array(t, bounds, v))
}

// ------------------------------------------------------------ into the program's memory

fn task_bytes(b: &[u8]) -> Result<u64, u32> {
    let m = CoTaskBlock::new(b.len().max(1) as u64).ok_or(hr::E_OUTOFMEMORY)?;
    ptr::copy(m.addr(), b.as_ptr() as u64, b.len() as u64);
    Ok(m.into_raw())
}

fn new_bstr(s: &[u16]) -> Result<u64, u32> {
    let len = u32::try_from(2 * s.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    let b = bstr::block_size(u64::from(len)).and_then(HeapBlock::new).ok_or(hr::E_OUTOFMEMORY)?;
    field!(GuestPtr::<Header>::new(b.addr()), Header.byte_len).write(len);
    let q = b.addr() + bstr::HEADER;
    let to = base::array::<u16>(q, s.len() + 1);
    s.iter().chain(&[0]).enumerate().for_each(|(i, c)| to.set(i, *c));
    Ok(b.into_raw() + bstr::HEADER)
}

/// Write the bytes a value of `v`'s type has in a vector or array at `p`.
fn put_element(v: &Val, p: u64) -> Result<(), u32> {
    match v {
        Value::Wide(vt::BSTR, s) => ptr::write_ptr(p, new_bstr(s)?),
        Value::Wide(_, s) => ptr::write_ptr(p, base::task_text(s)?),
        Value::Ansi(s) => {
            let mut s = copied(s)?;
            push(&mut s, 0)?;
            ptr::write_ptr(p, task_bytes(&s)?);
        }
        Value::Clip(tag, b) => {
            let size = u32::try_from(b.len() + 4).map_err(|_| hr::E_OUTOFMEMORY)?;
            let data = nt_types::narrow(task_bytes(b)?);
            GuestPtr::<ClipData>::new(p).write(ClipData { size, clip_fmt: *tag as i32, clip_data: data });
        }
        Value::Fixed(t, b) => ptr::copy(p, b.as_ptr() as u64, width(*t).unwrap_or(0) as u64),
        _ => return Err(UNSUPPORTED),
    }
    Ok(())
}

fn put_elements(t: u16, v: &[Val], p: u64, stride: u64) -> Result<(), u32> {
    for (i, e) in v.iter().enumerate() {
        let p = p + i as u64 * stride;
        if t == vt::VARIANT { put(e, p, &NoElements)? } else { put_element(e, p)? }
    }
    Ok(())
}

/// Write `v` as a variant at `p`, whose old bytes are not looked at. After
/// a failure what is there may be cleared.
fn put(v: &Val, p: u64, places: &dyn Elements) -> Result<(), u32> {
    let mut out = PropVariant { vt: v.vt(), ..Default::default() };
    at(p).write(out);
    let set = |value: u64| ptr::write_ptr(value_at(p), value);
    match v {
        Value::None(_) => {}
        Value::Fixed(vt::DECIMAL, b) => {
            // The type is in the DECIMAL's first word.
            ptr::copy(p + 2, b[2..].as_ptr() as u64, 14);
        }
        Value::Fixed(vt::CLSID, b) => set(task_bytes(b)?),
        Value::Clip(..) => {
            let c = CoTaskBlock::new(size_of::<ClipData>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
            put_element(v, c.addr())?;
            set(c.into_raw());
        }
        Value::Blob(_, b) => {
            let n = u32::try_from(b.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            out.data = nt_types::narrow(if b.is_empty() { 0 } else { task_bytes(b)? });
            out.value = nt_types::narrow(u64::from(n));
            at(p).write(out);
        }
        Value::Element(vt::VERSIONED_STREAM, guid, name) => {
            let stream = places.open(vt::VERSIONED_STREAM, name)?;
            let m = CoTaskBlock::new(size_of::<VersionedStream>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
            let stream = nt_types::narrow(stream.into_raw());
            GuestPtr::new(m.addr()).write(VersionedStream { guid_version: Guid::from_bytes(*guid), stream });
            set(m.into_raw());
        }
        Value::Element(t, _, name) => set(places.open(*t, name)?.into_raw()),
        Value::Vector(t, list) => {
            let Some(pv::Plan::Vector { size, .. }) = pv::plan(v.vt()) else { return Err(UNSUPPORTED) };
            let n = u32::try_from(list.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            let bytes = u64::from(n) * size;
            let m = CoTaskBlock::new(bytes.max(1)).ok_or(hr::E_OUTOFMEMORY)?;
            ptr::fill(m.addr(), bytes, 0);
            let first = m.into_raw();
            (out.value, out.data) = (nt_types::narrow(u64::from(n)), nt_types::narrow(first));
            at(p).write(out);
            put_elements(*t, list, first, size)?;
        }
        Value::Array(t, bounds, list) => {
            if pv::plan(v.vt()).is_none() {
                return Err(UNSUPPORTED);
            }
            let mut b = Vector::new_in(HEAP);
            for &(elements, lbound) in bounds {
                push(&mut b, SafeArrayBound { elements, lbound })?;
            }
            let create = oleaut32_proc(b"SafeArrayCreate\0").ok_or(hr::CO_E_DLLNOTFOUND)?;
            let a = ptr::call3(create, u64::from(*t), b.len() as u64, b.as_mut_ptr() as u64);
            if a == 0 {
                return Err(hr::E_OUTOFMEMORY);
            }
            set(a);
            let made = GuestPtr::<SafeArray>::new(a).read();
            put_elements(*t, list, nt_types::wide(made.data), u64::from(made.element_size))?;
        }
        _ => put_element(v, value_at(p))?,
    }
    Ok(())
}

/// oleaut32's export `name` (with its NUL): ole32 does not import oleaut32,
/// which is loaded at the first SAFEARRAY read from a property set.
fn oleaut32_proc(name: &[u8]) -> Option<u64> {
    let mut dll = [0u16; 13];
    for (d, c) in dll.iter_mut().zip("oleaut32.dll".encode_utf16()) {
        *d = c;
    }
    let m = k::LoadLibraryExW(addr_of(&mut dll), 0, 0);
    let p = if m == 0 { 0 } else { k::GetProcAddress(m, name.as_ptr() as u64) };
    (p != 0).then_some(p)
}

/// Give `v` to the program in the PROPVARIANT at `p`; after a failure that
/// is `VT_EMPTY`.
pub fn give(v: &Val, p: u64, places: &dyn Elements) -> Result<(), u32> {
    put(v, p, places).inspect_err(|_| {
        k::PropVariantClear(p);
    })
}

/// Mark `n` PROPVARIANTs at `p` as `VT_EMPTY` without freeing anything.
pub fn blank(p: u64, n: u64) {
    ptr::fill(p, n * SIZE, 0);
}

/// `HRESULT FreePropVariantArray(ULONG cVariants, PROPVARIANT *rgvars)`:
/// clears them all; `STG_E_INVALIDPARAMETER` when one had no valid type.
#[unsafe(no_mangle)]
pub extern "system" fn FreePropVariantArray(n: u32, vars: Ptr) -> u32 {
    let vars = nt_types::wide(vars);
    let mut r = hr::S_OK;
    if vars != 0 {
        for i in 0..u64::from(n) {
            if k::PropVariantClear(vars + i * SIZE) != hr::S_OK {
                r = hr::STG_E_INVALIDPARAMETER;
            }
        }
    }
    r
}

/// A property's stream or storage is only counted and named; the caller
/// keeps it.
struct Counted {
    id: u32,
    n: core::cell::Cell<u32>,
}

impl Elements for Counted {
    fn keep(&self, _t: u16, _from: u64) -> Result<Vector<u16>, u32> {
        self.n.set(self.n.get() + 1);
        crate::propset::element_name(self.id)
    }
    fn open(&self, _t: u16, _name: &[u16]) -> Result<Com, u32> {
        Err(hr::STG_E_PROPSETMISMATCHED)
    }
}

/// `SERIALIZEDPROPERTYVALUE *StgConvertVariantToProperty(const PROPVARIANT
/// *pvar, USHORT CodePage, SERIALIZEDPROPERTYVALUE *pprop, ULONG *pcb,
/// PROPID pid, BOOLEAN fReserved, ULONG *pcIndirect)`: the property's bytes
/// at `pprop`, and their number in `*pcb`. Without `pprop`, or with too
/// little room in it, only the number, and NULL (inferred). A variant that
/// is no property raises `STATUS_INVALID_PARAMETER` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn StgConvertVariantToProperty(
    var: Ptr,
    codepage: u16,
    prop: Ptr,
    size: Ptr,
    id: u32,
    _reserved: u8,
    indirect: Ptr,
) -> Ptr {
    let (var, to, size, indirect) =
        (nt_types::wide(var), nt_types::wide(prop), nt_types::wide(size), nt_types::wide(indirect));
    let convert = || {
        if var == 0 || size == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let places = Counted { id, n: 0.into() };
        let v = value_of(var, &places, 0)?;
        let mut b = Vector::new_in(HEAP);
        Codec { a: &HEAP, text: &System, codepage }.write(&mut b, &v)?;
        let room = ptr::read_u32(size) as usize;
        ptr::write_u32(size, b.len() as u32);
        if to == 0 || room < b.len() {
            return Ok(0);
        }
        ptr::copy(to, b.as_ptr() as u64, b.len() as u64);
        if indirect != 0 {
            ptr::write_u32(indirect, ptr::read_u32(indirect) + places.n.get());
        }
        Ok(prop)
    };
    let r = convert();
    r.unwrap_or_else(|_| {
        const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;
        k::RaiseException(STATUS_INVALID_PARAMETER, 0, 0, 0);
        0
    })
}
