//! VARIANTs (D321, run r5's variant family): init, clear, copy, copy
//! through a reference, and `VariantChangeType(Ex)` over `convert.rs`.

use com::hr;
use com::variant::{self as cv, Val, vt};
use guest_common::field;
use guest_common::object::{self, Answer, Com, IID_IUNKNOWN, OK};
use guest_common::ptr::{self, GuestPtr, read_ptr};
use nt_types::abi::{IRecordInfoVtbl, Variant};

use crate::bstr::{self, Bstr};
use crate::convert::{self, How};
use crate::dispatch;
use crate::locale::LOCALE_NOUSEROVERRIDE;
use crate::safearray;
use nt_types::Ptr;

const VARIANT_NOVALUEPROP: u16 = 0x1;
const VARIANT_ALPHABOOL: u16 = 0x2;
const VARIANT_NOUSEROVERRIDE: u16 = 0x4;
const VARIANT_CALENDAR_HIJRI: u16 = 0x8;
const VARIANT_LOCALBOOL: u16 = 0x10;
const VARIANT_CALENDAR_THAI: u16 = 0x20;
const VARIANT_USE_NLS: u16 = 0x80;

const IID_IDISPATCH: [u8; 16] = com::guid::ole(0x0002_0400);

/// The VARIANT at `v`.
fn var(v: u64) -> GuestPtr<Variant> {
    GuestPtr::new(v)
}

pub fn vt_of(v: u64) -> u16 {
    field!(var(v), Variant.vt).read()
}

pub fn set_vt(v: u64, t: u16) {
    field!(var(v), Variant.vt).write(t)
}

fn value(v: u64) -> u64 {
    field!(var(v), Variant.value).read()
}

/// A pointer arm of the union (`bstrVal`, `punkVal`, `parray`, `byref`):
/// its first `Ptr`, 4 bytes in i686 (D1127, D1133).
pub fn ptr_value(v: u64) -> u64 {
    nt_types::wide(field!(var(v), Variant.value).cast::<nt_types::Ptr>().read())
}

/// `VT_RECORD`'s `pRecInfo`: after `pvRecord`, so the union's second
/// `Ptr` (offset 16 in x64, 12 in x86; D1133).
#[cfg(target_pointer_width = "64")]
pub fn record_info(v: u64) -> u64 {
    field!(var(v), Variant.record_info).read()
}

#[cfg(target_pointer_width = "32")]
pub fn record_info(v: u64) -> u64 {
    nt_types::wide(field!(var(v), Variant.value).cast::<nt_types::Ptr>().add(1).read())
}

fn set_value(v: u64, x: u64) {
    field!(var(v), Variant.value).write(x)
}

/// `void VariantInit(VARIANTARG *pvarg)`: all 24 bytes zero (run r5).
pub extern "system" fn VariantInit(v: Ptr) {
    let v = nt_types::wide(v);
    var(v).write(Variant::default());
}

/// Free what a VARIANT of type `t` owns (its value at `v`). A record is its
/// `IRecordInfo`'s to destroy, as `deepen` has it make a copy (inferred; Learn
/// says that the two methods go together).
fn free_value(v: u64, t: u16) -> Answer {
    if t & vt::BYREF != 0 {
        return OK;
    }
    if t & vt::ARRAY != 0 {
        return object::check(safearray::SafeArrayDestroy(nt_types::narrow(ptr_value(v))));
    }
    match t {
        vt::BSTR => bstr::free(ptr_value(v)),
        vt::UNKNOWN | vt::DISPATCH => drop(Com::from_raw(ptr_value(v))),
        vt::RECORD => {
            if let Some(info) = Com::from_raw(record_info(v))
                && ptr_value(v) != 0
            {
                let _ = guest_common::invoke!(info.addr(), IRecordInfoVtbl.record_destroy(ptr_value(v)));
            }
        }
        _ => {}
    }
    OK
}

/// `HRESULT VariantClear(VARIANTARG *pvarg)`: only `vt` changes (run r5);
/// a type it does not know is `DISP_E_BADVARTYPE`, and a locked array stays
/// (Learn).
pub extern "system" fn VariantClear(v: Ptr) -> u32 {
    let v = nt_types::wide(v);
    let t = vt_of(v);
    if !cv::known(t) {
        return hr::DISP_E_BADVARTYPE;
    }
    if let Err(e) = free_value(v, t) {
        return e;
    }
    set_vt(v, vt::EMPTY);
    hr::S_OK
}

/// Deep copies of what the VARIANT whose bytes `dst` has owns.
fn deepen(dst: u64) -> u32 {
    let t = vt_of(dst);
    if t & vt::BYREF != 0 {
        return hr::S_OK;
    }
    if t & vt::ARRAY != 0 {
        let mut copy = 0u64;
        let r = safearray::SafeArrayCopy(nt_types::narrow(ptr_value(dst)), nt_types::narrow(ptr::addr_of(&mut copy)));
        set_value(dst, copy);
        if r != hr::S_OK {
            set_vt(dst, vt::EMPTY);
        }
        return r;
    }
    match t {
        vt::BSTR => {
            let s = ptr_value(dst);
            let c = bstr::dup(s);
            set_value(dst, c);
            if s != 0 && c == 0 {
                set_vt(dst, vt::EMPTY);
                return hr::E_OUTOFMEMORY;
            }
        }
        vt::UNKNOWN | vt::DISPATCH => {
            if let Some(p) = Com::of(ptr_value(dst)) {
                p.into_raw();
            }
        }
        vt::RECORD => {
            let (info, record) = (record_info(dst), ptr_value(dst));
            if info != 0 && record != 0 {
                let mut copy: Ptr = 0;
                let made =
                    guest_common::invoke!(info, IRecordInfoVtbl.record_create_copy(record, ptr::addr_of(&mut copy)));
                if let Err(e) = made {
                    set_vt(dst, vt::EMPTY);
                    return e;
                }
                field!(var(dst), Variant.value).cast::<Ptr>().write(copy);
            }
            if let Some(info) = Com::of(info) {
                info.into_raw();
            }
        }
        _ => {}
    }
    hr::S_OK
}

/// `HRESULT VariantCopy(VARIANTARG *pvargDest, const VARIANTARG *pvargSrc)`.
/// The copy is whole before it is stored: `pvargDest` may be in the array that
/// `pvargSrc` has, and keeps its value when there can be no copy.
pub extern "system" fn VariantCopy(dst: Ptr, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == src {
        return hr::S_OK;
    }
    if !cv::known(vt_of(src)) {
        return hr::DISP_E_BADVARTYPE;
    }
    let mut tmp = var(src).read();
    match deepen(ptr::addr_of(&mut tmp)) {
        hr::S_OK => replace(dst, tmp),
        e => e,
    }
}

/// Clear the VARIANT at `dst` and give it `new`, which is freed when `dst`
/// cannot be cleared.
fn replace(dst: u64, mut new: Variant) -> u32 {
    let r = VariantClear(nt_types::narrow(dst));
    if r == hr::S_OK {
        var(dst).write(new);
    } else {
        let new = ptr::addr_of(&mut new);
        let _ = free_value(new, vt_of(new));
    }
    r
}

/// The VARIANT a `VT_BYREF` one refers to, in `out` (24 bytes, shallow). It
/// may be a reference itself, but not to one more VARIANT, which could be
/// `src` again (inferred, as is that this is `E_INVALIDARG`).
fn deref(src: u64, out: u64) -> u32 {
    let t = vt_of(src);
    let base = t & !vt::BYREF;
    let p = ptr_value(src);
    VariantInit(nt_types::narrow(out));
    if base == vt::VARIANT {
        return match vt_of(p) {
            t if t == vt::BYREF | vt::VARIANT => hr::E_INVALIDARG,
            t if t & vt::BYREF != 0 => deref(p, out),
            _ => {
                var(out).write(var(p).read());
                hr::S_OK
            }
        };
    }
    if base & vt::ARRAY != 0 || matches!(base, vt::BSTR | vt::UNKNOWN | vt::DISPATCH) {
        set_value(out, read_ptr(p));
    } else if base == vt::RECORD {
        // The record itself is what the reference refers to.
        var(out).write(var(src).read());
    } else if base == vt::DECIMAL {
        ptr::copy(out, p, 16); // a DECIMAL covers the first 16 bytes, `vt` included
    } else if let Some(n) = cv::scalar_size(base) {
        ptr::copy(field!(var(out), Variant.value).addr(), p, n as u64);
    } else {
        return hr::DISP_E_BADVARTYPE;
    }
    set_vt(out, base);
    hr::S_OK
}

/// `HRESULT VariantCopyInd(VARIANT *pvarDest, const VARIANTARG *pvargSrc)`
pub extern "system" fn VariantCopyInd(dst: Ptr, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let t = vt_of(src);
    if !cv::known(t) {
        return hr::DISP_E_BADVARTYPE;
    }
    if t & vt::BYREF == 0 {
        return VariantCopy(nt_types::narrow(dst), nt_types::narrow(src));
    }
    let mut tmp = Variant::default();
    let r = deref(src, ptr::addr_of(&mut tmp));
    if r != hr::S_OK {
        return r;
    }
    match deepen(ptr::addr_of(&mut tmp)) {
        // In place too: the reference owned nothing to free.
        hr::S_OK => replace(dst, tmp),
        e => e,
    }
}

/// A VARIANT of this DLL's own, cleared when it is dropped.
#[derive(Debug)]
pub struct Held(Variant);

impl Held {
    pub fn new() -> Held {
        Held(Variant::default())
    }

    pub fn addr(&mut self) -> u64 {
        ptr::addr_of(&mut self.0)
    }

    /// Type `t` and the bits of its value, which it owns from now on.
    pub fn raw(t: u16, bits: u64) -> Held {
        let mut h = Held::new();
        set_vt(h.addr(), t);
        set_value(h.addr(), bits);
        h
    }

    /// A record and the `IRecordInfo` that describes it.
    pub fn record(record: u64, info: Com) -> Held {
        let mut h = Held::raw(vt::RECORD, 0);
        let at = field!(var(h.addr()), Variant.value).cast::<Ptr>();
        at.write(nt_types::narrow(record));
        at.add(1).write(nt_types::narrow(info.into_raw()));
        h
    }

    /// A scalar.
    pub fn of(v: Val) -> Held {
        let mut h = Held::new();
        store(h.addr(), v);
        h
    }

    pub fn of_text(b: Bstr) -> Held {
        let mut h = Held::new();
        set_vt(h.addr(), vt::BSTR);
        set_value(h.addr(), b.into_raw());
        h
    }

    /// A deep copy of the program's VARIANT at `src`, or of what it refers
    /// to.
    pub fn copy(src: u64) -> Result<Held, u32> {
        let mut h = Held::new();
        match VariantCopyInd(nt_types::narrow(h.addr()), nt_types::narrow(src)) {
            hr::S_OK => Ok(h),
            e => Err(e),
        }
    }

    /// The scalar in it.
    pub fn val(mut self) -> Result<Val, u32> {
        read(self.addr())
    }

    /// The BSTR in it.
    pub fn into_text(mut self) -> Option<Bstr> {
        let v = self.addr();
        if vt_of(v) != vt::BSTR {
            return None;
        }
        set_vt(v, vt::EMPTY);
        Bstr::take(ptr_value(v)).or_else(|| Bstr::new(&[]).ok())
    }

    /// Its value as type `to`.
    pub fn changed(mut self, how: &How, to: u16) -> Result<Held, u32> {
        change(self.addr(), how, MAX_OBJECTS, to)
    }

    /// Give it to the program: the bytes at `dst` become its.
    pub fn give(self, dst: u64) {
        let h = core::mem::ManuallyDrop::new(self);
        var(dst).write(h.0);
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let v = self.addr();
        let _ = free_value(v, vt_of(v));
    }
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
    pub fn read(v: Ptr) -> Result<Operand, u32> {
        let v = nt_types::wide(v);
        if v == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let mut held = Held::copy(v)?;
        for _ in 0..MAX_OBJECTS {
            match vt_of(held.addr()) {
                vt::BSTR => return held.into_text().map(Operand::Text).ok_or(hr::E_OUTOFMEMORY),
                vt::DISPATCH => {
                    held = Held::copy(dispatch::default_value(ptr_value(held.addr()), USER_LOCALE)?.addr())?;
                }
                t if t & vt::ARRAY != 0 || matches!(t, vt::UNKNOWN | vt::RECORD) => break,
                _ => return held.val().map(Operand::Val),
            }
        }
        Err(hr::DISP_E_TYPEMISMATCH)
    }
}

/// `LOCALE_USER_DEFAULT`.
const USER_LOCALE: u32 = 0x400;

/// The scalar in the VARIANT at `v`.
fn read(v: u64) -> Result<Val, u32> {
    match vt_of(v) {
        vt::DECIMAL => convert::read_dec(v).map(Val::Dec),
        t => Val::read(t, &value(v).to_le_bytes()).ok_or(hr::DISP_E_BADVARTYPE),
    }
}

/// Write a scalar and its type into the VARIANT at `v`.
pub fn store(v: u64, x: Val) {
    set_vt(v, x.vartype());
    match x {
        Val::Dec(d) => convert::write_dec(v, d),
        _ => set_value(v, u64::from_le_bytes(x.bytes())),
    }
}

/// How often an object's default property may be an object again.
const MAX_OBJECTS: u32 = 16;

/// The value of the VARIANT at `src`, which is no reference, as type `to`.
/// `ask` is how many objects may be asked for their default property.
fn change(src: u64, how: &How, ask: u32, to: u16) -> Result<Held, u32> {
    let from = vt_of(src);
    if !cv::known(to) || !cv::known(from) {
        return Err(hr::DISP_E_BADVARTYPE);
    }
    if to == from && to != vt::VARIANT {
        // A scalar's unused bytes are 0 (run r5).
        return read(src).map(Held::of).or_else(|_| Held::copy(src));
    }
    if to & (vt::BYREF | vt::ARRAY) != 0 || from & vt::ARRAY != 0 || matches!(to, vt::VARIANT | vt::RECORD) {
        return Err(hr::DISP_E_TYPEMISMATCH);
    }
    if let vt::UNKNOWN | vt::DISPATCH = to {
        return cast(src, from, to);
    }
    match from {
        vt::DISPATCH if ask > 0 => {
            // What a program returns may be a reference.
            let mut v = Held::copy(dispatch::default_value(ptr_value(src), how.lcid)?.addr())?;
            change(v.addr(), how, ask - 1, to)
        }
        vt::UNKNOWN | vt::DISPATCH | vt::RECORD => Err(hr::DISP_E_TYPEMISMATCH),
        vt::BSTR => match to {
            vt::EMPTY => Ok(Held::new()),
            vt::NULL => Ok(Held::of(Val::Null)),
            vt::ERROR => Err(hr::DISP_E_TYPEMISMATCH),
            _ => convert::from_text(convert::units_of(ptr_value(src)), how, to).map(Held::of),
        },
        _ if to == vt::BSTR => convert::to_text(read(src)?, how).map(Held::of_text),
        _ => cv::convert(read(src)?, to).map(Held::of),
    }
}

/// An object as the other of `VT_UNKNOWN` and `VT_DISPATCH`.
fn cast(src: u64, from: u16, to: u16) -> Result<Held, u32> {
    if !matches!(from, vt::UNKNOWN | vt::DISPATCH) {
        return Err(hr::DISP_E_TYPEMISMATCH);
    }
    let iid = if to == vt::DISPATCH { IID_IDISPATCH } else { IID_IUNKNOWN };
    let p = match ptr_value(src) {
        0 => 0,
        p => object::query(p, &iid).map_err(|_| hr::DISP_E_TYPEMISMATCH)?.into_raw(),
    };
    let mut h = Held::new();
    set_vt(h.addr(), to);
    set_value(h.addr(), p);
    Ok(h)
}

/// `HRESULT VariantChangeTypeEx(VARIANTARG *pvargDest, const VARIANTARG *pvarSrc, LCID lcid,
/// USHORT wFlags, VARTYPE vt)`
pub extern "system" fn VariantChangeTypeEx(dst: Ptr, src: Ptr, lcid: u32, flags: u16, to: u16) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let has = |f: u16| flags & f != 0;
    let how = How {
        lcid,
        flags: if has(VARIANT_NOUSEROVERRIDE) { LOCALE_NOUSEROVERRIDE } else { 0 }
            | if has(VARIANT_CALENDAR_HIJRI) { convert::flag::CALENDAR_HIJRI } else { 0 }
            | if has(VARIANT_CALENDAR_THAI) { convert::flag::CALENDAR_THAI } else { 0 }
            | if has(VARIANT_USE_NLS) { convert::flag::USE_NLS } else { 0 },
        words: has(VARIANT_ALPHABOOL | VARIANT_LOCALBOOL),
    };
    let mut tmp = Variant::default();
    let from = vt_of(src);
    let source = if from & vt::BYREF != 0 && cv::known(from) {
        let r = deref(src, ptr::addr_of(&mut tmp));
        if r != hr::S_OK {
            return r;
        }
        ptr::addr_of(&mut tmp)
    } else {
        src
    };
    let new = match change(source, &how, if has(VARIANT_NOVALUEPROP) { 0 } else { MAX_OBJECTS }, to) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let c = VariantClear(nt_types::narrow(dst));
    if c != hr::S_OK {
        return c;
    }
    new.give(dst);
    hr::S_OK
}

/// `HRESULT VariantChangeType(VARIANTARG *pvargDest, const VARIANTARG *pvarSrc, USHORT wFlags,
/// VARTYPE vt)`
pub extern "system" fn VariantChangeType(dst: Ptr, src: Ptr, flags: u16, to: u16) -> u32 {
    VariantChangeTypeEx(dst, src, 0, flags, to)
}
