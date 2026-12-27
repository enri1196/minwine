//! The formats of `VarFormat`: `VarTokenizeFormatString` makes tokens of a
//! format, `VarFormatFromTokens` applies them.
//!
//! The formats are those of Visual Basic's `Format`, whose page on Learn
//! describes every symbol. Its rules leave some things open; what is done then
//! is inferred, and marked so here.
//!
//! The tokens are this DLL's own (Learn gives them no layout): a header, then
//! up to four sections, each its kind, its tokens and an end. A literal is a
//! place in the format, which the caller passes again.

use com::hr;
use com::variant::{Val, convert, vt};

use crate::date::{Udate, unpack};
use crate::digits::Digits;
use crate::locale::{Locale, lctype};
use crate::picture;

/// "Format truncates format to 257 characters."
pub const LONGEST: usize = 257;

/// The bytes before the sections: a mark, the size of all, the first day of
/// the week, the first week of the year, and a named format.
const HEADER: usize = 6;
const MARK: u8 = 0xA5;

/// No format takes more bytes: a literal of one character takes four, and
/// each of the four sections two.
pub const MOST_BYTES: usize = HEADER + 4 * LONGEST + 8;

mod kind {
    /// No symbol but literals.
    pub const PLAIN: u8 = 1;
    pub const NUMBER: u8 = 2;
    pub const DATE: u8 = 3;
    pub const STRING: u8 = 4;
    /// Nothing at all.
    pub const EMPTY: u8 = 5;
}

mod token {
    pub const END: u8 = 0;
    /// Two bytes of the place in the format and one of the length follow.
    pub const LITERAL: u8 = 1;
    pub const TIME_SEPARATOR: u8 = 2;
    pub const DATE_SEPARATOR: u8 = 3;
    pub const ZERO: u8 = 0x10;
    pub const DIGIT: u8 = 0x11;
    pub const POINT: u8 = 0x12;
    pub const COMMA: u8 = 0x13;
    pub const PERCENT: u8 = 0x14;
    /// Plus [`LOWER`] and [`PLUS`].
    pub const EXPONENT: u8 = 0x18;
    pub const LOWER: u8 = 1;
    pub const PLUS: u8 = 2;
    pub const SPACE: u8 = 0x20;
    pub const NOTHING: u8 = 0x21;
    pub const LOWERCASE: u8 = 0x22;
    pub const UPPERCASE: u8 = 0x23;
    pub const LEFT_TO_RIGHT: u8 = 0x24;
    pub const GENERAL: u8 = 0x30;
    /// Plus the number of the letter, less one.
    pub const DAY: u8 = 0x31;
    pub const MONTH: u8 = 0x37;
    pub const WEEKDAY: u8 = 0x3B;
    pub const WEEK: u8 = 0x3C;
    pub const QUARTER: u8 = 0x3D;
    pub const DAY_OF_YEAR: u8 = 0x3E;
    pub const YEAR2: u8 = 0x3F;
    pub const YEAR4: u8 = 0x40;
    pub const HOUR: u8 = 0x41;
    pub const MINUTE: u8 = 0x43;
    pub const SECOND: u8 = 0x45;
    pub const TIME: u8 = 0x47;
    pub const AMPM: u8 = 0x48;
    pub const LOWER_AMPM: u8 = 0x49;
    pub const A_P: u8 = 0x4A;
    pub const LOWER_A_P: u8 = 0x4B;
    pub const LOCAL_AMPM: u8 = 0x4C;
}

/// The formats that have a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Named {
    /// No format at all.
    None,
    GeneralDate,
    LongDate,
    MediumDate,
    ShortDate,
    LongTime,
    MediumTime,
    ShortTime,
    GeneralNumber,
    Currency,
    Fixed,
    Standard,
    Percent,
    Scientific,
    YesNo,
    TrueFalse,
    OnOff,
}

const NAMES: [(&str, Named); 16] = [
    ("general date", Named::GeneralDate),
    ("long date", Named::LongDate),
    ("medium date", Named::MediumDate),
    ("short date", Named::ShortDate),
    ("long time", Named::LongTime),
    ("medium time", Named::MediumTime),
    ("short time", Named::ShortTime),
    ("general number", Named::GeneralNumber),
    ("currency", Named::Currency),
    ("fixed", Named::Fixed),
    ("standard", Named::Standard),
    ("percent", Named::Percent),
    ("scientific", Named::Scientific),
    ("yes/no", Named::YesNo),
    ("true/false", Named::TrueFalse),
    ("on/off", Named::OnOff),
];

impl Named {
    /// The format with symbols that says the same, if there is one.
    pub fn symbols(self) -> Option<&'static str> {
        Some(match self {
            Named::MediumDate => "dd-mmm-yy",
            Named::MediumTime => "hh:nn AM/PM",
            Named::ShortTime => "hh:nn",
            Named::Fixed => "0.00",
            Named::Standard => "#,##0.00",
            Named::Percent => "0.00%",
            Named::Scientific => "0.00E+00",
            Named::YesNo => "\"Yes\";\"Yes\";\"No\"",
            Named::TrueFalse => "\"True\";\"True\";\"False\"",
            Named::OnOff => "\"On\";\"On\";\"Off\"",
            Named::GeneralDate => "c",
            Named::LongDate => "dddddd",
            Named::ShortDate => "ddddd",
            Named::LongTime => "ttttt",
            Named::None | Named::GeneralNumber | Named::Currency => return None,
        })
    }
}

/// The settings a format is made with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Weeks {
    /// 1 for Sunday to 7 for Saturday.
    pub first_day: u8,
    /// 1, 2 or 3 as `VarFormat` says.
    pub first_week: u8,
}

struct Writer<'a> {
    out: &'a mut [u8],
    len: usize,
}

impl Writer<'_> {
    fn push(&mut self, b: u8) -> Result<(), u32> {
        *self.out.get_mut(self.len).ok_or(hr::DISP_E_BUFFERTOOSMALL)? = b;
        self.len += 1;
        Ok(())
    }

    fn literal(&mut self, place: usize, len: usize) -> Result<(), u32> {
        let (mut place, mut len) = (place, len);
        while len > 0 {
            let part = len.min(255);
            self.push(token::LITERAL)?;
            self.push(place as u8)?;
            self.push((place >> 8) as u8)?;
            self.push(part as u8)?;
            place += part;
            len -= part;
        }
        Ok(())
    }
}

fn lower(c: u16) -> u8 {
    u8::try_from(c).unwrap_or(0).to_ascii_lowercase()
}

/// Whether the format at `i` starts with `s`, in either case.
fn starts(f: &[u16], i: usize, s: &[u8]) -> bool {
    f.get(i..i + s.len()).is_some_and(|t| t.iter().zip(s).all(|(&a, &b)| lower(a) == b))
}

/// Make tokens of a format; the number of bytes they take. The first section
/// is all there is of a named format.
pub fn tokenize(format: &[u16], weeks: Weeks, out: &mut [u8]) -> Result<usize, u32> {
    let f = &format[..format.len().min(LONGEST)];
    let mut w = Writer { out, len: 0 };
    let named = match f.len() {
        0 => Named::None as u8,
        n => NAMES.iter().find(|(s, _)| s.len() == n && starts(f, 0, s.as_bytes())).map_or(0xFF, |&(_, n)| n as u8),
    };
    for b in [MARK, 0, 0, weeks.first_day, weeks.first_week, named] {
        w.push(b)?;
    }
    if named == 0xFF {
        let (mut i, mut all) = (0, kind::PLAIN);
        for _ in 0..4 {
            let of;
            (i, of) = section(f, i, all, &mut w)?;
            if all == kind::PLAIN {
                all = of;
            }
            if f.get(i) != Some(&u16::from(b';')) {
                break;
            }
            i += 1;
        }
    }
    let n = w.len;
    if let [_, low, high, ..] = w.out {
        [*low, *high] = (n as u16).to_le_bytes();
    }
    Ok(n)
}

/// The bytes tokens at the start of `head` take, if they are tokens.
pub fn size([mark, low, high]: [u8; 3]) -> Option<usize> {
    (mark == MARK).then(|| u16::from_le_bytes([low, high]).into()).filter(|&n| (HEADER..=MOST_BYTES).contains(&n))
}

/// The tokens of one section from `i` on, where it ends, and its kind. A
/// section is of the kind of those before it (inferred).
fn section(f: &[u16], mut i: usize, before: u8, w: &mut Writer) -> Result<(usize, u8), u32> {
    let start = i;
    let head = w.len;
    w.push(kind::EMPTY)?;
    let mut k = before;
    let mut after_hour = false;
    while let Some(&c) = f.get(i) {
        let low = lower(c);
        let run = f[i..].iter().take_while(|&&x| lower(x) == low).count();
        // A symbol of another kind than the section's is a literal (inferred).
        let number = matches!(k, kind::PLAIN | kind::NUMBER);
        let date = matches!(k, kind::PLAIN | kind::DATE);
        let string = matches!(k, kind::PLAIN | kind::STRING);
        let hour_before = core::mem::take(&mut after_hour);
        let mut is = |t: u8, n: usize, of: u8| -> Result<usize, u32> {
            w.push(t)?;
            k = of;
            Ok(n)
        };
        i += match low {
            b';' => break,
            b'"' => {
                let n = f[i + 1..].iter().take_while(|&&x| x != u16::from(b'"')).count();
                w.literal(i + 1, n)?;
                (n + 2).min(f.len() - i)
            }
            b'\\' => {
                let n = usize::from(i + 1 < f.len());
                w.literal(i + 1, n)?;
                1 + n
            }
            b':' => {
                after_hour = hour_before;
                w.push(token::TIME_SEPARATOR)?;
                1
            }
            b'/' => {
                w.push(token::DATE_SEPARATOR)?;
                1
            }
            b'0' if number => is(token::ZERO, 1, kind::NUMBER)?,
            b'#' if number => is(token::DIGIT, 1, kind::NUMBER)?,
            b'.' if number => is(token::POINT, 1, kind::NUMBER)?,
            b',' if number => is(token::COMMA, 1, kind::NUMBER)?,
            b'%' if number => is(token::PERCENT, 1, kind::NUMBER)?,
            b'e' if number && matches!(f.get(i + 1), Some(&(0x2B | 0x2D))) => {
                let plus = if f[i + 1] == u16::from(b'+') { token::PLUS } else { 0 };
                let small = if c == u16::from(b'e') { token::LOWER } else { 0 };
                is(token::EXPONENT + plus + small, 2, kind::NUMBER)?
            }
            b'@' if string => is(token::SPACE, 1, kind::STRING)?,
            b'&' if string => is(token::NOTHING, 1, kind::STRING)?,
            b'<' if string => is(token::LOWERCASE, 1, kind::STRING)?,
            b'>' if string => is(token::UPPERCASE, 1, kind::STRING)?,
            b'!' if string => is(token::LEFT_TO_RIGHT, 1, kind::STRING)?,
            b'c' if date => is(token::GENERAL, 1, kind::DATE)?,
            b'd' if date => {
                let n = run.min(6);
                is(token::DAY + n as u8 - 1, n, kind::DATE)?
            }
            b'm' if date => {
                let n = run.min(4);
                let first = if hour_before && n <= 2 { token::MINUTE } else { token::MONTH };
                is(first + n as u8 - 1, n, kind::DATE)?
            }
            b'w' if date => {
                let n = run.min(2);
                is(token::WEEKDAY + n as u8 - 1, n, kind::DATE)?
            }
            b'q' if date => is(token::QUARTER, 1, kind::DATE)?,
            // Three are taken as four (inferred).
            b'y' if date => {
                let t = [token::DAY_OF_YEAR, token::YEAR2, token::YEAR4, token::YEAR4][run.min(4) - 1];
                is(t, run.min(4), kind::DATE)?
            }
            b'h' if date => {
                after_hour = true;
                let n = run.min(2);
                is(token::HOUR + n as u8 - 1, n, kind::DATE)?
            }
            b'n' if date => {
                let n = run.min(2);
                is(token::MINUTE + n as u8 - 1, n, kind::DATE)?
            }
            b's' if date => {
                let n = run.min(2);
                is(token::SECOND + n as u8 - 1, n, kind::DATE)?
            }
            b't' if date && run >= 5 => is(token::TIME, 5, kind::DATE)?,
            b'a' if date && starts(f, i, b"am/pm") => {
                is(if c == u16::from(b'a') { token::LOWER_AMPM } else { token::AMPM }, 5, kind::DATE)?
            }
            b'a' if date && starts(f, i, b"a/p") => {
                is(if c == u16::from(b'a') { token::LOWER_A_P } else { token::A_P }, 3, kind::DATE)?
            }
            b'a' if date && starts(f, i, b"ampm") => is(token::LOCAL_AMPM, 4, kind::DATE)?,
            _ => {
                // White space does not come between an hour and its minutes.
                after_hour = hour_before && c == 0x20;
                w.literal(i, 1)?;
                1
            }
        };
    }
    if i > start {
        w.out[head] = k;
    }
    w.push(token::END)?;
    Ok((i, k))
}

/// What the caller does for a format.
pub trait Host: Locale {
    /// A character in the other case.
    fn cased(&self, c: u16, upper: bool) -> u16;
    /// A value as the text that conversion gives.
    fn plain(&self, v: Val, out: &mut dyn FnMut(u16)) -> Result<(), u32>;
    /// A value as an amount of money by the locale's settings.
    fn money(&self, v: Val, out: &mut dyn FnMut(u16)) -> Result<(), u32>;
    /// The number or, for `date`, the DATE a text says.
    fn parsed(&self, text: &[u16], date: bool) -> Result<Val, u32>;
}

/// The value a format is applied to.
#[derive(Clone, Copy, Debug)]
pub enum Operand<'a> {
    Value(Val),
    Text(&'a [u16]),
}

/// One section: its kind and its tokens.
#[derive(Clone, Copy)]
struct Section<'a> {
    kind: u8,
    tokens: &'a [u8],
}

/// The bytes the token at the start of `t` takes.
fn width(t: u8) -> usize {
    if t == token::LITERAL { 4 } else { 1 }
}

impl<'a> Section<'a> {
    /// The section at the start of `b` and the bytes it takes.
    fn read(b: &'a [u8]) -> Option<(Section<'a>, usize)> {
        let mut i = 1;
        while *b.get(i)? != token::END {
            i += width(b[i]);
        }
        Some((Section { kind: b[0], tokens: &b[1..i] }, i + 1))
    }

    fn each(self) -> impl Iterator<Item = &'a [u8]> + Clone {
        let mut rest = self.tokens;
        core::iter::from_fn(move || {
            let (one, more) = rest.split_at_checked(width(*rest.first()?))?;
            rest = more;
            Some(one)
        })
    }

    fn count(self, f: impl Fn(u8) -> bool) -> usize {
        self.each().filter(|t| f(t[0])).count()
    }
}

/// The literal of a token in the format.
fn literal(format: &[u16], t: &[u8], out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    let &[_, low, high, len] = t else { return Err(hr::E_INVALIDARG) };
    let place = usize::from(u16::from_le_bytes([low, high]));
    let text = format.get(place..place + usize::from(len)).ok_or(hr::E_INVALIDARG)?;
    text.iter().for_each(|&c| out(c));
    Ok(())
}

fn put(host: &dyn Host, item: u32, out: &mut dyn FnMut(u16)) {
    host.text(item).as_slice().iter().for_each(|&c| out(c));
}

/// Apply no format to a value.
pub fn apply_none(v: Operand, host: &dyn Host, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    apply_named(Named::None, v, Weeks::default(), host, out)
}

/// Apply tokens to a value.
pub fn apply(v: Operand, format: &[u16], tokens: &[u8], host: &dyn Host, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    let (head, mut rest) = tokens.split_at_checked(HEADER).ok_or(hr::E_INVALIDARG)?;
    let &[MARK, _, _, first_day, first_week, name] = head else { return Err(hr::E_INVALIDARG) };
    let weeks = Weeks { first_day, first_week };
    if name != 0xFF {
        let is = |n: &Named| *n as u8 == name;
        let named = NAMES.iter().map(|x| x.1).chain([Named::None]).find(is).ok_or(hr::E_INVALIDARG)?;
        return apply_named(named, v, weeks, host, out);
    }
    let none = Section { kind: kind::EMPTY, tokens: &[] };
    let (mut sections, mut n) = ([none; 4], 0);
    while !rest.is_empty() && n < 4 {
        let (s, used) = Section::read(rest).ok_or(hr::E_INVALIDARG)?;
        sections[n] = s;
        n += 1;
        rest = &rest[used..];
    }
    let first = sections[0];
    match (v, first.kind) {
        // Nothing makes nothing, whatever the format has, but for a second
        // section (native run r2 of "" and EMPTY; of NULL it is inferred).
        (Operand::Text([]) | Operand::Value(Val::Null | Val::Empty), kind::STRING) => {
            if n > 1 {
                string(&[], sections[1], format, host, out)
            } else {
                Ok(())
            }
        }
        (Operand::Value(Val::Null), _) => {
            if n == 4 {
                literals(sections[3], format, host, out)
            } else {
                Ok(())
            }
        }
        (Operand::Text(s), kind::STRING) => string(s, first, format, host, out),
        (Operand::Value(v), kind::STRING) => with_text(v, host, |s| string(s, first, format, host, out)),
        (Operand::Value(v), kind::DATE) => date(as_date(v)?, first, format, weeks, host, out),
        (Operand::Text(s), k) => match host.parsed(s, k == kind::DATE) {
            Ok(Val::Date(d)) => date(d, first, format, weeks, host, out),
            Ok(v) => number(v, &sections[..n], format, host, out),
            // A text that is no number is shown as it is (inferred).
            Err(_) => {
                s.iter().for_each(|&c| out(c));
                Ok(())
            }
        },
        (Operand::Value(v), _) => number(v, &sections[..n], format, host, out),
    }
}

/// Call `f` with a value's text.
fn with_text<T>(v: Val, host: &dyn Host, f: impl FnOnce(&[u16]) -> Result<T, u32>) -> Result<T, u32> {
    let mut text = [0u16; 128];
    let mut n = 0;
    host.plain(v, &mut |c| {
        if let Some(slot) = text.get_mut(n) {
            *slot = c;
            n += 1;
        }
    })?;
    f(&text[..n])
}

fn apply_named(named: Named, v: Operand, weeks: Weeks, host: &dyn Host, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    if let Some(symbols) = named.symbols() {
        let mut f = [0u16; 32];
        let n = symbols.encode_utf16().zip(&mut f).map(|(c, slot)| *slot = c).count();
        let mut tokens = [0; 128];
        let size = tokenize(&f[..n], weeks, &mut tokens)?;
        return apply(v, &f[..n], &tokens[..size], host, out);
    }
    let value = match v {
        Operand::Value(Val::Null) => return Ok(()),
        Operand::Value(v) => Ok(v),
        Operand::Text(s) if named != Named::None => host.parsed(s, false),
        Operand::Text(_) => Err(0),
    };
    match (v, value) {
        (_, Ok(v)) if named == Named::Currency => host.money(v, out),
        (_, Ok(v)) => host.plain(v, out),
        (Operand::Text(s), Err(_)) => {
            s.iter().for_each(|&c| out(c));
            Ok(())
        }
        (_, Err(e)) => Err(e),
    }
}

fn literals(s: Section, format: &[u16], host: &dyn Host, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    for t in s.each() {
        neutral(t, format, host, out)?;
    }
    Ok(())
}

/// A token that means the same everywhere; a symbol without a value is
/// nothing.
fn neutral(t: &[u8], format: &[u16], host: &dyn Host, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    match t[0] {
        token::LITERAL => return literal(format, t, out),
        token::TIME_SEPARATOR => put(host, lctype::STIME, out),
        token::DATE_SEPARATOR => put(host, lctype::SDATE, out),
        _ => {}
    }
    Ok(())
}

// -------------------------------------------------------------- strings

/// Fill the placeholders with the characters of `text`.
fn string(text: &[u16], s: Section, format: &[u16], host: &dyn Host, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    let place = |t: u8| matches!(t, token::SPACE | token::NOTHING);
    let places = s.count(place);
    let case = s.each().map(|t| t[0]).filter(|t| matches!(*t, token::LOWERCASE | token::UPPERCASE)).last();
    let forward = s.count(|t| t == token::LEFT_TO_RIGHT) > 0;
    let show = |out: &mut dyn FnMut(u16), text: &[u16]| {
        for &c in text {
            out(case.map_or(c, |t| host.cased(c, t == token::UPPERCASE)));
        }
    };
    if places == 0 {
        // Without a placeholder the text comes last.
        literals(s, format, host, out)?;
        show(out, text);
        return Ok(());
    }
    // The placeholders without a character. The characters without a
    // placeholder come after all the rest (native run r2).
    let blank = places.saturating_sub(text.len());
    let mut next = 0;
    let mut i = 0;
    for t in s.each() {
        if !place(t[0]) {
            neutral(t, format, host, out)?;
            continue;
        }
        let empty = if forward { i >= places - blank } else { i < blank };
        if empty {
            if t[0] == token::SPACE {
                out(b' '.into());
            }
        } else {
            show(out, &text[next..next + 1]);
            next += 1;
        }
        i += 1;
    }
    show(out, &text[next..]);
    Ok(())
}

// -------------------------------------------------------------- dates

/// The number of the day (0 is Sunday) in a week that starts on `first_day`.
fn day_in_week(day_of_week: u16, first_day: u8) -> u16 {
    (day_of_week + 7 - (u16::from(first_day.clamp(1, 7)) - 1)) % 7 + 1
}

/// The week of the year a day is in.
fn week(u: &Udate, weeks: Weeks) -> u16 {
    let days = |year: u16| if picture::is_leap(year) { 366 } else { 365i32 };
    // The day of the week of 1 January, 0 to 6 from the week's first day.
    let column = i32::from(day_in_week(u.day_of_week, weeks.first_day)) - 1;
    let of_year = i32::from(u.day_of_year) - 1;
    let start = |column: i32, of_year: i32| (column - of_year).rem_euclid(7);
    // The day of the year the first week starts on, by the column of
    // 1 January.
    let first = |c: i32| match weeks.first_week {
        2 if c > 3 => 7 - c,
        3 if c > 0 => 7 - c,
        _ => -c,
    };
    let jan1 = start(column, of_year);
    let this = first(jan1);
    if of_year < this {
        // In the last week of the year before.
        let before = days(u.year - 1);
        let c = (jan1 - before).rem_euclid(7);
        return ((before + of_year - first(c)) / 7 + 1) as u16;
    }
    let next = days(u.year) + first((jan1 + days(u.year)).rem_euclid(7));
    // Only where a week belongs to one year does the next year's first one
    // take days of this.
    if weeks.first_week == 2 && of_year >= next {
        return 1;
    }
    ((of_year - this) / 7 + 1) as u16
}

fn as_date(v: Val) -> Result<f64, u32> {
    match convert(v, vt::DATE)? {
        Val::Date(d) => Ok(d),
        _ => Err(hr::DISP_E_TYPEMISMATCH),
    }
}

fn date(
    d: f64,
    s: Section,
    format: &[u16],
    weeks: Weeks,
    host: &dyn Host,
    out: &mut dyn FnMut(u16),
) -> Result<(), u32> {
    let u = unpack(d, 0)?;
    let halves = s.count(|t| (token::AMPM..=token::LOCAL_AMPM).contains(&t)) > 0;
    let hour = if !halves {
        u.hour
    } else if u.hour.is_multiple_of(12) {
        12
    } else {
        u.hour % 12
    };
    let morning = u.hour < 12;
    let write = |s: &str, out: &mut dyn FnMut(u16)| s.encode_utf16().for_each(&mut *out);
    let base: &dyn Locale = host;
    for t in s.each() {
        let t0 = t[0];
        let mut number = |v: u16, first: u8| picture::digits(v.into(), usize::from(t0 - first) + 1, out);
        match t0 {
            token::GENERAL => host.plain(Val::Date(d), out)?,
            0x31 | 0x32 => number(u.day, token::DAY),
            0x33 | 0x34 => picture::weekday(u.day_of_week, t0 == 0x33, base, out),
            0x35 | 0x36 => {
                let item = if t0 == 0x35 { lctype::SSHORTDATE } else { lctype::SLONGDATE };
                picture::write(&u, host.text(item).as_slice(), false, base, out);
            }
            0x37 | 0x38 => number(u.month, token::MONTH),
            0x39 | 0x3A => picture::month(u.month, t0 == 0x39, base, out),
            token::WEEKDAY => picture::digits(day_in_week(u.day_of_week, weeks.first_day).into(), 1, out),
            token::WEEK => picture::digits(week(&u, weeks).into(), 1, out),
            token::QUARTER => picture::digits(((u.month - 1) / 3 + 1).into(), 1, out),
            token::DAY_OF_YEAR => picture::digits(u.day_of_year.into(), 1, out),
            token::YEAR2 => picture::digits((u.year % 100).into(), 2, out),
            token::YEAR4 => picture::digits(u.year.into(), 4, out),
            0x41 | 0x42 => number(hour, token::HOUR),
            0x43 | 0x44 => number(u.minute, token::MINUTE),
            0x45 | 0x46 => number(u.second, token::SECOND),
            token::TIME => picture::write(&u, host.text(lctype::STIMEFORMAT).as_slice(), false, base, out),
            token::AMPM => write(if morning { "AM" } else { "PM" }, out),
            token::LOWER_AMPM => write(if morning { "am" } else { "pm" }, out),
            token::A_P => write(if morning { "A" } else { "P" }, out),
            token::LOWER_A_P => write(if morning { "a" } else { "p" }, out),
            token::LOCAL_AMPM => put(host, if morning { lctype::S1159 } else { lctype::S2359 }, out),
            _ => neutral(t, format, host, out)?,
        }
    }
    Ok(())
}

// -------------------------------------------------------------- numbers

fn number(v: Val, sections: &[Section], format: &[u16], host: &dyn Host, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    let mut x = Digits::of_value(v).ok_or(hr::DISP_E_TYPEMISMATCH)?;
    // Which section a value takes; one with nothing in it is the first's.
    let taken = if x.is_zero() { 2 } else { usize::from(x.negative) };
    let mut taken = if sections.get(taken).is_none_or(|s| s.kind == kind::EMPTY) { 0 } else { taken };
    let mut s = *sections.get(taken).ok_or(hr::E_INVALIDARG)?;
    if s.kind == kind::EMPTY {
        return host.plain(v, out);
    }
    if s.kind != kind::PLAIN && x.negative {
        // A number that shows as zero has no sign, and takes the first section
        // (both native run r2).
        let p = shape(s);
        if !p.scientific && x.shifted(p.scale).rounded(p.behind).is_zero() {
            (taken, s, x.negative) = (0, sections[0], false);
        }
    }
    let minus = x.negative && taken == 0;
    if s.kind == kind::PLAIN {
        // No symbol shows the number, but its sign is there (native run r2).
        if minus {
            out(b'-'.into());
        }
        return literals(s, format, host, out);
    }
    digits(x, minus, s, format, host, out)
}

fn is_place(t: u8) -> bool {
    matches!(t, token::ZERO | token::DIGIT)
}

/// How a section shows a number.
#[derive(Default)]
struct Shape {
    /// Placeholders before the point, behind it, and of the exponent.
    before: i32,
    behind: i32,
    exponent: usize,
    /// Which placeholder of those before the point the first `0` is, from the
    /// left, and behind it the last.
    first_zero: Option<i32>,
    last_zero: i32,
    point: bool,
    grouped: bool,
    /// Powers of ten to multiply by.
    scale: i32,
    scientific: bool,
}

fn shape(s: Section) -> Shape {
    let mut p = Shape::default();
    // Commas since the last placeholder before the point.
    let mut commas = 0;
    let count = s.each().filter(|t| matches!(t[0], token::EXPONENT..=0x1B)).count();
    let mut exponents = 0;
    for t in s.each() {
        match t[0] {
            t if is_place(t) && exponents > 0 => p.exponent += 1,
            t if is_place(t) && p.point => {
                p.behind += 1;
                if t == token::ZERO {
                    p.last_zero = p.behind;
                }
            }
            t if is_place(t) => {
                // Between placeholders a comma groups.
                p.grouped |= commas > 0 && p.before > 0;
                commas = 0;
                if t == token::ZERO && p.first_zero.is_none() {
                    p.first_zero = Some(p.before);
                }
                p.before += 1;
            }
            token::POINT => {
                p.scale -= if p.point { 0 } else { 3 * commas };
                p.point = true;
                commas = 0;
            }
            token::COMMA => commas += 1,
            // One before every digit is a character alone (native run r2).
            token::PERCENT if p.point || p.before > 0 => p.scale += 2,
            token::EXPONENT..=0x1B => exponents += 1,
            _ => {}
        }
    }
    if !p.point && p.before > 0 {
        p.scale -= 3 * commas;
    }
    p.scientific = count > 0 && p.exponent > 0;
    p
}

fn digits(
    x: Digits,
    minus: bool,
    s: Section,
    format: &[u16],
    host: &dyn Host,
    out: &mut dyn FnMut(u16),
) -> Result<(), u32> {
    let p = shape(s);
    let mut x = x.shifted(p.scale);
    let mut exponent = 0;
    if p.scientific {
        if !x.is_zero() {
            // As many digits before the point as there are placeholders.
            exponent = x.point - p.before;
            x = x.shifted(-exponent).rounded(p.behind);
            if x.point > p.before {
                exponent += 1;
                x = x.shifted(-1);
            }
        }
    } else {
        x = x.rounded(p.behind);
    }
    if minus {
        out(b'-'.into());
    }
    let groups = Groups::new(if p.grouped { Some(host) } else { None });
    let grouping = host.text(if p.grouped { lctype::STHOUSAND } else { lctype::NONE });
    let digit = |place: i32, out: &mut dyn FnMut(u16)| {
        out(u16::from(b'0' + x.at(place)));
        if groups.ends(place) {
            grouping.as_slice().iter().for_each(|&c| out(c));
        }
    };
    let zeros_from = p.first_zero.map_or(0, |z| p.before - z);
    let shown = x.point.max(zeros_from);
    let (mut before, mut behind, mut point, mut power) = (0, 0, false, None);
    let last = x.decimals().max(p.last_zero);
    let mut exponent_left = p.exponent;
    for t in s.each() {
        match t[0] {
            t if is_place(t) => {
                if let Some(plus) = power.take() {
                    // The first placeholder of the exponent stands for all.
                    if exponent < 0 {
                        out(b'-'.into());
                    } else if plus {
                        out(b'+'.into());
                    }
                    picture::digits(exponent.unsigned_abs(), exponent_left, out);
                    exponent_left = 0;
                } else if exponent_left == 0 && p.scientific {
                } else if point {
                    behind += 1;
                    if behind <= last {
                        digit(-behind, out);
                    }
                } else {
                    let place = p.before - 1 - before;
                    if before == 0 {
                        // The digits left of every placeholder.
                        (p.before..shown).rev().for_each(|i| digit(i, out));
                    }
                    before += 1;
                    if place < shown {
                        digit(place, out);
                    }
                }
            }
            token::POINT if !point && power.is_none() => {
                if p.before == 0 && !p.scientific {
                    (0..x.point).rev().for_each(|i| digit(i, out));
                }
                point = true;
                put(host, lctype::SDECIMAL, out);
            }
            token::PERCENT => out(b'%'.into()),
            e @ token::EXPONENT..=0x1B => {
                out(if e & token::LOWER != 0 { b'e' } else { b'E' }.into());
                if p.scientific && exponent_left > 0 {
                    power = Some(e & token::PLUS != 0);
                } else {
                    out(if e & token::PLUS != 0 { b'+' } else { b'-' }.into());
                }
            }
            _ => neutral(t, format, host, out)?,
        }
    }
    Ok(())
}

/// Where the digits before the point are grouped (`LOCALE_SGROUPING`: sizes
/// from the right, a 0 repeats the one before).
struct Groups {
    sizes: [u8; 8],
    len: usize,
}

impl Groups {
    fn new(locale: Option<&dyn Host>) -> Groups {
        let mut g = Groups { sizes: [0; 8], len: 0 };
        if let Some(locale) = locale {
            for c in locale.text(lctype::SGROUPING).as_slice() {
                if let Some(d) = c.checked_sub(0x30).filter(|&d| d < 10)
                    && let Some(slot) = g.sizes.get_mut(g.len)
                {
                    *slot = d as u8;
                    g.len += 1;
                }
            }
        }
        g
    }

    /// Whether a group ends to the right of the digit worth `10^place`, so
    /// that a separator follows it.
    fn ends(&self, place: i32) -> bool {
        let (mut at, mut size) = (0, 0);
        let sizes = &self.sizes[..self.len];
        for &s in sizes {
            if s == 0 {
                return size > 0 && place > at && (place - at) % size == 0;
            }
            size = s.into();
            at += size;
            if place == at {
                return true;
            }
        }
        false
    }
}
