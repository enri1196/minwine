//! `VarFormat` and its kin (D1320), over the `automation` crate's `format`.

use alloc::vec::Vec;

use automation::digits::Digits;
use automation::format::{self as f, Host, LONGEST, MOST_BYTES, Weeks};
use automation::locale::{Item, Locale, lctype};
use automation::picture;
use com::hr;
use com::variant::{Val, vt};
use guest_common::com::BStr;
use guest_common::object::{OK, code};
use guest_common::ptr::{GuestPtr, read_bytes_into, start_of, start_of_mut, write_bytes};
use nt_types::abi::{CurrencyFmtW, NumberFmtW, Variant};

use crate::bstr::{self, Bstr, give_text};
use crate::convert::{self, How, Writer, flag};
use crate::imports as k;
use crate::imports::ProcessHeap;
use crate::locale::{LOCALE_USER_DEFAULT as USER, Texts};
use crate::variant::Operand;

/// What a format is applied with: a locale's texts.
struct Formats {
    how: How,
    texts: Texts,
}

impl Formats {
    /// The Hijri calendar is not there. Windows has it (native run r2).
    fn new(lcid: u32, flags: u32) -> Result<Formats, u32> {
        if flags & flag::CALENDAR_HIJRI != 0 {
            return Err(hr::E_INVALIDARG);
        }
        Ok(Formats { how: How { lcid, flags: 0, words: true }, texts: Texts::new(lcid, 0)? })
    }

    /// A setting that is a number.
    fn setting(&self, item: u32) -> u32 {
        self.texts.text(item).as_slice().iter().take(4).fold(0, |v, &c| v * 10 + u32::from(c.wrapping_sub(0x30) % 10))
    }
}

impl Locale for Formats {
    fn text(&self, item: u32) -> Item {
        if item == lctype::NONE { Item::EMPTY } else { self.texts.text(item) }
    }
}

impl Host for Formats {
    fn cased(&self, c: u16, upper: bool) -> u16 {
        const LCMAP_LOWERCASE: u32 = 0x100;
        const LCMAP_UPPERCASE: u32 = 0x200;
        let (mut from, mut to) = (c, c);
        let how = if upper { LCMAP_UPPERCASE } else { LCMAP_LOWERCASE };
        k::LCMapStringW(self.texts.lcid, how, GuestPtr::of(&mut from), 1, GuestPtr::of(&mut to), 1);
        to
    }

    fn plain(&self, v: Val, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
        let text = convert::to_text(v, &self.how)?;
        bstr::units(text.ptr()).iter().for_each(out);
        Ok(())
    }

    fn money(&self, v: Val, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
        amount(self, digits_of(v)?, &Options::DEFAULT, true, out)
    }

    fn parsed(&self, text: &[u16], date: bool) -> Result<Val, u32> {
        convert::from_text(|i| text.get(i).copied().unwrap_or(0), &self.how, if date { vt::DATE } else { vt::R8 })
    }
}

/// The units of a BSTR of this DLL's.
fn units(s: &Bstr) -> Result<Vec<u16, ProcessHeap>, u32> {
    let s = bstr::units(s.ptr());
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(s.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    v.extend(s.iter());
    Ok(v)
}

/// A format, as much of it as counts; NULL is an empty one.
fn format_at(s: GuestPtr<u16>) -> ([u16; LONGEST], usize) {
    let mut own = [0; LONGEST];
    let mut n = 0;
    while !s.is_null() && n < LONGEST {
        let c = s.add(n).read();
        if c == 0 {
            break;
        }
        own[n] = c;
        n += 1;
    }
    (own, n)
}

/// The first day and the first week. Learn's pages of these functions count
/// the days from 1 for Monday, those of Visual Basic's functions of the same
/// names from 1 for Sunday; the second is Windows' answer (native run r2,
/// `m11_b_p15_format`).
fn weeks(first_day: i32, first_week: i32, lcid: u32) -> Result<Weeks, u32> {
    let formats = Formats::new(lcid, 0)?;
    let first_day = match first_day {
        // LOCALE_IFIRSTDAYOFWEEK counts from 0 for Monday.
        0 => (formats.setting(lctype::IFIRSTDAYOFWEEK) as u8 + 1) % 7 + 1,
        1..=7 => first_day as u8,
        _ => return Err(hr::E_INVALIDARG),
    };
    let first_week = match first_week {
        // LOCALE_IFIRSTWEEKOFYEAR: 0 has 1 January, 1 is full, 2 has four
        // days.
        0 => [1, 3, 2][formats.setting(lctype::IFIRSTWEEKOFYEAR) as usize % 3],
        1..=3 => first_week as u8,
        _ => return Err(hr::E_INVALIDARG),
    };
    Ok(Weeks { first_day, first_week })
}

/// Apply tokens, or no format, to the program's VARIANT.
fn applied(v: GuestPtr<Variant>, format: &[u16], tokens: Option<&[u8]>, formats: &Formats) -> Result<Bstr, u32> {
    let mut w = Writer::new();
    let mut out = |c| w.push(c);
    let mut apply = |v| match tokens {
        Some(tokens) => f::apply(v, format, tokens, formats, &mut out),
        None => f::apply_none(v, formats, &mut out),
    };
    match Operand::read(v)? {
        Operand::Text(s) => apply(f::Operand::Text(&units(&s)?))?,
        Operand::Val(v) => apply(f::Operand::Value(v))?,
    }
    w.finish()
}

/// `HRESULT VarTokenizeFormatString(LPOLESTR pstrFormat, LPBYTE rgbTok, int
/// cbTok, int iFirstDay, int iFirstWeek, LCID lcid, int *pcbActual)`: the
/// symbols of a format are the same in every locale.
pub extern "system" fn VarTokenizeFormatString(
    format: GuestPtr<u16>,
    tokens: GuestPtr<u8>,
    room: i32,
    first_day: i32,
    first_week: i32,
    lcid: u32,
    actual: GuestPtr<i32>,
) -> u32 {
    code((|| {
        if tokens.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let weeks = weeks(first_day, first_week, lcid)?;
        let (format, n) = format_at(format);
        let mut own = [0u8; MOST_BYTES];
        let size = f::tokenize(&format[..n], weeks, &mut own)?;
        // Windows wants more room than it says it took (native run r2; that one
        // byte is enough is inferred).
        if size >= usize::try_from(room).unwrap_or(0) {
            return Err(hr::DISP_E_BUFFERTOOSMALL);
        }
        write_bytes(tokens, &own[..size]);
        if !actual.is_null() {
            actual.write(size as i32);
        }
        OK
    })())
}

/// `HRESULT VarFormatFromTokens(LPVARIANT pvarIn, LPOLESTR pstrFormat,
/// LPBYTE pbTokCur, ULONG dwFlags, BSTR *pbstrOut, LCID lcid)`: `S_OK` without
/// tokens too (native run r2; that the text is that of no format is inferred).
pub extern "system" fn VarFormatFromTokens(
    v: GuestPtr<Variant>,
    format: GuestPtr<u16>,
    tokens: GuestPtr<u8>,
    flags: u32,
    out: GuestPtr<GuestPtr<BStr>>,
    lcid: u32,
) -> u32 {
    code(give_text(out, || {
        let formats = Formats::new(lcid, flags)?;
        if tokens.is_null() {
            return applied(v, &[], None, &formats);
        }
        // The size that is checked is the one that is used: the program may write
        // there meanwhile.
        const HEADER: usize = 3;
        let mut own = [0u8; MOST_BYTES];
        read_bytes_into(tokens, &mut own[..HEADER]);
        let size = f::size([own[0], own[1], own[2]]).ok_or(hr::E_INVALIDARG)?;
        read_bytes_into(tokens.add(HEADER), &mut own[HEADER..size]);
        let (format, n) = format_at(format);
        applied(v, &format[..n], Some(&own[..size]), &formats)
    }))
}

/// `HRESULT VarFormat(LPVARIANT pvarIn, LPOLESTR pstrFormat, int iFirstDay,
/// int iFirstWeek, ULONG dwFlags, BSTR *pbstrOut)`
pub extern "system" fn VarFormat(
    v: GuestPtr<Variant>,
    format: GuestPtr<u16>,
    first_day: i32,
    first_week: i32,
    flags: u32,
    out: GuestPtr<GuestPtr<BStr>>,
) -> u32 {
    code(give_text(out, || {
        let formats = Formats::new(USER, flags)?;
        let weeks = weeks(first_day, first_week, USER)?;
        let (format, n) = format_at(format);
        let mut tokens = [0u8; MOST_BYTES];
        let size = f::tokenize(&format[..n], weeks, &mut tokens)?;
        applied(v, &format[..n], Some(&tokens[..size]), &formats)
    }))
}

// ------------------------------------------------------------ amounts

/// The choices of `VarFormatNumber`: -1 or -2 for what the settings say.
struct Options {
    digits: i32,
    lead: i32,
    parens: i32,
    group: i32,
}

impl Options {
    const DEFAULT: Options = Options { digits: -1, lead: -2, parens: -2, group: -2 };
}

/// A choice of yes (-1), no (0) or the setting (-2).
fn choice(c: i32, setting: impl Fn() -> bool) -> Result<bool, u32> {
    match c {
        -2 => Ok(setting()),
        -1 => Ok(true),
        0 => Ok(false),
        _ => Err(hr::E_INVALIDARG),
    }
}

/// `LOCALE_SGROUPING`'s text as the number `NUMBERFMT` has: "3;2;0" is 32.
fn grouping(item: &Item) -> u32 {
    let digits = item.as_slice().iter().filter_map(|&c| c.checked_sub(0x30).filter(|&d| d < 10));
    let v = digits.fold(0u32, |v, d| (v * 10 + u32::from(d)) % 1_000_000);
    if v.is_multiple_of(10) { v / 10 } else { v * 10 }
}

fn digits_of(v: Val) -> Result<Digits, u32> {
    Digits::of_value(v).ok_or(hr::DISP_E_TYPEMISMATCH)
}

/// Write a number or an amount of money by the settings and `o`.
fn amount(l: &Formats, x: Digits, o: &Options, money: bool, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    let pick = |a, b| if money { a } else { b };
    let digits = match o.digits {
        -1 => l.setting(pick(lctype::ICURRDIGITS, lctype::IDIGITS)),
        0..=99 => o.digits as u32,
        _ => return Err(hr::E_INVALIDARG),
    };
    let order = l.setting(pick(lctype::INEGCURR, lctype::INEGNUMBER));
    // The orders with parentheses, and what stands for each the other way
    // (inferred: the symbol stays where it was).
    let in_parens = |order| if money { matches!(order, 0 | 4 | 14 | 15) } else { order == 0 };
    let parens = choice(o.parens, || in_parens(order))?;
    let positive = l.setting(lctype::ICURRENCY);
    let order = match (parens, money) {
        _ if parens == in_parens(order) => order,
        (true, true) => [0, 4, 14, 15][positive as usize % 4],
        (true, false) => 0,
        (false, true) => [1, 5, 9, 8][positive as usize % 4],
        (false, false) => 1,
    };
    let group = choice(o.group, || true)?;
    let symbols = [
        l.text(pick(lctype::SMONDECIMALSEP, lctype::SDECIMAL)),
        l.text(pick(lctype::SMONTHOUSANDSEP, lctype::STHOUSAND)),
        l.text(lctype::SCURRENCY),
    ];
    let [decimal_sep, thousand_sep, currency_symbol] = &symbols;
    let mut number = NumberFmtW {
        num_digits: digits,
        leading_zero: choice(o.lead, || l.setting(lctype::ILZERO) != 0)?.into(),
        grouping: if group { grouping(&l.text(pick(lctype::SMONGROUPING, lctype::SGROUPING))) } else { 0 },
        decimal_sep: start_of(&decimal_sep.units).arg(),
        thousand_sep: start_of(&thousand_sep.units).arg(),
        negative_order: order,
        ..NumberFmtW::default()
    };
    let mut amount = CurrencyFmtW {
        num_digits: number.num_digits,
        leading_zero: number.leading_zero,
        grouping: number.grouping,
        decimal_sep: number.decimal_sep,
        thousand_sep: number.thousand_sep,
        negative_order: order,
        positive_order: positive,
        currency_symbol: start_of(&currency_symbol.units).arg(),
        ..CurrencyFmtW::default()
    };
    // The longest number is a double's, of 309 digits and those behind.
    let mut plain = [0u16; 512];
    let mut n = 0;
    x.rounded(digits as i32).write(digits as i32, &mut |c| {
        if n < plain.len() - 1 {
            plain[n] = c;
            n += 1;
        }
    });
    let mut text = [0u16; 1024];
    let room = text.len() as i32;
    let (from, to) = (start_of(&plain), start_of_mut(&mut text));
    let n = if money {
        k::GetCurrencyFormatW(l.texts.lcid, 0, from, GuestPtr::of(&mut amount), to, room)
    } else {
        k::GetNumberFormatW(l.texts.lcid, 0, from, GuestPtr::of(&mut number), to, room)
    };
    if n <= 0 {
        return Err(hr::E_INVALIDARG);
    }
    text[..n as usize - 1].iter().for_each(|&c| out(c));
    Ok(())
}

/// The number in the program's VARIANT; `None` for NULL.
fn number(v: GuestPtr<Variant>, l: &Formats) -> Result<Option<Digits>, u32> {
    let v = match Operand::read(v)? {
        Operand::Val(Val::Null) => return Ok(None),
        Operand::Val(v) => v,
        Operand::Text(s) => convert::from_text(convert::units_of(s.ptr()), &l.how, vt::R8)?,
    };
    digits_of(v).map(Some)
}

fn amount_text(v: GuestPtr<Variant>, o: &Options, flags: u32, money: bool, percent: bool) -> Result<Bstr, u32> {
    let l = Formats::new(USER, flags)?;
    let mut w = Writer::new();
    // NULL has no text (native run r2).
    let Some(x) = number(v, &l)? else { return w.finish() };
    // A percent sign stands behind the digits, within the parentheses.
    let mut close = false;
    amount(&l, if percent { x.shifted(2) } else { x }, o, money, &mut |c| match c {
        0x29 if percent => close = true,
        c => w.push(c),
    })?;
    if percent {
        w.push(b'%'.into());
    }
    if close {
        w.push(b')'.into());
    }
    w.finish()
}

/// `HRESULT VarFormatNumber(LPVARIANT pvarIn, int iNumDig, int iIncLead, int
/// iUseParens, int iGroup, ULONG dwFlags, BSTR *pbstrOut)`, and with `HOW`
/// `VarFormatCurrency` (1) and `VarFormatPercent` (2).
pub extern "system" fn amounts<const HOW: u8>(
    v: GuestPtr<Variant>,
    digits: i32,
    lead: i32,
    parens: i32,
    group: i32,
    flags: u32,
    out: GuestPtr<GuestPtr<BStr>>,
) -> u32 {
    code(give_text(out, || amount_text(v, &Options { digits, lead, parens, group }, flags, HOW == 1, HOW == 2)))
}

/// `HRESULT VarFormatDateTime(LPVARIANT pvarIn, int iNamedFormat, ULONG
/// dwFlags, BSTR *pbstrOut)`
pub extern "system" fn VarFormatDateTime(
    v: GuestPtr<Variant>,
    named: i32,
    flags: u32,
    out: GuestPtr<GuestPtr<BStr>>,
) -> u32 {
    code(give_text(out, || {
        let l = Formats::new(USER, flags)?;
        let symbols = match named {
            0 => "c",
            1 => "dddddd",
            2 => "ddddd",
            3 => "ttttt",
            4 => "hh:nn",
            _ => return Err(hr::E_INVALIDARG),
        };
        let mut format = [0u16; 8];
        let n = symbols.encode_utf16().zip(&mut format).map(|(c, slot)| *slot = c).count();
        let mut tokens = [0u8; 64];
        let size = f::tokenize(&format[..n], Weeks::default(), &mut tokens)?;
        applied(v, &format[..n], Some(&tokens[..size]), &l)
    }))
}

// ------------------------------------------------------------ names

/// `HRESULT VarMonthName(int iMonth, int fAbbrev, ULONG dwFlags, BSTR
/// *pbstrOut)`
pub extern "system" fn VarMonthName(month: i32, short: i32, flags: u32, out: GuestPtr<GuestPtr<BStr>>) -> u32 {
    code(give_text(out, || {
        let l = Formats::new(USER, flags)?;
        if !(1..=12).contains(&month) {
            return Err(hr::E_INVALIDARG);
        }
        let mut w = Writer::new();
        picture::month(month as u16, short != 0, &l, &mut |c| w.push(c));
        w.finish()
    }))
}

/// `HRESULT VarWeekdayName(int iWeekday, int fAbbrev, int iFirstDay, ULONG
/// dwFlags, BSTR *pbstrOut)`: the name of a day of a week that starts on
/// `iFirstDay`.
pub extern "system" fn VarWeekdayName(
    day: i32,
    short: i32,
    first_day: i32,
    flags: u32,
    out: GuestPtr<GuestPtr<BStr>>,
) -> u32 {
    code(give_text(out, || {
        let l = Formats::new(USER, flags)?;
        if !(1..=7).contains(&day) {
            return Err(hr::E_INVALIDARG);
        }
        let first = i32::from(weeks(first_day, 1, USER)?.first_day);
        let mut w = Writer::new();
        picture::weekday(((day + first - 2) % 7) as u16, short != 0, &l, &mut |c| w.push(c));
        w.finish()
    }))
}

guest_common::own_entry! {
    VarTokenizeFormatString => VarTokenizeFormatString,
    VarFormatFromTokens => VarFormatFromTokens,
    VarFormat => VarFormat,
    VarFormatNumber => amounts::<0>,
    VarFormatCurrency => amounts::<1>,
    VarFormatPercent => amounts::<2>,
    VarFormatDateTime => VarFormatDateTime,
    VarMonthName => VarMonthName,
    VarWeekdayName => VarWeekdayName,
}
