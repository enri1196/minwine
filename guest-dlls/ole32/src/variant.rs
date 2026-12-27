//! PROPVARIANTs in the program's memory, and the values of a property set
//! (`ole_core::propset::Value`) made from and into them (D1318, D1482).

use com::bstr::{self, Header};
use com::hr;
use com::propvariant as pv;
use guest_common::com::{Com, IUnknown};
use guest_common::field;
use guest_common::handle::Handle;
use nt_types::abi::{ClipData, Guid, PropVariant, SafeArray, SafeArrayBound, VersionedStream};
use ole_core::propset::{Codec, Text, UNSUPPORTED, Value, vt, width};

use crate::base::{
    self, HEAP, Vector, Wide, copied, handed, place, push, task_bytes, task_text, to_bytes, to_units, touch,
};
use crate::imports::{self as k, CoTaskBlock, HeapBlock, ProcessHeap, RwLock};
use crate::ptr::{FnPtr, GuestPtr, GuestSlice, read_bytes_into, start_of, write_bytes};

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

/// Where the streams and storages of a property set are kept. Which of the two
/// one is, its type says.
pub trait Elements {
    /// Keep a copy of the stream or storage `from` (NULL: an empty one);
    /// its name.
    fn keep(&self, t: u16, from: GuestPtr<IUnknown>) -> Result<Vector<u16>, u32>;
    fn open(&self, t: u16, name: &[u16]) -> Result<Com<IUnknown>, u32>;
}

/// A set without any.
#[derive(Debug)]
pub struct NoElements;

impl Elements for NoElements {
    fn keep(&self, _t: u16, _from: GuestPtr<IUnknown>) -> Result<Vector<u16>, u32> {
        Err(hr::STG_E_PROPSETMISMATCHED)
    }
    fn open(&self, _t: u16, _name: &[u16]) -> Result<Com<IUnknown>, u32> {
        Err(hr::STG_E_PROPSETMISMATCHED)
    }
}

/// Where the variant's value is: of the type its `vt` says.
fn value_at(v: GuestPtr<PropVariant>) -> GuestPtr<u8> {
    field!(v, PropVariant.value).cast()
}

// ------------------------------------------------------------ out of the program's memory

/// The program's `n` bytes at `p`, copied.
fn bytes_at(p: GuestPtr<u8>, n: u64) -> Result<Vector<u8>, u32> {
    if p.is_null() && n != 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let n = usize::try_from(n).map_err(|_| hr::E_OUTOFMEMORY)?;
    touch(GuestSlice::new(p, n));
    let mut v = base::zeroed(n)?;
    read_bytes_into(p, &mut v);
    Ok(v)
}

/// The program's ANSI text at `p`, without its NUL.
fn ansi_at(p: GuestPtr<u8>) -> Result<Vector<u8>, u32> {
    let mut v = Vector::new_in(HEAP);
    // A bad one faults here.
    let len = (0..).take_while(|&i| p.add(i).read() != 0).count();
    v.try_reserve_exact(len).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut at = p;
    loop {
        match at.read() {
            0 => return Ok(v),
            c => push(&mut v, c)?,
        }
        at = at.add(1);
    }
}

/// The units of the `BSTR` `p`, as many as it says it has.
fn bstr_at(p: GuestPtr<u16>) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    if !p.is_null() {
        let header = GuestPtr::<Header>::new(p.addr() - bstr::HEADER);
        let len = field!(header, Header.byte_len).read();
        touch(GuestSlice::new(p.cast(), len as usize / 2 * 2));
        GuestSlice::new(p, len as usize / 2).iter().try_for_each(|c| push(&mut v, c))?;
    }
    Ok(v)
}

/// The value of type `t` whose own bytes are at `p`: of an element of a
/// vector or array, or of a variant's value.
fn element(t: u16, p: GuestPtr<u8>, depth: u32) -> Result<Val, u32> {
    Ok(match t {
        vt::BSTR => Value::Wide(t, bstr_at(p.cast::<GuestPtr<u16>>().read())?),
        vt::LPWSTR => {
            let text = p.cast::<GuestPtr<u16>>().read();
            Value::Wide(t, if text.is_null() { copied(&[])? } else { base::text(text)? })
        }
        vt::LPSTR => {
            let text = p.cast::<GuestPtr<u8>>().read();
            Value::Ansi(if text.is_null() { copied(&[])? } else { ansi_at(text)? })
        }
        vt::CF => {
            let c = p.cast::<ClipData>().read();
            let n = c.size.checked_sub(4).ok_or(hr::STG_E_INVALIDPARAMETER)?;
            Value::Clip(c.clip_fmt as u32, bytes_at(GuestPtr::new(nt_types::wide(c.clip_data)), u64::from(n))?)
        }
        vt::VARIANT => value_of(p.cast(), &NoElements, depth + 1)?,
        _ => {
            let n = width(t).ok_or(UNSUPPORTED)?;
            let mut b = [0; 16];
            read_bytes_into(p, &mut b[..n]);
            if t == vt::DECIMAL {
                // The first word is the variant's type.
                b[..2].fill(0);
            }
            Value::Fixed(t, b)
        }
    })
}

/// How far an element of type `t` reaches from its start.
fn reach(t: u16) -> Option<u64> {
    match t {
        vt::BSTR => Some(size_of::<nt_types::Ptr>() as u64),
        vt::VARIANT => Some(pv::SIZE),
        _ => width(t).map(|n| n as u64),
    }
}

/// `n` elements of type `t`, `stride` bytes apart.
fn elements(t: u16, p: GuestPtr<u8>, n: u64, stride: u64, depth: u32) -> Result<Vector<Val>, u32> {
    if p.is_null() && n != 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let mut v = Vector::new_in(HEAP);
    for i in 0..n {
        push(&mut v, element(t, p.add((i * stride) as usize), depth)?)?;
    }
    Ok(v)
}

/// The plan for a type a property set may hold: no array of 64-bit integers or
/// of records ([MS-OLEPS] 2.15).
fn stored(t: u16) -> Option<pv::Plan> {
    pv::plan(t).filter(|plan| match plan {
        pv::Plan::SafeArray => !matches!(t & 0xFFF, pv::VT_I8 | pv::VT_UI8 | pv::VT_RECORD),
        _ => t & pv::VT_BYREF == 0,
    })
}

const VT_DISPATCH: u16 = 9;
const VT_UNKNOWN: u16 = 13;
const ERROR_INVALID_DATA: u32 = 13;

/// The value of the variant at `var`, whose type and value are read once. A
/// type no property set holds is `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`.
pub fn value_of(var: GuestPtr<PropVariant>, places: &dyn Elements, depth: u32) -> Result<Val, u32> {
    let mut v = var.read();
    let t = v.vt;
    // An object has another error (run r1 for `VT_DISPATCH`; that
    // `VT_UNKNOWN` answers the same is inferred).
    if matches!(t, VT_DISPATCH | VT_UNKNOWN) {
        return Err(hr::from_win32(ERROR_INVALID_DATA));
    }
    let plan = stored(t).filter(|_| depth <= MAX_DEPTH).ok_or(UNSUPPORTED)?;
    let count = nt_types::wide(v.value) as u32;
    let data = GuestPtr::<u8>::new(nt_types::wide(v.data));
    let pointer = GuestPtr::<u8>::new(nt_types::wide(v.value));
    let e = t & 0xFFF;
    Ok(match plan {
        pv::Plan::Vector { size, .. } => Value::Vector(e, elements(e, data, u64::from(count), size, depth)?),
        pv::Plan::SafeArray => array_of(e, pointer.cast(), depth)?,
        pv::Plan::Blob => Value::Blob(t, bytes_at(data, u64::from(count))?),
        _ => match t {
            vt::EMPTY | vt::NULL => Value::None(t),
            vt::CLSID | vt::CF if pointer.is_null() => return Err(hr::STG_E_INVALIDPARAMETER),
            vt::CLSID | vt::CF => element(t, pointer, depth)?,
            vt::DECIMAL => element(t, GuestPtr::of(&mut v).cast(), depth)?,
            vt::STREAM | vt::STORAGE | vt::STREAMED_OBJECT | vt::STORED_OBJECT => {
                Value::Element(t, [0; 16], places.keep(t, pointer.cast())?)
            }
            vt::VERSIONED_STREAM => {
                let v = if pointer.is_null() { VersionedStream::default() } else { pointer.cast().read() };
                let stream = GuestPtr::new(nt_types::wide(v.stream));
                Value::Element(t, v.guid_version.to_bytes(), places.keep(t, stream)?)
            }
            _ => element(t, value_at(GuestPtr::of(&mut v)), depth)?,
        },
    })
}

/// The SAFEARRAY at `array`; its descriptor has the last dimension first
/// (D321), the value the first.
fn array_of(t: u16, array: GuestPtr<SafeArray>, depth: u32) -> Result<Val, u32> {
    if array.is_null() {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let a = array.read();
    let stride = u64::from(a.element_size);
    // Elements smaller than their type would be read past the array's end.
    if reach(t).is_none_or(|reach| stride < reach) {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let stored = GuestSlice::new(field!(array, SafeArray.bounds).cast::<SafeArrayBound>(), a.dims.into());
    let (mut bounds, mut n) = (Vector::new_in(HEAP), 1u64);
    for i in (0..stored.len()).rev() {
        let b = stored.get(i);
        push(&mut bounds, (b.elements, b.lbound))?;
        n = n.checked_mul(u64::from(b.elements)).ok_or(hr::STG_E_INVALIDPARAMETER)?;
    }
    let v = elements(t, GuestPtr::new(nt_types::wide(a.data)), n, stride, depth)?;
    Ok(Value::Array(t, bounds, v))
}

// ------------------------------------------------------------ into the program's memory

/// The program's `BSTR` of `s`.
fn new_bstr(s: &[u16]) -> Result<GuestPtr<u16>, u32> {
    let len = u32::try_from(2 * s.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    let b = bstr::block_size(u64::from(len)).and_then(HeapBlock::new).ok_or(hr::E_OUTOFMEMORY)?;
    let block = GuestPtr::<u8>::new(b.into_raw());
    field!(block.cast::<Header>(), Header.byte_len).write(len);
    let text = block.add(bstr::HEADER as usize).cast::<u16>();
    GuestSlice::new(text, s.len()).copy_from(s);
    text.add(s.len()).write(0);
    Ok(text)
}

/// Write the bytes a value of `v`'s type has in a vector or array at `p`.
fn put_element(v: &Val, p: GuestPtr<u8>) -> Result<(), u32> {
    match v {
        Value::Wide(vt::BSTR, s) => p.cast().write(new_bstr(s)?),
        Value::Wide(_, s) => p.cast().write(handed::<u16>(task_text(s)?)),
        Value::Ansi(s) => {
            let mut s = copied(s)?;
            push(&mut s, 0)?;
            p.cast().write(handed::<u8>(task_bytes(&s)?));
        }
        Value::Clip(tag, b) => {
            let size = u32::try_from(b.len() + 4).map_err(|_| hr::E_OUTOFMEMORY)?;
            let clip_data = handed::<u8>(task_bytes(b)?).arg();
            p.cast().write(ClipData { size, clip_fmt: *tag as i32, clip_data });
        }
        Value::Fixed(t, b) => write_bytes(p, &b[..width(*t).unwrap_or(0)]),
        _ => return Err(UNSUPPORTED),
    }
    Ok(())
}

fn put_elements(t: u16, v: &[Val], p: GuestPtr<u8>, stride: u64) -> Result<(), u32> {
    for (i, e) in v.iter().enumerate() {
        let p = p.add(i * stride as usize);
        if t == vt::VARIANT { put(e, p.cast(), &NoElements)? } else { put_element(e, p)? }
    }
    Ok(())
}

/// A block for a `T` of the program's.
fn task_block<T>() -> Result<CoTaskBlock, u32> {
    CoTaskBlock::new(size_of::<T>() as u64).ok_or(hr::E_OUTOFMEMORY)
}

/// Write `v` as a variant at `var`, whose old bytes are not looked at. After
/// a failure what is there may be cleared.
fn put(v: &Val, var: GuestPtr<PropVariant>, places: &dyn Elements) -> Result<(), u32> {
    let mut out = PropVariant { vt: v.vt(), ..Default::default() };
    var.write(out);
    let set = |value: GuestPtr<u8>| field!(var, PropVariant.value).write(value.arg());
    match v {
        Value::None(_) => {}
        // The type is in the DECIMAL's first word.
        Value::Fixed(vt::DECIMAL, b) => write_bytes(var.cast::<u8>().add(2), &b[2..]),
        Value::Fixed(vt::CLSID, b) => set(handed(task_bytes(b)?)),
        Value::Clip(..) => {
            let c = task_block::<ClipData>()?;
            put_element(v, place(&c))?;
            set(handed(c));
        }
        Value::Blob(_, b) => {
            let n = u32::try_from(b.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            out.data = if b.is_empty() { 0 } else { handed::<u8>(task_bytes(b)?).arg() };
            out.value = nt_types::narrow(u64::from(n));
            var.write(out);
        }
        Value::Element(vt::VERSIONED_STREAM, guid, name) => {
            let stream = places.open(vt::VERSIONED_STREAM, name)?;
            let m = task_block::<VersionedStream>()?;
            let versioned = VersionedStream { guid_version: Guid::from_bytes(*guid), stream: stream.into_raw().arg() };
            place(&m).write(versioned);
            set(handed(m));
        }
        Value::Element(t, _, name) => set(places.open(*t, name)?.into_raw().cast()),
        Value::Vector(t, list) => {
            let Some(pv::Plan::Vector { size, .. }) = pv::plan(v.vt()) else { return Err(UNSUPPORTED) };
            let n = u32::try_from(list.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
            let m = CoTaskBlock::new_zeroed((u64::from(n) * size).max(1)).ok_or(hr::E_OUTOFMEMORY)?;
            let first = handed::<u8>(m);
            (out.value, out.data) = (nt_types::narrow(u64::from(n)), first.arg());
            var.write(out);
            put_elements(*t, list, first, size)?;
        }
        Value::Array(t, bounds, list) => {
            if stored(v.vt()).is_none() {
                return Err(UNSUPPORTED);
            }
            let array = new_array(*t, bounds)?;
            set(array.cast());
            let made = array.read();
            put_elements(*t, list, GuestPtr::new(nt_types::wide(made.data)), u64::from(made.element_size))?;
        }
        _ => put_element(v, value_at(var))?,
    }
    Ok(())
}

type SafeArrayCreate = extern "system" fn(u16, u32, GuestPtr<SafeArrayBound>) -> GuestPtr<SafeArray>;

/// oleaut32's `SafeArrayCreate`: ole32 does not import oleaut32, which is
/// loaded for the first SAFEARRAY read from a property set and stays.
fn safe_array_create() -> Result<FnPtr<SafeArrayCreate>, u32> {
    static CREATE: RwLock<FnPtr<SafeArrayCreate>> = RwLock::new(FnPtr::null());
    let known = *CREATE.read();
    if !known.is_null() {
        return Ok(known);
    }
    // Its `DllMain` runs here, with no lock of ours.
    let module = k::LoadLibraryExW(Wide::from_str("oleaut32.dll")?.ptr(), Handle::NULL, 0);
    if module.is_null() {
        return Err(hr::CO_E_DLLNOTFOUND);
    }
    let found = FnPtr::new(k::GetProcAddress(module, start_of(c"SafeArrayCreate".to_bytes_with_nul())));
    if found.is_null() {
        return Err(hr::CO_E_DLLNOTFOUND);
    }
    *CREATE.write() = found;
    Ok(found)
}

/// A new SAFEARRAY for elements of type `t`; the first dimension's bound is
/// the first.
fn new_array(t: u16, bounds: &[(u32, i32)]) -> Result<GuestPtr<SafeArray>, u32> {
    let mut b = Vector::new_in(HEAP);
    for &(elements, lbound) in bounds {
        push(&mut b, SafeArrayBound { elements, lbound })?;
    }
    let create = safe_array_create()?.get().ok_or(hr::CO_E_DLLNOTFOUND)?;
    let array = create.call((t, b.len() as u32, start_of(&b)));
    if array.is_null() { Err(hr::E_OUTOFMEMORY) } else { Ok(array) }
}

/// Give `v` to the program in the PROPVARIANT at `out`; after a failure that
/// is `VT_EMPTY`.
pub fn give(v: &Val, out: GuestPtr<PropVariant>, places: &dyn Elements) -> Result<(), u32> {
    put(v, out, places).inspect_err(|_| {
        k::PropVariantClear(out);
    })
}

/// `HRESULT FreePropVariantArray(ULONG cVariants, PROPVARIANT *rgvars)`:
/// clears them all; `STG_E_INVALIDPARAMETER` when one had no valid type.
#[unsafe(no_mangle)]
pub extern "system" fn FreePropVariantArray(n: u32, vars: GuestPtr<PropVariant>) -> u32 {
    let mut r = hr::S_OK;
    if !vars.is_null() {
        for i in 0..n as usize {
            if k::PropVariantClear(vars.add(i)) != hr::S_OK {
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
    fn keep(&self, _t: u16, _from: GuestPtr<IUnknown>) -> Result<Vector<u16>, u32> {
        self.n.set(self.n.get() + 1);
        crate::propset::element_name(self.id)
    }
    fn open(&self, _t: u16, _name: &[u16]) -> Result<Com<IUnknown>, u32> {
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
    var: GuestPtr<PropVariant>,
    codepage: u16,
    prop: GuestPtr<u8>,
    size: GuestPtr<u32>,
    id: u32,
    _reserved: u8,
    indirect: GuestPtr<u32>,
) -> GuestPtr<u8> {
    let convert = || {
        if var.is_null() || size.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let places = Counted { id, n: 0.into() };
        let v = value_of(var, &places, 0)?;
        let mut b = Vector::new_in(HEAP);
        Codec { a: &HEAP, text: &System, codepage }.write(&mut b, &v)?;
        let room = size.read() as usize;
        size.write(b.len() as u32);
        if prop.is_null() || room < b.len() {
            return Ok(GuestPtr::null());
        }
        write_bytes(prop, &b);
        if !indirect.is_null() {
            indirect.write(indirect.read() + places.n.get());
        }
        Ok(prop)
    };
    let r = convert();
    r.unwrap_or_else(|_| {
        const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;
        k::RaiseException(STATUS_INVALID_PARAMETER, 0, 0, GuestPtr::null());
        GuestPtr::null()
    })
}
