//! The conversion functions `Var<Type>From<Type>` (D1320): one function for
//! each kind of source, over `com::variant::convert`, the `automation`
//! crate's parsers and the locale's texts. `grid.rs` names each export's
//! types.

use alloc::vec::Vec;

use automation::date::{self, Udate};
use automation::locale::{Locale, lctype};
use automation::{number, picture};
use com::decimal::{Dec, MAX_SCALE};
use com::hr;
use com::variant::{self as cv, EN_US, Val, vt};
use guest_common::field;
use guest_common::object::{Answer, OK, code};
use guest_common::ptr::{self, GuestPtr, write_ptr};
use nt_types::Ptr;
use nt_types::abi::Decimal;

use crate::bstr::{self, Bstr};
use crate::dispatch;
use crate::imports as k;
use crate::imports::ProcessHeap;
use crate::locale::{self, Texts};

/// `VAR_*` flags (`oleauto.h`).
pub mod flag {
    pub const FOUR_DIGIT_YEARS: u32 = 0x80;
    pub const CALENDAR_HIJRI: u32 = 0x8;
    pub const CALENDAR_THAI: u32 = 0x20;
    /// `LOCALE_USE_NLS`.
    pub const USE_NLS: u32 = 0x1000_0000;
}

/// How a conversion with text is done.
#[derive(Clone, Copy, Debug)]
pub struct How {
    pub lcid: u32,
    /// `VAR_*` and `LOCALE_*` flags.
    pub flags: u32,
    /// Whether a Boolean becomes a word and not a number.
    pub words: bool,
}

impl How {
    fn texts(&self) -> Result<Texts, u32> {
        Texts::new(self.lcid, self.flags)
    }
}

/// `DECIMAL_NEG`.
const DECIMAL_NEG: u8 = 0x80;

/// A type of the grid: how an argument or an out-parameter holds it.
pub trait Kind {
    /// The argument by value.
    type Raw;
    const VT: u16;
    fn val(raw: Self::Raw) -> Result<Val, u32>;
}

macro_rules! kinds {
    ($($name:ident: $raw:ty, $vt:expr, |$v:ident| $val:expr;)*) => { $(
        #[derive(Clone, Copy, Debug)]
        pub struct $name;
        impl Kind for $name {
            type Raw = $raw;
            const VT: u16 = $vt;
            fn val($v: $raw) -> Result<Val, u32> { $val }
        }
    )* };
}

kinds! {
    I1: i8, vt::I1, |v| Ok(Val::Int(v.into(), vt::I1));
    UI1: u8, vt::UI1, |v| Ok(Val::Int(v.into(), vt::UI1));
    I2: i16, vt::I2, |v| Ok(Val::Int(v.into(), vt::I2));
    UI2: u16, vt::UI2, |v| Ok(Val::Int(v.into(), vt::UI2));
    I4: i32, vt::I4, |v| Ok(Val::Int(v.into(), vt::I4));
    UI4: u32, vt::UI4, |v| Ok(Val::Int(v.into(), vt::UI4));
    I8: i64, vt::I8, |v| Ok(Val::Int(v.into(), vt::I8));
    UI8: u64, vt::UI8, |v| Ok(Val::Int(v.into(), vt::UI8));
    R4: f32, vt::R4, |v| Ok(Val::R4(v));
    R8: f64, vt::R8, |v| Ok(Val::R8(v));
    Cy: i64, vt::CY, |v| Ok(Val::Cy(v));
    Date: f64, vt::DATE, |v| Ok(Val::Date(v));
    Bool: i16, vt::BOOL, |v| Ok(Val::Bool(v));
    // By reference, as every DECIMAL of the interface.
    Decimals: Ptr, vt::DECIMAL, |v| read_dec(nt_types::wide(v)).map(Val::Dec);
}

/// The DECIMAL at `p`. A power of ten above 28 or an unknown sign is none
/// ([MS-OAUT] 2.2.26).
pub fn read_dec(p: u64) -> Result<Dec, u32> {
    if p == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let d = GuestPtr::<Decimal>::new(p).read();
    if d.scale > MAX_SCALE || d.sign & !DECIMAL_NEG != 0 {
        return Err(hr::E_INVALIDARG);
    }
    Ok(Dec { neg: d.sign != 0, scale: d.scale, mant: u128::from(d.hi) << 64 | u128::from(d.lo) })
}

/// Write a DECIMAL but for its reserved field, which is `vt` in a VARIANT.
pub fn write_dec(p: u64, d: Dec) {
    let at = GuestPtr::<Decimal>::new(p);
    field!(at, Decimal.scale).write(d.scale);
    field!(at, Decimal.sign).write(if d.neg { DECIMAL_NEG } else { 0 });
    field!(at, Decimal.hi).write((d.mant >> 64) as u32);
    field!(at, Decimal.lo).write(d.mant as u64);
}

/// Write a value into the out-parameter of its type.
pub fn store(out: u64, v: Val) {
    if let Val::Dec(d) = v {
        return write_dec(out, d);
    }
    let n = cv::scalar_size(v.vartype()).unwrap_or(0);
    let at = GuestPtr::<u8>::new(out);
    for (i, &b) in v.bytes().iter().take(n).enumerate() {
        at.add(i).write(b);
    }
}

fn answer(out: Ptr, v: impl FnOnce() -> Result<Val, u32>) -> u32 {
    let out = nt_types::wide(out);
    code(if out == 0 {
        Err(hr::E_INVALIDARG)
    } else {
        v().and_then(|v| {
            store(out, v);
            OK
        })
    })
}

/// `HRESULT Var<T>From<S>(S in, T *pOut)`
pub extern "system" fn value<S: Kind, T: Kind>(v: S::Raw, out: Ptr) -> u32 {
    answer(out, || cv::convert(S::val(v)?, T::VT))
}

/// `HRESULT Var<T>FromStr(LPCOLESTR strIn, LCID lcid, ULONG dwFlags, T *pOut)`
pub extern "system" fn string<T: Kind>(s: Ptr, lcid: u32, flags: u32, out: Ptr) -> u32 {
    answer(out, || {
        let s = nt_types::wide(s);
        if s == 0 {
            return Err(hr::DISP_E_TYPEMISMATCH);
        }
        let at = GuestPtr::<u16>::new(s);
        from_text(|i| at.add(i).read(), &How { lcid, flags, words: true }, T::VT)
    })
}

/// `HRESULT Var<T>FromDisp(IDispatch *pdispIn, LCID lcid, T *pOut)`
pub extern "system" fn object<T: Kind>(obj: Ptr, lcid: u32, out: Ptr) -> u32 {
    answer(out, || {
        let v = dispatch::default_value(nt_types::wide(obj), lcid)?;
        v.changed(&How { lcid, flags: 0, words: true }, T::VT)?.val()
    })
}

/// `HRESULT VarBstrFrom<S>(S in, LCID lcid, ULONG dwFlags, BSTR *pbstrOut)`
pub extern "system" fn text<S: Kind>(v: S::Raw, lcid: u32, flags: u32, out: Ptr) -> u32 {
    code(give_text(out, || to_text(S::val(v)?, &How { lcid, flags, words: true })))
}

/// `HRESULT VarBstrFromDisp(IDispatch *pdispIn, LCID lcid, ULONG dwFlags,
/// BSTR *pbstrOut)`
pub extern "system" fn object_text(obj: Ptr, lcid: u32, flags: u32, out: Ptr) -> u32 {
    code(give_text(out, || {
        let v = dispatch::default_value(nt_types::wide(obj), lcid)?;
        v.changed(&How { lcid, flags, words: true }, vt::BSTR)?.into_text().ok_or(hr::DISP_E_TYPEMISMATCH)
    }))
}

/// Store the BSTR that `f` makes at `out`.
pub fn give_text(out: Ptr, f: impl FnOnce() -> Result<Bstr, u32>) -> Answer {
    let out = nt_types::wide(out);
    if out == 0 {
        return Err(hr::E_INVALIDARG);
    }
    write_ptr(out, f()?.into_raw());
    OK
}

/// The value of a text whose unit `i` is `at(i)`, 0 behind its end.
pub fn from_text(at: impl Fn(usize) -> u16, how: &How, to: u16) -> Result<Val, u32> {
    let texts = &how.texts()?;
    match to {
        vt::BOOL => {
            // Longer than any word there is, spaces aside, it is none.
            let mut word = [0u16; 64];
            let n = (0..word.len()).take_while(|&i| at(i) != 0).count();
            (0..n).for_each(|i| word[i] = at(i));
            match cv::parse_bool(&word[..n]) {
                Some(b) => Ok(Val::Bool(-i16::from(b))),
                None => cv::convert(number::from_text(at, texts, vt::R8)?, vt::BOOL),
            }
        }
        vt::DATE => date::parse(
            at,
            texts,
            how.flags & (date::flag::TIME_ONLY | date::flag::DATE_ONLY),
            locale::this_year(),
            |y| texts.century(y),
        )
        .map(Val::Date),
        _ => number::from_text(at, texts, to),
    }
}

/// A growing text.
#[derive(Debug)]
pub struct Writer {
    units: Vec<u16, ProcessHeap>,
    failed: bool,
}

impl Writer {
    pub fn new() -> Writer {
        Writer { units: Vec::new_in(ProcessHeap::new()), failed: false }
    }

    pub fn push(&mut self, c: u16) {
        self.failed |= self.units.try_reserve(1).is_err();
        if !self.failed {
            self.units.push(c);
        }
    }

    pub fn finish(self) -> Result<Bstr, u32> {
        if self.failed { Err(hr::E_OUTOFMEMORY) } else { Bstr::new(&self.units) }
    }
}

/// A scalar as text.
pub fn to_text(v: Val, how: &How) -> Result<Bstr, u32> {
    let texts = &how.texts()?;
    if let Val::Date(d) = v {
        return date_text(d, texts, how.flags);
    }
    let t = cv::format(v, EN_US, how.words).ok_or(hr::DISP_E_TYPEMISMATCH)?;
    if matches!(v, Val::Cy(_)) && how.flags & flag::USE_NLS != 0 {
        return currency_text(t.as_slice(), texts);
    }
    let mut w = Writer::new();
    for &c in t.as_slice() {
        if c == u16::from(b'.') {
            texts.text(lctype::SDECIMAL).as_slice().iter().for_each(|&c| w.push(c));
        } else {
            w.push(c);
        }
    }
    w.finish()
}

/// `number`, a plain decimal number, as `GetCurrencyFormat` writes it.
fn currency_text(number: &[u16], texts: &Texts) -> Result<Bstr, u32> {
    let mut plain = [0u16; 72];
    plain[..number.len()].copy_from_slice(number);
    let mut out = [0u16; 128];
    let (from, to) = (ptr::addr_of(&mut plain), ptr::addr_of(&mut out));
    let n = k::GetCurrencyFormatW(texts.lcid, texts.flags, from, 0, to, out.len() as i32);
    if n <= 0 { Err(hr::E_INVALIDARG) } else { Bstr::new(&out[..n as usize - 1]) }
}

/// A DATE in the locale's short date and time formats: only its time on day
/// 0, only its date at midnight, or what `flags` ask for.
pub fn date_text(d: f64, texts: &Texts, flags: u32) -> Result<Bstr, u32> {
    if flags & (flag::CALENDAR_HIJRI | flag::CALENDAR_THAI) != 0 {
        return Err(hr::E_INVALIDARG); // the Gregorian calendar only
    }
    let p = cv::date_parts(d).ok_or(hr::E_INVALIDARG)?;
    let u: Udate = date::unpack(d, 0)?;
    let (date_only, time_only) = (flags & date::flag::DATE_ONLY != 0, flags & date::flag::TIME_ONLY != 0);
    let day = date_only || p.has_date && !time_only;
    let time = !date_only && (p.has_time || !day);
    let mut w = Writer::new();
    if day {
        let short = texts.text(lctype::SSHORTDATE);
        picture::write(&u, short.as_slice(), flags & flag::FOUR_DIGIT_YEARS != 0, texts, &mut |c| w.push(c));
    }
    if time {
        if day {
            w.push(b' '.into());
        }
        let long = texts.text(lctype::STIMEFORMAT);
        picture::write(&u, long.as_slice(), false, texts, &mut |c| w.push(c));
    }
    w.finish()
}

/// The text of the BSTR `s`, whose unit `i` is 0 behind its end.
pub fn units_of(s: u64) -> impl Fn(usize) -> u16 {
    let n = (bstr::byte_len(s) / 2) as usize;
    move |i| if i < n { GuestPtr::<u16>::new(s).add(i).read() } else { 0 }
}
