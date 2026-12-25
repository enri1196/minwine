//! VARIANTs (D321, run r5's variant family): init, clear, copy, copy
//! through a reference, and `VariantChangeType(Ex)` over `com::variant`.

use com::hr;
use com::variant::{self as cv, EN_US, Val, vt};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, read_ptr};
use nt_types::abi::{IUnknownVtbl, Variant};

use crate::bstr;
use crate::imports as k;
use crate::safearray;
use nt_types::Ptr;

const VARIANT_ALPHABOOL: u16 = 0x2;
const VARIANT_NOUSEROVERRIDE: u16 = 0x4;
const VARIANT_LOCALBOOL: u16 = 0x10;

const LOCALE_NOUSEROVERRIDE: u32 = 0x8000_0000;

/// The VARIANT at `v`.
fn var(v: u64) -> GuestPtr<Variant> {
    GuestPtr::new(v)
}

fn vt_of(v: u64) -> u16 {
    field!(var(v), Variant.vt).read()
}

fn set_vt(v: u64, t: u16) {
    field!(var(v), Variant.vt).write(t)
}

fn value(v: u64) -> u64 {
    field!(var(v), Variant.value).read()
}

/// A pointer arm of the union (`bstrVal`, `punkVal`, `parray`, `byref`):
/// its first `Ptr`, 4 bytes in i686 (D1127, D1133).
fn ptr_value(v: u64) -> u64 {
    nt_types::wide(field!(var(v), Variant.value).cast::<nt_types::Ptr>().read())
}

/// `VT_RECORD`'s `pRecInfo`: after `pvRecord`, so the union's second
/// `Ptr` (offset 16 in x64, 12 in x86; D1133).
#[cfg(target_pointer_width = "64")]
fn record_info(v: u64) -> u64 {
    field!(var(v), Variant.record_info).read()
}

#[cfg(target_pointer_width = "32")]
fn record_info(v: u64) -> u64 {
    nt_types::wide(field!(var(v), Variant.value).cast::<nt_types::Ptr>().add(1).read())
}

fn set_value(v: u64, x: u64) {
    field!(var(v), Variant.value).write(x)
}

pub fn add_ref(p: u64) {
    ptr::call1(nt_types::wide(field!(ptr::vtbl::<IUnknownVtbl>(p), IUnknownVtbl.add_ref).read()), p);
}

pub fn release(p: u64) {
    ptr::call1(nt_types::wide(field!(ptr::vtbl::<IUnknownVtbl>(p), IUnknownVtbl.release).read()), p);
}

/// `void VariantInit(VARIANTARG *pvarg)`: all 24 bytes zero (run r5).
pub extern "system" fn VariantInit(v: Ptr) {
    let v = nt_types::wide(v);
    var(v).write(Variant::default());
}

/// Free what a VARIANT of type `t` owns (its value at `v`).
fn free_value(v: u64, t: u16) {
    if t & vt::BYREF != 0 {
        return;
    }
    if t & vt::ARRAY != 0 {
        safearray::SafeArrayDestroy(nt_types::narrow(value(v)));
        return;
    }
    match t {
        vt::BSTR => bstr::free(ptr_value(v)),
        vt::UNKNOWN | vt::DISPATCH => {
            let p = ptr_value(v);
            if p != 0 {
                release(p);
            }
        }
        vt::RECORD => {
            let info = record_info(v);
            if info != 0 {
                release(info);
            }
        }
        _ => {}
    }
}

/// `HRESULT VariantClear(VARIANTARG *pvarg)`: only `vt` changes (run r5);
/// a type it does not know is `DISP_E_BADVARTYPE`.
pub extern "system" fn VariantClear(v: Ptr) -> u32 {
    let v = nt_types::wide(v);
    let t = vt_of(v);
    if !cv::known(t) {
        return hr::DISP_E_BADVARTYPE;
    }
    free_value(v, t);
    set_vt(v, vt::EMPTY);
    hr::S_OK
}

/// Deep copies of what `src` (24 bytes already copied into `dst`) owns.
fn deepen(dst: u64) -> u32 {
    let t = vt_of(dst);
    if t & vt::BYREF != 0 {
        return hr::S_OK;
    }
    if t & vt::ARRAY != 0 {
        let mut copy = 0u64;
        let r = safearray::SafeArrayCopy(nt_types::narrow(value(dst)), nt_types::narrow(ptr::addr_of(&mut copy)));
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
            let p = ptr_value(dst);
            if p != 0 {
                add_ref(p);
            }
        }
        vt::RECORD => {
            let info = record_info(dst);
            if info != 0 {
                add_ref(info);
            }
        }
        _ => {}
    }
    hr::S_OK
}

/// `HRESULT VariantCopy(VARIANTARG *pvargDest, const VARIANTARG *pvargSrc)`
pub extern "system" fn VariantCopy(dst: Ptr, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if dst == src {
        return hr::S_OK;
    }
    if !cv::known(vt_of(src)) {
        return hr::DISP_E_BADVARTYPE;
    }
    let r = VariantClear(nt_types::narrow(dst));
    if r != hr::S_OK {
        return r;
    }
    var(dst).write(var(src).read());
    deepen(dst)
}

/// The VARIANT a `VT_BYREF` one refers to, in `out` (24 bytes, shallow).
fn deref(src: u64, out: u64) -> u32 {
    let t = vt_of(src);
    let base = t & !vt::BYREF;
    let p = ptr_value(src);
    VariantInit(nt_types::narrow(out));
    if base == vt::VARIANT {
        var(out).write(var(p).read());
        return hr::S_OK;
    }
    if base & vt::ARRAY != 0 || matches!(base, vt::BSTR | vt::UNKNOWN | vt::DISPATCH) {
        set_value(out, read_ptr(p));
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
    let tmp = ptr::addr_of(&mut tmp);
    let r = deref(src, tmp);
    if r != hr::S_OK {
        return r;
    }
    let r = deepen(tmp);
    if r != hr::S_OK {
        return r;
    }
    // In place: the reference owned nothing to free.
    if dst != src {
        let c = VariantClear(nt_types::narrow(dst));
        if c != hr::S_OK {
            free_value(tmp, vt_of(tmp));
            return c;
        }
    }
    var(dst).write(var(tmp).read());
    hr::S_OK
}

/// The locales kernelbase has (D183): the defaults and English (US).
fn locale_ok(lcid: u32) -> bool {
    matches!(lcid, 0 | 0x400 | 0x800 | 0x409)
}

/// The most units of a date or a time as text, with the terminator. A user's
/// picture has at most 79 units, and its densest element, the 2 units `tt`
/// and one more unit (`h`) before the next, prints at most 16 for 3.
const PART: usize = 512;

/// A DATE as text, through kernelbase's en-US formats: the user's, unless
/// `flags` has `VARIANT_NOUSEROVERRIDE` (Learn; D1172).
fn date_text(d: f64, flags: u16) -> Result<u64, u32> {
    let p = cv::date_parts(d).ok_or(hr::DISP_E_OVERFLOW)?;
    let flags = if flags & VARIANT_NOUSEROVERRIDE != 0 { LOCALE_NOUSEROVERRIDE } else { 0 };
    // SYSTEMTIME: year, month, day of week, day, hour, minute, second, ms.
    let mut st = [p.year, p.month, p.day_of_week, p.day, p.hour, p.minute, p.second, 0u16];
    let mut out = [0u16; 2 * PART];
    let mut n = 0usize;
    if p.has_date {
        let r = k::GetDateFormatW(0x409, flags, ptr::addr_of(&mut st), 0, ptr::addr_of(&mut out), PART as i32);
        if r <= 0 {
            return Err(hr::E_UNEXPECTED);
        }
        n = r as usize - 1;
    }
    if p.has_time || !p.has_date {
        if n > 0 {
            out[n] = u16::from(b' ');
            n += 1;
        }
        let at = ptr::addr_of(&mut out) + 2 * n as u64;
        let r = k::GetTimeFormatW(0x409, flags, ptr::addr_of(&mut st), 0, at, PART as i32);
        if r <= 0 {
            return Err(hr::E_UNEXPECTED);
        }
        n += r as usize - 1;
    }
    let b = bstr::of_units(&out[..n]);
    if b == 0 { Err(hr::E_OUTOFMEMORY) } else { Ok(b) }
}

/// The new VARIANT's type and 8 value bytes (a BSTR's pointer).
fn change(src: u64, flags: u16, to: u16) -> Result<(u16, [u8; 8]), u32> {
    let from = vt_of(src);
    let target = to & vt::TYPEMASK;
    if !cv::known(to) || !cv::known(from) {
        return Err(hr::DISP_E_BADVARTYPE);
    }
    if to & (vt::BYREF | vt::ARRAY) != 0 || matches!(target, vt::UNKNOWN | vt::DISPATCH | vt::VARIANT | vt::RECORD) {
        return Err(hr::DISP_E_TYPEMISMATCH);
    }
    if target == vt::DECIMAL || from == vt::DECIMAL {
        return Err(hr::E_NOTIMPL);
    }
    if matches!(from, vt::UNKNOWN | vt::DISPATCH | vt::RECORD) || from & vt::ARRAY != 0 {
        return Err(hr::DISP_E_TYPEMISMATCH);
    }
    let bytes = value(src).to_le_bytes();
    // From a BSTR: parse; to a BSTR: format.
    let val = if from == vt::BSTR {
        let s = ptr_value(src);
        let n = (bstr::byte_len(s) / 2) as usize;
        let mut units = [0u16; 512];
        let n = n.min(units.len());
        GuestSlice::new(GuestPtr::<u16>::new(s), n).read_into(&mut units[..n]);
        let text = &units[..n];
        match target {
            vt::BSTR => {
                let c = bstr::dup(s);
                return Ok((vt::BSTR, c.to_le_bytes()));
            }
            vt::EMPTY => return Ok((vt::EMPTY, [0; 8])),
            vt::NULL => return Ok((vt::NULL, [0; 8])),
            vt::DATE => return Err(hr::E_NOTIMPL),
            vt::BOOL if cv::parse_bool(text).is_some() => {
                let b = cv::parse_bool(text).unwrap_or(false);
                return Ok((vt::BOOL, Val::Bool(-i16::from(b)).bytes()));
            }
            _ => cv::parse(text, EN_US).ok_or(hr::DISP_E_TYPEMISMATCH)?.val(),
        }
    } else {
        Val::read(from, &bytes).ok_or(hr::DISP_E_BADVARTYPE)?
    };
    if target == vt::BSTR {
        return match val {
            Val::Null | Val::Error(_) => Err(hr::DISP_E_TYPEMISMATCH),
            Val::Date(d) => Ok((vt::BSTR, date_text(d, flags)?.to_le_bytes())),
            v => {
                let t = cv::format(v, EN_US, flags & (VARIANT_ALPHABOOL | VARIANT_LOCALBOOL) != 0)
                    .ok_or(hr::DISP_E_TYPEMISMATCH)?;
                let b = bstr::of_units(t.as_slice());
                if b == 0 { Err(hr::E_OUTOFMEMORY) } else { Ok((vt::BSTR, b.to_le_bytes())) }
            }
        };
    }
    let r = cv::convert(val, target)?;
    Ok((r.vartype(), r.bytes()))
}

/// `HRESULT VariantChangeTypeEx(VARIANTARG *pvargDest, const VARIANTARG *pvarSrc, LCID lcid,
/// USHORT wFlags, VARTYPE vt)`: English (United States) only (D183, D321).
pub extern "system" fn VariantChangeTypeEx(dst: Ptr, src: Ptr, lcid: u32, flags: u16, to: u16) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    if !locale_ok(lcid) {
        return hr::E_INVALIDARG;
    }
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
    let (t, value) = match change(source, flags, to) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if dst != src {
        let c = VariantClear(nt_types::narrow(dst));
        if c != hr::S_OK {
            if t == vt::BSTR {
                bstr::free(u64::from_le_bytes(value));
            }
            return c;
        }
    } else {
        free_value(src, from);
    }
    set_vt(dst, t);
    set_value(dst, u64::from_le_bytes(value));
    hr::S_OK
}

/// `HRESULT VariantChangeType(VARIANTARG *pvargDest, const VARIANTARG *pvarSrc, USHORT wFlags,
/// VARTYPE vt)`
pub extern "system" fn VariantChangeType(dst: Ptr, src: Ptr, flags: u16, to: u16) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    VariantChangeTypeEx(nt_types::narrow(dst), nt_types::narrow(src), 0, flags, to)
}
