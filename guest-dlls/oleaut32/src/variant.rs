//! VARIANTs (D321, run r5's variant family): init, clear, copy, copy
//! through a reference, and `VariantChangeType(Ex)` over `com::variant`.

use com::hr;
use com::variant::{self as cv, EN_US, Val, vt};
use guest_common::ptr::{self, read_u16, read_u64, write_u16, write_u64};

use crate::bstr;
use crate::imports as k;
use crate::safearray;

/// A VARIANT's value field.
const VALUE: u64 = 8;
const SIZE: u64 = 24;

const VARIANT_ALPHABOOL: u16 = 0x2;
const VARIANT_LOCALBOOL: u16 = 0x10;

pub fn add_ref(p: u64) {
    ptr::call1(read_u64(read_u64(p) + 8), p);
}

pub fn release(p: u64) {
    ptr::call1(read_u64(read_u64(p) + 16), p);
}

/// `void VariantInit(VARIANTARG *pvarg)`: all 24 bytes zero (run r5).
pub extern "system" fn VariantInit(v: u64) {
    ptr::fill(v, SIZE, 0);
}

/// Free what a VARIANT of type `t` owns (its value at `v + VALUE`).
fn free_value(v: u64, t: u16) {
    if t & vt::BYREF != 0 {
        return;
    }
    if t & vt::ARRAY != 0 {
        safearray::SafeArrayDestroy(read_u64(v + VALUE));
        return;
    }
    match t {
        vt::BSTR => bstr::free(read_u64(v + VALUE)),
        vt::UNKNOWN | vt::DISPATCH => {
            let p = read_u64(v + VALUE);
            if p != 0 {
                release(p);
            }
        }
        vt::RECORD => {
            let info = read_u64(v + 16);
            if info != 0 {
                release(info);
            }
        }
        _ => {}
    }
}

/// `HRESULT VariantClear(VARIANTARG *pvarg)`: only `vt` changes (run r5);
/// a type it does not know is `DISP_E_BADVARTYPE`.
pub extern "system" fn VariantClear(v: u64) -> u32 {
    let t = read_u16(v);
    if !cv::known(t) {
        return hr::DISP_E_BADVARTYPE;
    }
    free_value(v, t);
    write_u16(v, vt::EMPTY);
    hr::S_OK
}

/// Deep copies of what `src` (24 bytes already copied into `dst`) owns.
fn deepen(dst: u64) -> u32 {
    let t = read_u16(dst);
    if t & vt::BYREF != 0 {
        return hr::S_OK;
    }
    if t & vt::ARRAY != 0 {
        let mut copy = 0u64;
        let r = safearray::SafeArrayCopy(read_u64(dst + VALUE), ptr::addr_of(&mut copy));
        write_u64(dst + VALUE, copy);
        if r != hr::S_OK {
            write_u16(dst, vt::EMPTY);
        }
        return r;
    }
    match t {
        vt::BSTR => {
            let s = read_u64(dst + VALUE);
            let c = bstr::dup(s);
            write_u64(dst + VALUE, c);
            if s != 0 && c == 0 {
                write_u16(dst, vt::EMPTY);
                return hr::E_OUTOFMEMORY;
            }
        }
        vt::UNKNOWN | vt::DISPATCH => {
            let p = read_u64(dst + VALUE);
            if p != 0 {
                add_ref(p);
            }
        }
        vt::RECORD => {
            let info = read_u64(dst + 16);
            if info != 0 {
                add_ref(info);
            }
        }
        _ => {}
    }
    hr::S_OK
}

/// `HRESULT VariantCopy(VARIANTARG *pvargDest, const VARIANTARG *pvargSrc)`
pub extern "system" fn VariantCopy(dst: u64, src: u64) -> u32 {
    if dst == src {
        return hr::S_OK;
    }
    if !cv::known(read_u16(src)) {
        return hr::DISP_E_BADVARTYPE;
    }
    let r = VariantClear(dst);
    if r != hr::S_OK {
        return r;
    }
    ptr::copy(dst, src, SIZE);
    deepen(dst)
}

/// The VARIANT a `VT_BYREF` one refers to, in `out` (24 bytes, shallow).
fn deref(src: u64, out: u64) -> u32 {
    let t = read_u16(src);
    let base = t & !vt::BYREF;
    let p = read_u64(src + VALUE);
    VariantInit(out);
    if base == vt::VARIANT {
        ptr::copy(out, p, SIZE);
        return hr::S_OK;
    }
    if base & vt::ARRAY != 0 || matches!(base, vt::BSTR | vt::UNKNOWN | vt::DISPATCH) {
        write_u64(out + VALUE, read_u64(p));
    } else if let Some(n) = cv::scalar_size(base) {
        ptr::copy(out + VALUE, p, n as u64);
    } else {
        return hr::DISP_E_BADVARTYPE;
    }
    write_u16(out, base);
    hr::S_OK
}

/// `HRESULT VariantCopyInd(VARIANT *pvarDest, const VARIANTARG *pvargSrc)`
pub extern "system" fn VariantCopyInd(dst: u64, src: u64) -> u32 {
    let t = read_u16(src);
    if !cv::known(t) {
        return hr::DISP_E_BADVARTYPE;
    }
    if t & vt::BYREF == 0 {
        return VariantCopy(dst, src);
    }
    let mut tmp = [0u64; 3];
    let r = deref(src, ptr::addr_of(&mut tmp));
    if r != hr::S_OK {
        return r;
    }
    let r = deepen(ptr::addr_of(&mut tmp));
    if r != hr::S_OK {
        return r;
    }
    // In place: the reference owned nothing to free.
    if dst != src {
        let c = VariantClear(dst);
        if c != hr::S_OK {
            free_value(ptr::addr_of(&mut tmp), read_u16(ptr::addr_of(&mut tmp)));
            return c;
        }
    }
    ptr::copy(dst, ptr::addr_of(&mut tmp), SIZE);
    hr::S_OK
}

/// The locales kernelbase has (D183): the defaults and English (US).
fn locale_ok(lcid: u32) -> bool {
    matches!(lcid, 0 | 0x400 | 0x800 | 0x409)
}

/// A DATE as text, through kernelbase's en-US formats.
fn date_text(d: f64) -> Result<u64, u32> {
    let p = cv::date_parts(d).ok_or(hr::DISP_E_OVERFLOW)?;
    // SYSTEMTIME: year, month, day of week, day, hour, minute, second, ms.
    let mut st = [p.year, p.month, p.day_of_week, p.day, p.hour, p.minute, p.second, 0u16];
    let mut out = [0u16; 128];
    let mut n = 0usize;
    if p.has_date {
        let r = k::GetDateFormatW(0x409, 0, ptr::addr_of(&mut st), 0, ptr::addr_of(&mut out), 64);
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
        let r = k::GetTimeFormatW(0x409, 0, ptr::addr_of(&mut st), 0, at, 64);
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
    let from = read_u16(src);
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
    let mut value = [0u8; 8];
    for (i, b) in value.iter_mut().enumerate() {
        *b = ptr::read_u8(src + VALUE + i as u64);
    }
    // From a BSTR: parse; to a BSTR: format.
    let val = if from == vt::BSTR {
        let s = read_u64(src + VALUE);
        let n = (bstr::byte_len(s) / 2) as usize;
        let mut units = [0u16; 512];
        let n = n.min(units.len());
        for (i, u) in units.iter_mut().take(n).enumerate() {
            *u = ptr::read_u16(s + 2 * i as u64);
        }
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
        Val::read(from, &value).ok_or(hr::DISP_E_BADVARTYPE)?
    };
    if target == vt::BSTR {
        return match val {
            Val::Null | Val::Error(_) => Err(hr::DISP_E_TYPEMISMATCH),
            Val::Date(d) => Ok((vt::BSTR, date_text(d)?.to_le_bytes())),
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
pub extern "system" fn VariantChangeTypeEx(dst: u64, src: u64, lcid: u32, flags: u16, to: u16) -> u32 {
    if !locale_ok(lcid) {
        return hr::E_INVALIDARG;
    }
    let mut tmp = [0u64; 3];
    let from = read_u16(src);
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
        let c = VariantClear(dst);
        if c != hr::S_OK {
            if t == vt::BSTR {
                bstr::free(u64::from_le_bytes(value));
            }
            return c;
        }
    } else {
        free_value(src, from);
    }
    write_u16(dst, t);
    for (i, &b) in value.iter().enumerate() {
        ptr::write_u8(dst + VALUE + i as u64, b);
    }
    hr::S_OK
}

/// `HRESULT VariantChangeType(VARIANTARG *pvargDest, const VARIANTARG *pvarSrc, USHORT wFlags,
/// VARTYPE vt)`
pub extern "system" fn VariantChangeType(dst: u64, src: u64, flags: u16, to: u16) -> u32 {
    VariantChangeTypeEx(dst, src, 0, flags, to)
}
