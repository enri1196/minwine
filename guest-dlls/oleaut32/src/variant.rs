//! VARIANTs (D321, run r5's variant family; D1489): init, clear, copy, copy
//! through a reference, and `VariantChangeType(Ex)` over `convert.rs`.
//!
//! The program's VARIANT is read once, as a whole, and what is done is done with
//! that value: another thread may change the one in the program's memory, and so
//! may the program's own code, which runs when an object is released or copied.

use com::hr;
use com::variant::{self as cv, Val, vt};
use guest_common::com::{BStr, Com, IDispatch, IRecordInfo, IUnknown, Interface, Record};
use guest_common::field;
use guest_common::object::{Answer, OK, code};
use guest_common::ptr::{GuestPtr, Pod};
use nt_types::Ptr;
use nt_types::abi::{Decimal, SafeArray, Variant};

use crate::base::touch;
use crate::bstr::{self, Bstr};
use crate::convert::{self, How};
use crate::dispatch::{self, Failure};
use crate::imports::HeapBlock;
use crate::locale::{LOCALE_NOUSEROVERRIDE, LOCALE_USER_DEFAULT};
use crate::safearray::{self, Array};

const VARIANT_NOVALUEPROP: u16 = 0x1;
const VARIANT_ALPHABOOL: u16 = 0x2;
const VARIANT_NOUSEROVERRIDE: u16 = 0x4;
const VARIANT_CALENDAR_HIJRI: u16 = 0x8;
const VARIANT_LOCALBOOL: u16 = 0x10;
const VARIANT_CALENDAR_THAI: u16 = 0x20;
const VARIANT_USE_NLS: u16 = 0x80;

/// What a VARIANT's union has.
pub trait Arms {
    /// A pointer arm (`bstrVal`, `punkVal`, `parray`, `byref`): the union's
    /// first pointer, 4 bytes in i686 (D1127, D1133).
    fn pointer<T>(&self) -> GuestPtr<T>;
    /// `pRecInfo`, `VT_RECORD`'s second pointer.
    fn description(&self) -> GuestPtr<IRecordInfo>;
    /// `decVal`, which covers the first 16 bytes with `vt` in it.
    fn decimal(&self) -> Decimal;
}

impl Arms for Variant {
    fn pointer<T>(&self) -> GuestPtr<T> {
        GuestPtr::new(nt_types::wide(self.value as Ptr))
    }

    #[cfg(target_pointer_width = "64")]
    fn description(&self) -> GuestPtr<IRecordInfo> {
        GuestPtr::new(self.record_info)
    }

    #[cfg(target_pointer_width = "32")]
    fn description(&self) -> GuestPtr<IRecordInfo> {
        GuestPtr::new(self.value >> 32)
    }

    fn decimal(&self) -> Decimal {
        let [first, lo, hi] = self.reserved;
        Decimal {
            reserved: 0,
            scale: first as u8,
            sign: (first >> 8) as u8,
            hi: u32::from(hi) << 16 | u32::from(lo),
            lo: self.value,
        }
    }
}

/// A VARIANT with the bits of a value, or a pointer, of type `t`.
pub fn with_bits(t: u16, value: u64) -> Variant {
    Variant { vt: t, value, ..Default::default() }
}

fn with_pointer<T>(t: u16, p: GuestPtr<T>) -> Variant {
    with_bits(t, p.addr())
}

#[cfg(target_pointer_width = "64")]
fn with_record(record: GuestPtr<Record>, info: GuestPtr<IRecordInfo>) -> Variant {
    Variant { record_info: info.addr(), ..with_pointer(vt::RECORD, record) }
}

#[cfg(target_pointer_width = "32")]
fn with_record(record: GuestPtr<Record>, info: GuestPtr<IRecordInfo>) -> Variant {
    with_bits(vt::RECORD, info.addr() << 32 | record.addr())
}

fn with_decimal(d: Decimal) -> Variant {
    let first = u16::from(d.sign) << 8 | u16::from(d.scale);
    Variant { reserved: [first, d.hi as u16, (d.hi >> 16) as u16], ..with_bits(vt::DECIMAL, d.lo) }
}

fn with_scalar(v: Val) -> Variant {
    match v {
        Val::Dec(d) => with_decimal(convert::decimal(d)),
        _ => with_bits(v.vartype(), bits(v)),
    }
}

/// The bits of a scalar in a VARIANT's union, but for a DECIMAL's; those that it
/// does not use are 0.
pub fn bits(v: Val) -> u64 {
    match v {
        Val::Empty | Val::Null | Val::Dec(_) => 0,
        Val::Int(n, t) => n as u64 & u64::MAX >> (64 - 8 * cv::scalar_size(t).unwrap_or(8)),
        Val::R4(x) => x.to_bits().into(),
        Val::R8(x) | Val::Date(x) => x.to_bits(),
        Val::Cy(n) => n as u64,
        Val::Bool(n) => u64::from(n as u16),
        Val::Error(e) => e.into(),
    }
}

/// The scalar that `v` has.
pub fn scalar(v: &Variant) -> Result<Val, u32> {
    match v.vt {
        vt::DECIMAL => convert::dec(v.decimal()).map(Val::Dec),
        t => Val::read(t, &v.value.to_le_bytes()).ok_or(hr::DISP_E_BADVARTYPE),
    }
}

/// `void VariantInit(VARIANTARG *pvarg)`: all 24 bytes zero (run r5).
pub extern "system" fn VariantInit(v: GuestPtr<Variant>) {
    v.write(Variant::default());
}

/// Find a bad object before something is locked for it: its table, and what is
/// called there first.
pub fn look_at_object(p: GuestPtr<IUnknown>) {
    if !p.is_null() {
        _ = p.cast::<GuestPtr<[Ptr; 2]>>().read_once().cast::<Ptr>().add(1).read_once();
    }
}

/// The same for the string or the object in the program's VARIANT.
pub fn look_at_value(at: GuestPtr<Variant>) {
    let v = at.read_once();
    match v.vt {
        vt::BSTR => bstr::look_at_text(v.pointer()),
        vt::UNKNOWN | vt::DISPATCH => look_at_object(v.pointer()),
        _ => {}
    }
}

/// Whether a value of type `t` has something to free.
fn owns(t: u16) -> bool {
    t & vt::BYREF == 0 && (t & vt::ARRAY != 0 || matches!(t, vt::BSTR | vt::UNKNOWN | vt::DISPATCH | vt::RECORD))
}

/// Free what `v` owns. A record's fields are its description's to clear, and
/// its block and the reference to the description are oleaut32's to free (native
/// run D11); without a description nothing is known of it.
fn free(v: &Variant) {
    if !owns(v.vt) {
        return;
    }
    if v.vt & vt::ARRAY != 0 {
        // One that somebody has locked meanwhile stays.
        safearray::SafeArrayDestroy(v.pointer());
        return;
    }
    match v.vt {
        vt::BSTR => drop(Bstr::from_raw(v.pointer())),
        vt::UNKNOWN | vt::DISPATCH => drop(Com::from_raw(v.pointer::<IUnknown>())),
        vt::RECORD => {
            if let Some(info) = Com::from_raw(v.description()) {
                let record = v.pointer::<Record>();
                if let Some(block) = HeapBlock::from_raw(record.addr()) {
                    info.ptr().record_clear(record);
                    drop(block);
                }
            }
        }
        _ => {}
    }
}

/// Whether `v` can be cleared: `DISP_E_BADVARTYPE` for a type that it does not
/// know, `DISP_E_ARRAYISLOCKED` for an array that is locked.
pub fn can_go(v: &Variant) -> Result<(), u32> {
    if !cv::known(v.vt) {
        return Err(hr::DISP_E_BADVARTYPE);
    }
    if v.vt & (vt::ARRAY | vt::BYREF) == vt::ARRAY
        && let Ok(a) = Array::of(v.pointer())
    {
        a.unlocked()?;
    }
    Ok(())
}

/// Clear the program's VARIANT.
fn clear(at: GuestPtr<Variant>) -> Answer {
    drop(Held::take(at)?);
    OK
}

/// `HRESULT VariantClear(VARIANTARG *pvarg)`: only `vt` changes (run r5);
/// a type it does not know is `DISP_E_BADVARTYPE`, and a locked array stays
/// (Learn).
pub extern "system" fn VariantClear(v: GuestPtr<Variant>) -> u32 {
    code(clear(v))
}

/// Look whether the program's VARIANT can take a value, before there is one.
pub fn has_room(at: GuestPtr<Variant>) -> Result<(), u32> {
    can_go(&at.read_once())?;
    touch(at);
    Ok(())
}

/// Give the program's VARIANT `new`; it keeps its value when it cannot be
/// cleared.
#[inline]
pub fn replace(at: GuestPtr<Variant>, new: Held) -> Answer {
    clear(at)?;
    new.give(at);
    OK
}

/// Give the program's VARIANT at `at` a copy of `v`. Whether it can take one is
/// looked at before there is one: a copy that has no place to go calls none of the
/// program's code (native run D12), and a bad address keeps no reference.
fn copy_to(at: GuestPtr<Variant>, v: Variant) -> Answer {
    described(&v)?;
    if !owns(v.vt) {
        clear(at)?;
        at.write(v);
        return OK;
    }
    has_room(at)?;
    replace(at, Held::deep(v)?)
}

/// The same for a `v` whose type is yet to be looked at.
fn copy_known(at: GuestPtr<Variant>, v: Variant) -> Answer {
    if cv::known(v.vt) { copy_to(at, v) } else { Err(hr::DISP_E_BADVARTYPE) }
}

/// A record without a description, or a reference to one, has no copy:
/// `E_INVALIDARG` (native run D24).
fn described(v: &Variant) -> Result<(), u32> {
    if v.vt & !vt::BYREF == vt::RECORD && v.description().is_null() { Err(hr::E_INVALIDARG) } else { Ok(()) }
}

/// `HRESULT VariantCopy(VARIANTARG *pvargDest, const VARIANTARG *pvargSrc)`.
/// The copy is whole before it is stored: `pvargDest` may be in the array that
/// `pvargSrc` has, and keeps its value when there can be no copy.
pub extern "system" fn VariantCopy(dst: GuestPtr<Variant>, src: GuestPtr<Variant>) -> u32 {
    if dst == src {
        return hr::S_OK;
    }
    code(copy_known(dst, src.read_once()))
}

/// The program's VARIANT `v`, or the one that it refers to. That may be a
/// reference itself, but not to one more VARIANT: `E_INVALIDARG`.
fn inner(v: Variant) -> Result<Variant, u32> {
    const TO_VARIANT: u16 = vt::BYREF | vt::VARIANT;
    if v.vt != TO_VARIANT {
        return Ok(v);
    }
    let inner = v.pointer::<Variant>().read_once();
    if inner.vt == TO_VARIANT { Err(hr::E_INVALIDARG) } else { Ok(inner) }
}

/// What the reference `v`, which is to no VARIANT, refers to, of which it owns
/// nothing. A reference to an array is one whatever its elements are said to be,
/// and one to a type that nobody knows is `E_INVALIDARG` (native run D24).
fn referred(v: &Variant) -> Result<Variant, u32> {
    fn at<T: Pod>(v: &Variant) -> T {
        v.pointer::<T>().read()
    }
    let base = v.vt & !vt::BYREF;
    if base & vt::ARRAY != 0 {
        return Ok(with_pointer(base, at::<GuestPtr<SafeArray>>(v)));
    }
    Ok(match base {
        vt::BSTR => with_pointer(base, at::<GuestPtr<BStr>>(v)),
        vt::UNKNOWN | vt::DISPATCH => with_pointer(base, at::<GuestPtr<IUnknown>>(v)),
        // The record itself is what the reference refers to.
        vt::RECORD => Variant { vt: base, ..*v },
        vt::DECIMAL => with_decimal(at(v)),
        _ => with_bits(
            base,
            match cv::scalar_size(base).ok_or(hr::E_INVALIDARG)? {
                1 => at::<u8>(v).into(),
                2 => at::<u16>(v).into(),
                4 => at::<u32>(v).into(),
                _ => at(v),
            },
        ),
    })
}

/// The program's VARIANT `v`, or what it refers to, as a value to work with: a
/// type that nobody knows is `DISP_E_BADVARTYPE`, that of a reference too.
#[inline]
pub fn followed(v: Variant) -> Result<Variant, u32> {
    let value = |v: Variant| if cv::known(v.vt) { Ok(v) } else { Err(hr::DISP_E_BADVARTYPE) };
    if v.vt & vt::BYREF == 0 {
        return value(v);
    }
    let v = value(inner(v)?)?;
    if v.vt & vt::BYREF == 0 { Ok(v) } else { referred(&v) }
}

/// `HRESULT VariantCopyInd(VARIANT *pvarDest, const VARIANTARG *pvargSrc)`
pub extern "system" fn VariantCopyInd(dst: GuestPtr<Variant>, src: GuestPtr<Variant>) -> u32 {
    code((|| {
        let v = src.read_once();
        if dst == src && v.vt & vt::BYREF == 0 {
            return OK;
        }
        // In place too: the reference owned nothing to free.
        let v = inner(v)?;
        if v.vt & vt::BYREF != 0 { copy_to(dst, referred(&v)?) } else { copy_known(dst, v) }
    })())
}

/// A VARIANT of this DLL's own, cleared when it is dropped.
#[derive(Debug)]
pub struct Held(Variant);

impl Held {
    pub fn new() -> Held {
        Held(Variant::default())
    }

    /// What `v` owns is this value's from now on.
    pub fn owning(v: Variant) -> Held {
        Held(v)
    }

    /// What the program's VARIANT has. That one is empty before its object is
    /// released: what the object's own code finds there is not cleared again (native
    /// run D11). The pointer stays.
    pub fn take(at: GuestPtr<Variant>) -> Result<Held, u32> {
        let old = at.read_once();
        can_go(&old)?;
        field!(at, Variant.vt).write(vt::EMPTY);
        Ok(Held(old))
    }

    /// Type `t` and the bits of its value.
    pub fn bits(t: u16, value: u64) -> Held {
        Held(with_bits(t, value))
    }

    /// An object, or none, as type `t`: `VT_UNKNOWN` or `VT_DISPATCH`.
    pub fn object<I: Interface>(t: u16, p: Option<Com<I>>) -> Held {
        Held(with_pointer(t, p.map_or(GuestPtr::null(), Com::into_raw)))
    }

    /// An array of values of type `t`.
    pub fn array(t: u16, p: GuestPtr<SafeArray>) -> Held {
        Held(with_pointer(vt::ARRAY | t, p))
    }

    /// A record, whose block is this VARIANT's from now on, and its description.
    pub fn record(record: HeapBlock, info: Com<IRecordInfo>) -> Held {
        Held(with_record(GuestPtr::new(record.into_raw()), info.into_raw()))
    }

    /// A reference to a record. It has none to the description, as Learn has it
    /// of `GetFieldNoCopy`: "the caller should not free it".
    pub fn record_reference(record: GuestPtr<Record>, info: GuestPtr<IRecordInfo>) -> Held {
        Held(Variant { vt: vt::RECORD | vt::BYREF, ..with_record(record, info) })
    }

    /// A scalar.
    pub fn of(v: Val) -> Held {
        Held(with_scalar(v))
    }

    pub fn of_text(b: Bstr) -> Held {
        Held(with_pointer(vt::BSTR, b.into_raw()))
    }

    /// `v` with copies of what it owns. A string that is NULL becomes an empty one
    /// (native run D11).
    fn deep(v: Variant) -> Result<Held, u32> {
        described(&v)?;
        if v.vt & vt::BYREF != 0 {
            return Ok(Held(v));
        }
        if v.vt & vt::ARRAY != 0 {
            let copy = safearray::copy(v.pointer())?;
            return Ok(Held(with_pointer(v.vt, copy.map_or(GuestPtr::null(), safearray::New::into_raw))));
        }
        Ok(match v.vt {
            vt::BSTR => Held::of_text(Bstr::copy(v.pointer())?),
            vt::UNKNOWN | vt::DISPATCH => {
                v.pointer::<IUnknown>().add_ref();
                Held(v)
            }
            vt::RECORD => Held(copy_record(&v)?),
            _ => Held(v),
        })
    }

    /// A deep copy of the program's VARIANT, or of what it refers to.
    pub fn copy(src: GuestPtr<Variant>) -> Result<Held, u32> {
        Held::copy_value(src.read_once())
    }

    /// The same of a VARIANT that was read already.
    pub fn copy_value(v: Variant) -> Result<Held, u32> {
        Held::deep(followed(v)?)
    }

    /// A deep copy of one element of an array, which may be a reference.
    pub fn copy_element(src: GuestPtr<Variant>) -> Result<Held, u32> {
        let v = src.read_once();
        if cv::known(v.vt) { Held::deep(v) } else { Err(hr::DISP_E_BADVARTYPE) }
    }

    pub fn vt(&self) -> u16 {
        self.0.vt
    }

    /// What is in it.
    pub fn value(&self) -> &Variant {
        &self.0
    }

    /// The same bits as type `t`: of a value that a function of the program's put
    /// there.
    pub fn retyped(self, t: u16) -> Held {
        Held(Variant { vt: t, ..self.forgotten() })
    }

    /// Where it is, for a function that reads it or fills it in.
    pub fn at(&mut self) -> GuestPtr<Variant> {
        GuestPtr::of(&mut self.0)
    }

    /// The scalar in it.
    pub fn val(self) -> Result<Val, u32> {
        scalar(&self.0)
    }

    /// The BSTR in it.
    pub fn into_text(self) -> Option<Bstr> {
        if self.0.vt != vt::BSTR {
            return None;
        }
        Bstr::from_raw(self.forgotten().pointer()).or_else(|| Bstr::new(&[]).ok())
    }

    /// Its value as type `to`.
    pub fn changed(self, how: &How, to: u16) -> Result<Held, u32> {
        change(&self.0, how, MAX_OBJECTS, to)
    }

    /// Its value, which somebody else owns from now on.
    pub fn forgotten(self) -> Variant {
        core::mem::ManuallyDrop::new(self).0
    }

    /// Give it to the program: the bytes at `dst` become its.
    pub fn give(self, dst: GuestPtr<Variant>) {
        dst.write(self.forgotten());
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        free(&self.0);
    }
}

/// `v`, a record, with a copy of its fields in a block of its own, and one more
/// reference to its description, which copies them.
fn copy_record(v: &Variant) -> Result<Variant, u32> {
    let (from, info) = (v.pointer::<Record>(), v.description());
    let mut to = GuestPtr::null();
    if !from.is_null() {
        let mut size = 0u32;
        succeeded(info.get_size(GuestPtr::of(&mut size)))?;
        let block = HeapBlock::new_zeroed(size.max(1).into()).ok_or(hr::E_OUTOFMEMORY)?;
        succeeded(info.record_copy(from, GuestPtr::new(block.addr())))?;
        to = GuestPtr::new(block.into_raw());
    }
    info.add_ref();
    Ok(with_record(to, info))
}

fn succeeded(answer: u32) -> Result<(), u32> {
    if answer & 0x8000_0000 == 0 { Ok(()) } else { Err(answer) }
}

/// What the arithmetic functions take: a scalar or a string.
#[derive(Debug)]
pub enum Operand {
    Val(Val),
    Text(Bstr),
}

impl Operand {
    /// The value of the program's VARIANT: what a reference refers to, and an
    /// object's default property.
    pub fn read(v: GuestPtr<Variant>) -> Result<Operand, u32> {
        Side::read(v)?.value(hr::DISP_E_TYPEMISMATCH)
    }

    /// The value of `v`, which is no reference; `unknown` is the answer to a
    /// `VT_UNKNOWN`. The object that is asked is not held for it (native run D16).
    fn of(v: &Variant, unknown: u32, ask: u32) -> Result<Operand, u32> {
        match v.vt {
            vt::BSTR => Bstr::copy(v.pointer()).map(Operand::Text),
            vt::DISPATCH if ask > 0 => {
                Operand::of(&property(v.pointer(), LOCALE_USER_DEFAULT, dispatch::own_answer)?.0, unknown, ask - 1)
            }
            vt::UNKNOWN => Err(unknown),
            vt::DISPATCH | vt::RECORD => Err(hr::DISP_E_TYPEMISMATCH),
            t if t & vt::ARRAY != 0 => Err(hr::DISP_E_TYPEMISMATCH),
            _ => scalar(v).map(Operand::Val),
        }
    }
}

/// One of two operands, before its value is taken: no object is asked yet.
#[derive(Debug)]
pub struct Side(Variant);

impl Side {
    pub fn read(v: GuestPtr<Variant>) -> Result<Side, u32> {
        if v.is_null() { Err(hr::E_INVALIDARG) } else { followed(v.read_once()).map(Side) }
    }

    pub fn vt(&self) -> u16 {
        self.0.vt
    }

    /// Its value; `unknown` is the answer to a `VT_UNKNOWN`.
    #[inline]
    pub fn value(&self, unknown: u32) -> Result<Operand, u32> {
        if owns(self.vt()) { Operand::of(&self.0, unknown, MAX_OBJECTS) } else { scalar(&self.0).map(Operand::Val) }
    }

    fn either(&self, other: &Side, f: fn(u16) -> bool) -> bool {
        f(self.vt()) || f(other.vt())
    }

    /// Whether `self` and `other` can be compared, by their types alone: what is
    /// refused here is refused before an object is asked (native runs D19, D20 and D22). `VT_INT` is
    /// taken on the left alone.
    #[inline]
    pub fn comparable(&self, other: &Side) -> Result<(), u32> {
        if self.either(other, |t| t & vt::ARRAY != 0 || t == vt::RECORD) {
            Err(hr::DISP_E_TYPEMISMATCH)
        } else if other.vt() == vt::INT
            || self.either(other, |t| matches!(t, vt::UNKNOWN | vt::I1 | vt::UI2 | vt::UI4 | vt::UI8 | vt::UINT))
        {
            Err(hr::DISP_E_BADVARTYPE)
        } else {
            Ok(())
        }
    }

    /// The same for a sum, a product or a quotient. An error is refused beside a
    /// `text` that has yet to become a number only after that.
    #[inline]
    pub fn addable(&self, other: &Side, text: bool) -> Result<(), u32> {
        self.comparable(other)?;
        if self.vt() == vt::INT {
            Err(hr::DISP_E_BADVARTYPE)
        } else if self.either(other, |t| t == vt::ERROR) && !(text && self.either(other, |t| t == vt::BSTR)) {
            Err(hr::DISP_E_TYPEMISMATCH)
        } else {
            Ok(())
        }
    }
}

/// The object's default property. What a program returns may be a reference: then
/// it is a copy of what that refers to.
fn property(p: GuestPtr<IDispatch>, lcid: u32, failed: Failure) -> Result<Held, u32> {
    let mut v = dispatch::default_value(p, lcid, failed)?;
    if v.vt() & vt::BYREF == 0 && cv::known(v.vt()) { Ok(v) } else { Held::copy(v.at()) }
}

/// How often an object's default property may be an object again.
const MAX_OBJECTS: u32 = 16;

/// The value `v`, which is no reference, as type `to`. `ask` is how many objects
/// may be asked for their default property.
fn change(v: &Variant, how: &How, ask: u32, to: u16) -> Result<Held, u32> {
    let from = v.vt;
    if !cv::known(to) || !cv::known(from) {
        return Err(hr::DISP_E_BADVARTYPE);
    }
    if to == from && to != vt::VARIANT {
        // A scalar's unused bytes are 0 (run r5).
        return scalar(v).map(Held::of).or_else(|_| Held::deep(*v));
    }
    if to & (vt::BYREF | vt::ARRAY) != 0 || from & vt::ARRAY != 0 || matches!(to, vt::VARIANT | vt::RECORD) {
        return Err(hr::DISP_E_TYPEMISMATCH);
    }
    match to {
        vt::UNKNOWN => return cast::<IUnknown>(v, to),
        vt::DISPATCH => return cast::<IDispatch>(v, to),
        _ => {}
    }
    match from {
        vt::DISPATCH if ask > 0 => change(&property(v.pointer(), how.lcid, dispatch::mismatch)?.0, how, ask - 1, to),
        vt::UNKNOWN | vt::DISPATCH | vt::RECORD | vt::VARIANT => Err(hr::DISP_E_TYPEMISMATCH),
        vt::BSTR => match to {
            vt::EMPTY => Ok(Held::new()),
            vt::NULL => Ok(Held::of(Val::Null)),
            vt::ERROR => Err(hr::DISP_E_TYPEMISMATCH),
            _ => convert::from_text(convert::units_of(v.pointer()), how, to).map(Held::of),
        },
        _ if to == vt::BSTR => convert::to_text(scalar(v)?, how).map(Held::of_text),
        _ => cv::convert(scalar(v)?, to).map(Held::of),
    }
}

/// An object as the other of `VT_UNKNOWN` and `VT_DISPATCH`.
fn cast<I: guest_common::com::Identified>(v: &Variant, to: u16) -> Result<Held, u32> {
    if !matches!(v.vt, vt::UNKNOWN | vt::DISPATCH) {
        return Err(hr::DISP_E_TYPEMISMATCH);
    }
    let p = match v.pointer::<IUnknown>().non_null() {
        None => None,
        Some(p) => Some(p.query::<I>().map_err(|_| hr::DISP_E_TYPEMISMATCH)?),
    };
    Ok(Held::object(to, p))
}

/// `HRESULT VariantChangeTypeEx(VARIANTARG *pvargDest, const VARIANTARG *pvarSrc, LCID lcid,
/// USHORT wFlags, VARTYPE vt)`
pub extern "system" fn VariantChangeTypeEx(
    dst: GuestPtr<Variant>,
    src: GuestPtr<Variant>,
    lcid: u32,
    flags: u16,
    to: u16,
) -> u32 {
    let has = |f: u16| flags & f != 0;
    let how = How {
        lcid,
        flags: if has(VARIANT_NOUSEROVERRIDE) { LOCALE_NOUSEROVERRIDE } else { 0 }
            | if has(VARIANT_CALENDAR_HIJRI) { convert::flag::CALENDAR_HIJRI } else { 0 }
            | if has(VARIANT_CALENDAR_THAI) { convert::flag::CALENDAR_THAI } else { 0 }
            | if has(VARIANT_USE_NLS) { convert::flag::USE_NLS } else { 0 },
        words: has(VARIANT_ALPHABOOL | VARIANT_LOCALBOOL),
    };
    code((|| {
        // The value is made even when there is no place for it: only a bad
        // address is found before (native run D12), where something would be lost.
        if owns(to) {
            touch(dst);
        }
        let v = src.read_once();
        // The usual cases, made in place.
        if cv::scalar_size(v.vt).is_some() {
            let x = scalar(&v)?;
            if to == vt::BSTR {
                return replace(dst, Held::of_text(convert::to_text(x, &how)?));
            }
            if cv::scalar_size(to).is_some() {
                let x = if to == v.vt { x } else { cv::convert(x, to)? };
                clear(dst)?;
                dst.write(with_scalar(x));
                return OK;
            }
        }
        let ask = if has(VARIANT_NOVALUEPROP) { 0 } else { MAX_OBJECTS };
        // Before the reference is followed (native run D24).
        if cv::known(v.vt) && cv::known(to) && to & vt::BYREF != 0 && v.vt & vt::BYREF != 0 {
            return Err(hr::DISP_E_TYPEMISMATCH);
        }
        replace(dst, change(&followed(v)?, &how, ask, to)?)
    })())
}

/// `HRESULT VariantChangeType(VARIANTARG *pvargDest, const VARIANTARG *pvarSrc, USHORT wFlags,
/// VARTYPE vt)`
pub extern "system" fn VariantChangeType(dst: GuestPtr<Variant>, src: GuestPtr<Variant>, flags: u16, to: u16) -> u32 {
    VariantChangeTypeEx(dst, src, 0, flags, to)
}
