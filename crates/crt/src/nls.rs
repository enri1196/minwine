//! Locale basics behind kernelbase's `GetLocaleInfo*`, `GetDateFormatW`,
//! `GetTimeFormatW` and `CompareStringW` (D183, D185): D107's one locale,
//! English (United States), without guest memory.
//!
//! - [`info`]: the declared LCTYPE table;
//! - [`format_date`] and [`format_time`]: Learn's format pictures;
//! - [`compare`]: the documented word and string sorts over the root
//!   DUCET collation ([`crate::collation`], D185).

use core::cmp::Ordering;

/// What [`info`] knows about an LCTYPE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Info {
    /// The text, and the number `LOCALE_RETURN_NUMBER` gives for an `I`
    /// field.
    Value(&'static str, Option<u32>),
    /// A documented LCTYPE this subset does not retain.
    Unretained,
    /// Not an LCTYPE.
    Invalid,
}

/// The retained fields of English (United States): (LCTYPE, text, number
/// base for `LOCALE_RETURN_NUMBER`). D183 lists the sources; every text
/// is checked against the oracle.
const TABLE: &[(u32, &str, u32)] = &[
    (0x01, "0409", 16),                   // LOCALE_ILANGUAGE
    (0x02, "English (United States)", 0), // LOCALE_SLANGUAGE
    (0x03, "ENU", 0),                     // LOCALE_SABBREVLANGNAME
    (0x04, "English", 0),                 // LOCALE_SNATIVELANGNAME
    (0x05, "1", 10),                      // LOCALE_ICOUNTRY
    (0x06, "United States", 0),           // LOCALE_SCOUNTRY
    (0x07, "USA", 0),                     // LOCALE_SABBREVCTRYNAME
    (0x08, "United States", 0),           // LOCALE_SNATIVECTRYNAME
    (0x09, "0409", 16),                   // LOCALE_IDEFAULTLANGUAGE
    (0x0a, "1", 10),                      // LOCALE_IDEFAULTCOUNTRY
    (0x0b, "437", 10),                    // LOCALE_IDEFAULTCODEPAGE
    (0x0c, ",", 0),                       // LOCALE_SLIST
    (0x0d, "1", 10),                      // LOCALE_IMEASURE
    (0x0e, ".", 0),                       // LOCALE_SDECIMAL
    (0x0f, ",", 0),                       // LOCALE_STHOUSAND
    (0x10, "3;0", 0),                     // LOCALE_SGROUPING
    (0x11, "2", 10),                      // LOCALE_IDIGITS
    (0x12, "1", 10),                      // LOCALE_ILZERO
    (0x13, "0123456789", 0),              // LOCALE_SNATIVEDIGITS
    (0x14, "$", 0),                       // LOCALE_SCURRENCY
    (0x15, "USD", 0),                     // LOCALE_SINTLSYMBOL
    (0x16, ".", 0),                       // LOCALE_SMONDECIMALSEP
    (0x17, ",", 0),                       // LOCALE_SMONTHOUSANDSEP
    (0x18, "3;0", 0),                     // LOCALE_SMONGROUPING
    (0x19, "2", 10),                      // LOCALE_ICURRDIGITS
    (0x1a, "2", 10),                      // LOCALE_IINTLCURRDIGITS
    (0x1b, "0", 10),                      // LOCALE_ICURRENCY
    (0x1c, "0", 10),                      // LOCALE_INEGCURR
    (0x1d, "/", 0),                       // LOCALE_SDATE
    (0x1e, ":", 0),                       // LOCALE_STIME
    (0x1f, "M/d/yyyy", 0),                // LOCALE_SSHORTDATE
    (0x20, "dddd, MMMM d, yyyy", 0),      // LOCALE_SLONGDATE
    (0x21, "0", 10),                      // LOCALE_IDATE
    (0x22, "0", 10),                      // LOCALE_ILDATE
    (0x23, "0", 10),                      // LOCALE_ITIME
    (0x24, "1", 10),                      // LOCALE_ICENTURY
    (0x25, "0", 10),                      // LOCALE_ITLZERO
    (0x26, "0", 10),                      // LOCALE_IDAYLZERO
    (0x27, "0", 10),                      // LOCALE_IMONLZERO
    (0x28, "AM", 0),                      // LOCALE_S1159
    (0x29, "PM", 0),                      // LOCALE_S2359
    (0x50, "", 0),                        // LOCALE_SPOSITIVESIGN
    (0x51, "-", 0),                       // LOCALE_SNEGATIVESIGN
    (0x52, "3", 10),                      // LOCALE_IPOSSIGNPOSN
    (0x53, "0", 10),                      // LOCALE_INEGSIGNPOSN
    (0x54, "1", 10),                      // LOCALE_IPOSSYMPRECEDES
    (0x55, "0", 10),                      // LOCALE_IPOSSEPBYSPACE
    (0x56, "1", 10),                      // LOCALE_INEGSYMPRECEDES
    (0x57, "0", 10),                      // LOCALE_INEGSEPBYSPACE
    (0x59, "en", 0),                      // LOCALE_SISO639LANGNAME
    (0x5a, "US", 0),                      // LOCALE_SISO3166CTRYNAME
    (0x5c, "en-US", 0),                   // LOCALE_SNAME
    (0x5d, "h:mm:ss", 0),                 // LOCALE_SDURATION (D1279)
    (0x67, "eng", 0),                     // LOCALE_SISO639LANGNAME2
    (0x68, "USA", 0),                     // LOCALE_SISO3166CTRYNAME2
    (0x6c, "Latn;", 0),                   // LOCALE_SSCRIPTS (D1279)
    (0x6d, "en", 0),                      // LOCALE_SPARENT
    (0x78, "MMMM d", 0),                  // LOCALE_SMONTHDAY (D1279)
    (0x79, "h:mm tt", 0),                 // LOCALE_SSHORTTIME
    (0x1001, "English", 0),               // LOCALE_SENGLISHLANGUAGENAME
    (0x1002, "United States", 0),         // LOCALE_SENGLISHCOUNTRYNAME
    (0x1003, "h:mm:ss tt", 0),            // LOCALE_STIMEFORMAT
    (0x1004, "1252", 10),                 // LOCALE_IDEFAULTANSICODEPAGE
    (0x1005, "0", 10),                    // LOCALE_ITIMEMARKPOSN
    (0x1006, "MMMM yyyy", 0),             // LOCALE_SYEARMONTH
    (0x1007, "US Dollar", 0),             // LOCALE_SENGCURRNAME
    (0x1008, "US Dollar", 0),             // LOCALE_SNATIVECURRNAME
    (0x1009, "1", 10),                    // LOCALE_ICALENDARTYPE
    (0x100a, "1", 10),                    // LOCALE_IPAPERSIZE
    (0x100c, "6", 10),                    // LOCALE_IFIRSTDAYOFWEEK
    (0x100d, "0", 10),                    // LOCALE_IFIRSTWEEKOFYEAR
    (0x100e, "", 0),                      // LOCALE_SMONTHNAME13
    (0x100f, "", 0),                      // LOCALE_SABBREVMONTHNAME13
    (0x1010, "1", 10),                    // LOCALE_INEGNUMBER
    (0x1011, "10000", 10),                // LOCALE_IDEFAULTMACCODEPAGE
    (0x1014, "1", 10),                    // LOCALE_IDIGITSUBSTITUTION (D1279)
];

/// LOCALE_SDAYNAME1..7 (Monday first) and the abbreviations.
pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub const ABBREV_DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
/// LOCALE_SSHORTESTDAYNAME1..7 (D1279).
pub const SHORTEST_DAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
/// LOCALE_SMONTHNAME1..12 and the abbreviations.
pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub const ABBREV_MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The default pictures (LOCALE_SSHORTDATE, LOCALE_SLONGDATE,
/// LOCALE_SYEARMONTH, LOCALE_STIMEFORMAT).
pub const SHORT_DATE: &str = "M/d/yyyy";
pub const LONG_DATE: &str = "dddd, MMMM d, yyyy";
pub const YEAR_MONTH: &str = "MMMM yyyy";
pub const TIME_FORMAT: &str = "h:mm:ss tt";
/// The Gregorian era string `g` prints (unverified on Windows, D183).
pub const ERA: &str = "A.D.";

/// The LCTYPE `lctype` (without the combining flags).
pub fn info(lctype: u32) -> Info {
    let text = match lctype {
        0x2a..=0x30 => Some((DAYS[(lctype - 0x2a) as usize], 0)),
        0x31..=0x37 => Some((ABBREV_DAYS[(lctype - 0x31) as usize], 0)),
        0x38..=0x43 => Some((MONTHS[(lctype - 0x38) as usize], 0)),
        0x60..=0x66 => Some((SHORTEST_DAYS[(lctype - 0x60) as usize], 0)),
        0x44..=0x4f => Some((ABBREV_MONTHS[(lctype - 0x44) as usize], 0)),
        _ => TABLE.iter().find(|e| e.0 == lctype).map(|e| (e.1, e.2)),
    };
    match text {
        Some((t, 0)) => Info::Value(t, None),
        Some((t, radix)) => Info::Value(t, u32::from_str_radix(t, radix).ok()),
        // The documented LCTYPE ranges (winnls.h).
        None if matches!(lctype, 0x01..=0x7c | 0x1001..=0x1014) => Info::Unretained,
        None => Info::Invalid,
    }
}

/// A validated date: the day of the week is computed (Learn: an
/// incorrect one is replaced).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    /// 0 = Sunday, as SYSTEMTIME.
    pub weekday: u16,
}

/// The date of SYSTEMTIME members, or `None` out of range. Learn: the
/// earliest date is January 1, 1601; SYSTEMTIME's years end at 30827.
pub fn date(year: u16, month: u16, day: u16) -> Option<Date> {
    if !(1601..=30827).contains(&year) || !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    let leap = crate::calendar::is_leap(i64::from(year));
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][usize::from(month - 1)];
    if day > days {
        return None;
    }
    let n = crate::calendar::days_from_civil(i64::from(year), i64::from(month), i64::from(day));
    // 1970-01-01 was a Thursday.
    let weekday = (n + 4).rem_euclid(7) as u16;
    Some(Date { year, month, day, weekday })
}

/// Whether time members are in range (milliseconds included).
pub fn valid_time(hour: u16, minute: u16, second: u16, ms: u16) -> bool {
    hour < 24 && minute < 60 && second < 60 && ms < 1000
}

fn put_str(out: &mut impl FnMut(u16), s: &str) {
    s.encode_utf16().for_each(&mut *out);
}

pub(crate) fn put_num(out: &mut impl FnMut(u16), v: u32, min_digits: usize) {
    let mut d = [0u16; 10];
    let mut n = 0;
    let mut x = v;
    while x != 0 || n == 0 {
        d[n] = u16::from(b'0') + (x % 10) as u16;
        x /= 10;
        n += 1;
    }
    while n < min_digits {
        d[n] = u16::from(b'0');
        n += 1;
    }
    for i in (0..n).rev() {
        out(d[i]);
    }
}

pub(crate) const QUOTE: u16 = b'\'' as u16;

/// Copy quoted text starting after its opening quote at `i`: `''` inside
/// is a quote; returns the index after the closing quote (or the end).
pub(crate) fn quoted(pic: &impl Fn(usize) -> u16, mut i: usize, out: &mut impl FnMut(u16)) -> usize {
    loop {
        match pic(i) {
            0 => return i,
            QUOTE if pic(i + 1) == QUOTE => {
                out(QUOTE);
                i += 2;
            }
            QUOTE => return i + 1,
            c => {
                out(c);
                i += 1;
            }
        }
    }
}

/// How many times the unit at `i` repeats.
pub(crate) fn run(pic: &impl Fn(usize) -> u16, i: usize) -> usize {
    let c = pic(i);
    let mut n = 1;
    while pic(i + n) == c {
        n += 1;
    }
    n
}

/// What a date picture prints: a date with its names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts<'a> {
    pub year: u32,
    /// The fewest digits `yyyy` prints.
    pub year_digits: usize,
    pub month: u32,
    pub day: u32,
    /// 0 = Sunday, as SYSTEMTIME.
    pub weekday: u16,
    pub month_name: &'a str,
    pub month_abbrev: &'a str,
    pub era: &'a str,
    /// A reading mark before each picture, or 0.
    pub mark: u16,
}

impl Parts<'static> {
    /// Those of a Gregorian date with the English names of both locales.
    pub fn english(year: u32, month: u32, day: u32, weekday: u16) -> Self {
        let (month_name, month_abbrev) = (MONTHS[month as usize - 1], ABBREV_MONTHS[month as usize - 1]);
        Parts { year, year_digits: 1, month, day, weekday, month_name, month_abbrev, era: ERA, mark: 0 }
    }
}

/// Format the Gregorian date `d` by the date picture `pic`.
pub fn format_date(pic: impl Fn(usize) -> u16, d: &Date, out: &mut impl FnMut(u16)) {
    let parts = Parts::english(u32::from(d.year), u32::from(d.month), u32::from(d.day), d.weekday);
    format_parts(pic, &parts, out);
}

/// Format `d` by the date picture `pic` (read until a 0 unit). Learn's
/// "Day, Month, Year, and Era Format Pictures" and GetDateFormatEx's
/// remarks: more than four `d`/`M` mean four, `y` means `yy`, three or
/// more `y` mean `yyyy`. D187 corrects a single `y` to unpadded yy.
pub fn format_parts(pic: impl Fn(usize) -> u16, d: &Parts, out: &mut impl FnMut(u16)) {
    let mut i = 0;
    loop {
        let c = pic(i);
        if c == 0 {
            return;
        }
        if c == QUOTE {
            i = quoted(&pic, i + 1, out);
            continue;
        }
        let n = run(&pic, i);
        if d.mark != 0 && b"dMyg".iter().any(|&b| c == u16::from(b)) {
            out(d.mark);
        }
        match u8::try_from(c).unwrap_or(0) {
            b'd' => match n {
                1 => put_num(out, d.day, 1),
                2 => put_num(out, d.day, 2),
                3 => put_str(out, ABBREV_DAYS[usize::from((d.weekday + 6) % 7)]),
                _ => put_str(out, DAYS[usize::from((d.weekday + 6) % 7)]),
            },
            b'M' => match n {
                1 => put_num(out, d.month, 1),
                2 => put_num(out, d.month, 2),
                3 => put_str(out, d.month_abbrev),
                _ => put_str(out, d.month_name),
            },
            b'y' => {
                if n <= 2 {
                    put_num(out, d.year % 100, n);
                } else {
                    put_num(out, d.year, d.year_digits);
                }
            }
            b'g' => put_str(out, d.era),
            _ => (0..n).for_each(|_| out(c)),
        }
        i += n;
    }
}

/// LOCALE_S1159 and LOCALE_S2359 of both locales.
pub const MARKS: [&[u16]; 2] = [&[b'A' as u16, b'M' as u16], &[b'P' as u16, b'M' as u16]];

/// LOCALE_SSHORTESTAM and LOCALE_SSHORTESTPM of both locales.
const SHORTEST_MARKS: [&str; 2] = ["a", "p"];

pub const TIME_NOMINUTESORSECONDS: u32 = 0x1;
pub const TIME_NOSECONDS: u32 = 0x2;
pub const TIME_NOTIMEMARKER: u32 = 0x4;
pub const TIME_FORCE24HOURFORMAT: u32 = 0x8;

/// One piece of a time picture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Piece {
    /// A picture: its letter and count (clamped to two).
    Picture(u8, usize),
    /// Literal text from `start` to `end` (quotes included).
    Literal(usize, usize),
}

fn picture_is(pic: &impl Fn(usize) -> u16, text: &str) -> bool {
    text.bytes().enumerate().all(|(i, b)| pic(i) == u16::from(b)) && pic(text.len()) == 0
}

/// Format the time by the picture `pic` and the TIME_* `flags`. Learn's
/// GetTimeFormatEx: more than two letters mean two; a dropped minute or
/// second takes with it the separators next to it, except white space
/// (the oracle's reading of "removes the separators following the
/// minutes and/or seconds", unverified); a dropped time marker takes the
/// separators before and after it.
///
/// `marks` are the texts before and after noon (LOCALE_S1159, LOCALE_S2359).
pub fn format_time(
    pic: impl Fn(usize) -> u16,
    [h, m, s]: [u16; 3],
    flags: u32,
    marks: [&[u16]; 2],
    out: &mut impl FnMut(u16),
) {
    let mut pieces = [Piece::Literal(0, 0); 64];
    let mut count = 0;
    let mut i = 0;
    while pic(i) != 0 && count < pieces.len() {
        let c = pic(i);
        let letter = u8::try_from(c).unwrap_or(0);
        if matches!(letter, b'h' | b'H' | b'm' | b's' | b't') {
            let n = run(&pic, i);
            pieces[count] = Piece::Picture(letter, if letter == b't' { n } else { n.min(2) });
            i += n;
        } else {
            let start = i;
            while pic(i) != 0 && !matches!(u8::try_from(pic(i)).unwrap_or(0), b'h' | b'H' | b'm' | b's' | b't') {
                if pic(i) == QUOTE {
                    i = quoted(&pic, i + 1, &mut |_| {});
                } else {
                    i += 1;
                }
            }
            pieces[count] = Piece::Literal(start, i);
        }
        count += 1;
    }
    let pieces = &pieces[..count];
    let dropped = |p: &Piece| match *p {
        Piece::Picture(b'm', _) => flags & TIME_NOMINUTESORSECONDS != 0,
        Piece::Picture(b's', _) => flags & (TIME_NOMINUTESORSECONDS | TIME_NOSECONDS) != 0,
        Piece::Picture(b't', _) => flags & TIME_NOTIMEMARKER != 0,
        _ => false,
    };
    let marker = |p: Option<&Piece>| matches!(p, Some(Piece::Picture(b't', _))) && flags & TIME_NOTIMEMARKER != 0;
    for (k, p) in pieces.iter().enumerate() {
        match *p {
            Piece::Picture(letter, n) => {
                if dropped(p) {
                    continue;
                }
                let hour12 = if h.is_multiple_of(12) { 12 } else { h % 12 };
                match letter {
                    b'h' if flags & TIME_FORCE24HOURFORMAT != 0 => put_num(out, u32::from(h), n),
                    b'h' => put_num(out, u32::from(hour12), n),
                    b'H' => put_num(out, u32::from(h), n),
                    b'm' => put_num(out, u32::from(m), n),
                    b's' => put_num(out, u32::from(s), n),
                    _ => {
                        let text = marks[usize::from(h >= 12)];
                        // The locale's shortest mark, `LOCALE_SSHORTESTAM` or
                        // `PM`, which is "a" or "p" in both locales; Turkish
                        // has "\u{f6}s" (run B37, D1448). That a changed mark does
                        // not matter is inferred.
                        if n == 3 {
                            put_str(out, SHORTEST_MARKS[usize::from(h >= 12)]);
                        } else if n == 1
                            || (flags & TIME_NOSECONDS != 0
                                && flags & TIME_NOMINUTESORSECONDS == 0
                                && h == 13
                                && picture_is(&pic, "hh'h'mm'm'ss's' tt"))
                        {
                            // Captured quoted-seconds truncation: lines815,
                            // 1003,1129. Do not generalize it to other pictures.
                            put_units(out, &text[..text.len().min(1)]);
                        } else {
                            put_units(out, text);
                        }
                    }
                }
            }
            Piece::Literal(start, end) => {
                let before = k.checked_sub(1).map(|j| &pieces[j]);
                let after = pieces.get(k + 1);
                if marker(before) || marker(after) {
                    continue;
                }
                let next_to_dropped = before.is_some_and(&dropped) || after.is_some_and(&dropped);
                let later_kept = pieces[k + 1..].iter().any(|p| matches!(p, Piece::Picture(..)) && !dropped(p));
                let mut j = start;
                while j < end {
                    if pic(j) == QUOTE {
                        // Native keeps the quoted separator BEFORE a dropped
                        // token and drops it AFTER that token (lines1003-1166).
                        let mut only_space = true;
                        quoted(&pic, j + 1, &mut |c| only_space &= crate::strto::is_space(u32::from(c)));
                        j = quoted(&pic, j + 1, &mut |c| {
                            if !before.is_some_and(&dropped) || (only_space && later_kept) {
                                out(c)
                            }
                        });
                        continue;
                    }
                    let c = pic(j);
                    let whitespace = crate::strto::is_space(u32::from(c));
                    // Keep whitespace before a removed token, except when
                    // the next token too is removed (lines1019/1040/1103).
                    let previous_literal = k.checked_sub(2).and_then(|j| pieces.get(j));
                    let (previous_has_space, previous_quoted) = match previous_literal {
                        Some(Piece::Literal(a, b)) => ((*a..*b).any(|j| pic(j) == u16::from(b' ')), pic(*a) == QUOTE),
                        _ => (false, false),
                    };
                    let after_dropped = after.is_some_and(&dropped);
                    let suppress_after = before.is_some_and(&dropped)
                        && !after_dropped
                        && (previous_has_space || (previous_quoted && flags & TIME_NOMINUTESORSECONDS != 0));
                    if !next_to_dropped || (whitespace && later_kept && !suppress_after) {
                        out(c);
                    }
                    j += 1;
                }
            }
        }
    }
}

/// CompareString flags (Learn's CompareStringEx table).
pub const NORM_IGNORECASE: u32 = 0x1;
pub const NORM_IGNORENONSPACE: u32 = 0x2;
pub const NORM_IGNORESYMBOLS: u32 = 0x4;
pub const SORT_DIGITSASNUMBERS: u32 = 0x8;
pub const LINGUISTIC_IGNORECASE: u32 = 0x10;
pub const LINGUISTIC_IGNOREDIACRITIC: u32 = 0x20;
pub const SORT_STRINGSORT: u32 = 0x1000;
pub const NORM_IGNOREKANATYPE: u32 = 0x1_0000;
pub const NORM_IGNOREWIDTH: u32 = 0x2_0000;
pub const NORM_LINGUISTIC_CASING: u32 = 0x800_0000;
/// LOCALE_USE_CP_ACP, accepted as a combining constant (oracle agrees).
pub const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;
pub const COMPARE_FLAGS: u32 = NORM_IGNORECASE
    | NORM_IGNORENONSPACE
    | NORM_IGNORESYMBOLS
    | SORT_DIGITSASNUMBERS
    | LINGUISTIC_IGNORECASE
    | LINGUISTIC_IGNOREDIACRITIC
    | SORT_STRINGSORT
    | NORM_IGNOREKANATYPE
    | NORM_IGNOREWIDTH
    | NORM_LINGUISTIC_CASING
    | LOCALE_USE_CP_ACP;

/// Compare `a` (length `la`) and `b` with the CompareString `flags`
/// (already checked against [`COMPARE_FLAGS`]): the root DUCET collation
/// with Learn's word sort, string sort and flags ([`crate::collation`],
/// D185). Every UTF-16 unit has a defined weight or none, so there is no
/// failure.
pub fn compare(a: impl Fn(usize) -> u16, la: usize, b: impl Fn(usize) -> u16, lb: usize, flags: u32) -> Ordering {
    crate::collation::compare(a, la, b, lb, flags)
}

/// CompareStringEx's result values (Learn: "the value 2 can be subtracted
/// from a nonzero return value" for the C runtime convention).
pub const CSTR_LESS_THAN: i32 = 1;
pub const CSTR_EQUAL: i32 = 2;
pub const CSTR_GREATER_THAN: i32 = 3;

/// The CompareString result for an ordering.
pub fn cstr(o: Ordering) -> i32 {
    match o {
        Ordering::Less => CSTR_LESS_THAN,
        Ordering::Equal => CSTR_EQUAL,
        Ordering::Greater => CSTR_GREATER_THAN,
    }
}

// ------------------------------------------------------------ D838: invariant data, numbers, currency

/// The invariant locale's pictures and currency symbol (native run
/// 48995863837 of m11_nls_probe, D838). Its numbers, separators, orders,
/// day and month names and AM/PM are English (United States)'s.
pub const INVARIANT_SHORT_DATE: &str = "MM/dd/yyyy";
pub const INVARIANT_LONG_DATE: &str = "dddd, dd MMMM yyyy";
pub const INVARIANT_YEAR_MONTH: &str = "yyyy MMMM";

/// The pictures of `CAL_GREGORIAN_US`, the second calendar of English (United
/// States), the calendar's own first (native run 51923981536, probe `text`).
pub const US_SHORT_DATES: [&str; 4] = ["M/d/yyyy", "M/d/yy", "MM/dd/yy", "MM/dd/yyyy"];
pub const US_LONG_DATES: [&str; 2] = ["dddd, MMMM dd, yyyy", "MMMM dd, yyyy"];
pub const US_YEAR_MONTH: &str = "MMMM, yyyy";
/// Run 52106714478 shows it among the formats, not which calendar it is of (D1418).
pub const US_MONTH_DAY: &str = "MMMM dd";
pub const INVARIANT_TIME_FORMAT: &str = "HH:mm:ss";
pub const INVARIANT_CURRENCY: &str = "\u{a4}";
/// English (United States)'s LOCALE_SCURRENCY.
pub const EN_US_CURRENCY: &str = "$";

/// The number part of a NUMBERFMTW or CURRENCYFMTW.
#[derive(Clone, Copy, Debug)]
pub struct NumberFormat<'a> {
    pub digits: u32,
    pub leading_zero: u32,
    pub grouping: u32,
    pub decimal: &'a [u16],
    pub thousand: &'a [u16],
    /// LOCALE_SNEGATIVESIGN: neither structure has it (D1280).
    pub sign: &'a [u16],
}

/// Both locales' NUMBERFMT: 2 digits, a leading zero, groups of three,
/// "." and "," (LOCALE_IDIGITS, LOCALE_ILZERO, LOCALE_SGROUPING "3;0").
pub const DECIMAL: [u16; 1] = [b'.' as u16];
pub const THOUSAND: [u16; 1] = [b',' as u16];
/// LOCALE_SNEGATIVESIGN of both locales.
pub const MINUS: [u16; 1] = [b'-' as u16];
pub const LOCALE_NUMBER: NumberFormat<'static> =
    NumberFormat { digits: 2, leading_zero: 1, grouping: 3, decimal: &DECIMAL, thousand: &THOUSAND, sign: &MINUS };
/// LOCALE_INEGNUMBER, LOCALE_ICURRENCY and LOCALE_INEGCURR of both locales.
pub const LOCALE_NEGATIVE_NUMBER: u32 = 1;
pub const LOCALE_POSITIVE_CURRENCY: u32 = 0;
pub const LOCALE_NEGATIVE_CURRENCY: u32 = 0;

/// Whether a caller's format is one Windows takes (run 48995863837): at
/// most 9 digits, LeadingZero 0 or 1, separators of 1 to 3 units. The user's
/// own values have other limits (`crate::nls_user::valid`): an empty
/// separator of groups is one of them.
pub fn valid_number_format(f: &NumberFormat) -> bool {
    // An empty thousand separator is not refused (run 52106714478).
    f.digits <= 9 && f.leading_zero <= 1 && (1..=3).contains(&f.decimal.len()) && f.thousand.len() <= 3
}

/// The digits a value can have here (an inferred bound; Windows formats a
/// 30-digit integer, run 48995863837).
const MAX_DIGITS: usize = 400;

/// A value parsed and rounded to its fraction digits.
#[derive(Debug)]
pub struct Rounded {
    negative: bool,
    /// The integer digits, then the fraction digits, from `start`.
    d: [u8; MAX_DIGITS + 1],
    start: usize,
    int_len: usize,
    frac: usize,
}

impl Rounded {
    /// Whether a sign, or what stands for it, is printed.
    pub fn is_negative(&self) -> bool {
        self.negative
    }
}

fn digit(c: u16) -> Option<u8> {
    if (u16::from(b'0')..=u16::from(b'9')).contains(&c) { Some((c - u16::from(b'0')) as u8) } else { None }
}

/// Parse the value string of GetNumberFormat/GetCurrencyFormat (`len`
/// units of `v`) and round it to `frac` fraction digits. Run 48995863837:
/// an optional leading '-', digits, optionally '.' and digits, at least one
/// digit; '+', blanks, exponents or other characters fail. Rounding is
/// decimal half-up (1.005 is 1.01, 2.675 is 2.68), and a value that rounds
/// to zero loses its sign ("-0.004" is "0.00").
pub fn parse_number(v: impl Fn(usize) -> u16, len: usize, frac: usize) -> Option<Rounded> {
    let negative = len > 0 && v(0) == u16::from(b'-');
    let mut i = usize::from(negative);
    let mut int_start = i;
    while i < len && digit(v(i)).is_some() {
        i += 1;
    }
    let int_end = i;
    let (mut frac_start, mut frac_end) = (i, i);
    if i < len && v(i) == u16::from(b'.') {
        i += 1;
        frac_start = i;
        while i < len && digit(v(i)).is_some() {
            i += 1;
        }
        frac_end = i;
    }
    if i != len || (int_end == int_start && frac_end == frac_start) {
        return None;
    }
    while int_start < int_end && v(int_start) == u16::from(b'0') {
        int_start += 1;
    }
    let int_len = int_end - int_start;
    if int_len + frac >= MAX_DIGITS {
        return None;
    }
    let mut r = Rounded { negative, d: [0; MAX_DIGITS + 1], start: 1, int_len, frac };
    for k in 0..int_len {
        r.d[1 + k] = digit(v(int_start + k)).unwrap_or(0);
    }
    for k in 0..frac {
        let at = frac_start + k;
        r.d[1 + int_len + k] = if at < frac_end { digit(v(at)).unwrap_or(0) } else { 0 };
    }
    let next = frac_start + frac;
    if next < frac_end && digit(v(next)).unwrap_or(0) >= 5 {
        let mut k = int_len + frac;
        loop {
            if k == 0 {
                // Every digit was 9: the carry is a new leading 1.
                r.d[0] = 1;
                r.start = 0;
                r.int_len += 1;
                break;
            }
            if r.d[k] == 9 {
                r.d[k] = 0;
                k -= 1;
            } else {
                r.d[k] += 1;
                break;
            }
        }
    }
    r.negative = negative && r.d[r.start..r.start + r.int_len + r.frac].iter().any(|&x| x != 0);
    Some(r)
}

/// Whether a separator goes before the integer digit with `n` digits to
/// its right, by the NUMBERFMT Grouping (run 48995863837): its decimal
/// digits are the group sizes from the right; a final 0 stops repetition,
/// otherwise the last size repeats ("32" 12,34,56,78,901; "320"
/// 123456,78,901). A 0 before the end ends the groups (inferred).
fn group_boundary(grouping: u32, n: usize) -> bool {
    let mut sizes = [0usize; 10];
    let mut count = 0;
    let mut g = grouping;
    while g != 0 {
        sizes[count] = (g % 10) as usize;
        g /= 10;
        count += 1;
    }
    sizes[..count].reverse();
    let mut repeat = true;
    if let Some(zero) = sizes[..count].iter().position(|&s| s == 0) {
        count = zero;
        repeat = false;
    }
    if count == 0 {
        return false;
    }
    let mut at = 0;
    for &s in &sizes[..count] {
        at += s;
        if at == n {
            return true;
        }
        if at > n {
            return false;
        }
    }
    let last = sizes[count - 1];
    repeat && n > at && (n - at).is_multiple_of(last)
}

fn put_units(out: &mut impl FnMut(u16), s: &[u16]) {
    s.iter().for_each(|&c| out(c));
}

/// The absolute value of `r` by `f`'s digits, separators and grouping.
fn put_magnitude(r: &Rounded, f: &NumberFormat, out: &mut impl FnMut(u16)) {
    let int = &r.d[r.start..r.start + r.int_len];
    if int.is_empty() {
        if f.leading_zero != 0 {
            out(u16::from(b'0'));
        }
    } else {
        for (i, &x) in int.iter().enumerate() {
            if i > 0 && group_boundary(f.grouping, int.len() - i) {
                put_units(out, f.thousand);
            }
            out(u16::from(b'0') + u16::from(x));
        }
    }
    if r.frac > 0 {
        put_units(out, f.decimal);
        for &x in &r.d[r.start + r.int_len..r.start + r.int_len + r.frac] {
            out(u16::from(b'0') + u16::from(x));
        }
    }
}

/// Lay out a pattern: `n` the magnitude, `$` the symbol, `-` the sign;
/// anything else is itself.
fn put_pattern(pattern: &str, r: &Rounded, f: &NumberFormat, symbol: &[u16], out: &mut impl FnMut(u16)) {
    for b in pattern.bytes() {
        match b {
            b'n' => put_magnitude(r, f, out),
            b'$' => put_units(out, symbol),
            b'-' => put_units(out, f.sign),
            c => out(u16::from(c)),
        }
    }
}

/// NUMBERFMT NegativeOrder 0 to 4 (Learn's table; run 48995863837).
const NUMBER_NEGATIVE: [&str; 5] = ["(n)", "-n", "- n", "n-", "n -"];
/// CURRENCYFMT PositiveOrder 0 to 3 and NegativeOrder 0 to 15 (run
/// 48995863837).
const CURRENCY_POSITIVE: [&str; 4] = ["$n", "n$", "$ n", "n $"];
const CURRENCY_NEGATIVE: [&str; 16] = [
    "($n)", "-$n", "$-n", "$n-", "(n$)", "-n$", "n-$", "n$-", "-n $", "-$ n", "n $-", "$ n-", "$ -n", "n- $", "($ n)",
    "(n $)",
];

/// The pattern of a currency order: `n` the amount, `$` the symbol.
pub(crate) fn currency_pattern(negative: bool, order: u32) -> &'static str {
    let patterns: &[&str] = if negative { &CURRENCY_NEGATIVE } else { &CURRENCY_POSITIVE };
    patterns[order as usize % patterns.len()]
}

/// Whether NUMBERFMT's NegativeOrder is valid.
pub fn valid_number_order(negative: u32) -> bool {
    (negative as usize) < NUMBER_NEGATIVE.len()
}

/// Whether CURRENCYFMT's orders are valid.
pub fn valid_currency_orders(positive: u32, negative: u32) -> bool {
    (positive as usize) < CURRENCY_POSITIVE.len() && (negative as usize) < CURRENCY_NEGATIVE.len()
}

/// GetNumberFormat's text for a parsed value (orders already checked).
pub fn put_number(r: &Rounded, f: &NumberFormat, negative_order: u32, out: &mut impl FnMut(u16)) {
    let pattern = if r.negative { NUMBER_NEGATIVE[negative_order as usize % NUMBER_NEGATIVE.len()] } else { "n" };
    put_pattern(pattern, r, f, &[], out);
}

/// GetCurrencyFormat's text for a parsed value (orders already checked).
pub fn put_currency(
    r: &Rounded,
    f: &NumberFormat,
    positive: u32,
    negative: u32,
    symbol: &[u16],
    out: &mut impl FnMut(u16),
) {
    let pattern = currency_pattern(r.negative, if r.negative { negative } else { positive });
    put_pattern(pattern, r, f, symbol, out);
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn date_str(pic: &str, d: &Date) -> String {
        let p = units(pic);
        let mut out = Vec::new();
        format_date(|i| p.get(i).copied().unwrap_or(0), d, &mut |c| out.push(c));
        String::from_utf16(&out).unwrap()
    }

    fn time_str(pic: &str, h: u16, m: u16, s: u16, flags: u32) -> String {
        let p = units(pic);
        let mut out = Vec::new();
        format_time(|i| p.get(i).copied().unwrap_or(0), [h, m, s], flags, MARKS, &mut |c| out.push(c));
        String::from_utf16(&out).unwrap()
    }

    #[test]
    fn table() {
        assert_eq!(info(0x5c), Info::Value("en-US", None));
        assert_eq!(info(0x1004), Info::Value("1252", Some(1252)));
        assert_eq!(info(0x01), Info::Value("0409", Some(0x409)));
        assert_eq!(info(0x2a), Info::Value("Monday", None));
        assert_eq!(info(0x30), Info::Value("Sunday", None));
        assert_eq!(info(0x4f), Info::Value("Dec", None));
        assert_eq!(info(0x58), Info::Unretained);
        assert_eq!(info(0xffff), Info::Invalid);
        assert_eq!(info(0), Info::Invalid);
    }

    #[test]
    fn dates() {
        // Windows 26100.33674, year-picture sweep (D187).
        assert_eq!(date_str("y yy", &date(2009, 3, 7).unwrap()), "9 09");
        assert_eq!(date_str("y yy", &date(2000, 3, 7).unwrap()), "0 00");
        assert_eq!(date(2024, 2, 30), None);
        assert_eq!(date(2023, 2, 29), None);
        assert_eq!(date(1600, 12, 31), None);
        assert_eq!(date(1601, 1, 1).map(|d| d.weekday), Some(1));
        let d = date(2024, 2, 29).unwrap();
        assert_eq!(d.weekday, 4);
        assert_eq!(date_str(SHORT_DATE, &d), "2/29/2024");
        assert_eq!(date_str(LONG_DATE, &d), "Thursday, February 29, 2024");
        assert_eq!(date_str(YEAR_MONTH, &d), "February 2024");
        assert_eq!(
            date_str("d dd ddd dddd ddddd M MM MMM MMMM MMMMM y yy yyy yyyy yyyyy", &d),
            "29 29 Thu Thursday Thursday 2 02 Feb February February 24 24 2024 2024 2024"
        );
        // Learn's quoting examples.
        assert_eq!(date_str("'abc''bar'", &d), "abc'bar");
        assert_eq!(date_str("MMMM ''''yy", &d), "February '24");
        assert_eq!(date_str("ddd',' MMM dd yy", &date(1994, 8, 31).unwrap()), "Wed, Aug 31 94");
    }

    #[test]
    fn compare_results() {
        assert_eq!((CSTR_LESS_THAN, CSTR_EQUAL, CSTR_GREATER_THAN), (1, 2, 3));
        let at = |s: &'static [u16]| move |i: usize| s[i];
        let (ab, ac) = (&[0x61u16, 0x62][..], &[0x61u16, 0x63][..]);
        assert_eq!(cstr(compare(at(ab), 2, at(ac), 2, 0)), CSTR_LESS_THAN);
        assert_eq!(cstr(compare(at(ab), 2, at(ab), 2, 0)), CSTR_EQUAL);
        assert_eq!(cstr(compare(at(ac), 2, at(ab), 2, 0)), CSTR_GREATER_THAN);
        // Learn's C runtime convention: the result minus 2 has strcmp's sign.
        assert_eq!(cstr(compare(at(ab), 2, at(ac), 2, 0)) - 2, -1);
        // Counts are explicit: one unit of each compares equal.
        assert_eq!(cstr(compare(at(ab), 1, at(ac), 1, 0)), CSTR_EQUAL);
        assert_eq!(cstr(compare(at(ab), 0, at(ac), 0, 0)), CSTR_EQUAL);
    }

    fn number_str(value: &str, f: &NumberFormat, order: u32) -> Option<String> {
        let v = units(value);
        let r = parse_number(|i| v[i], v.len(), f.digits as usize)?;
        let mut out = Vec::new();
        put_number(&r, f, order, &mut |c| out.push(c));
        Some(String::from_utf16(&out).unwrap())
    }

    fn currency_str(value: &str, f: &NumberFormat, pos: u32, neg: u32, symbol: &str) -> String {
        let (v, s) = (units(value), units(symbol));
        let r = parse_number(|i| v[i], v.len(), f.digits as usize).unwrap();
        let mut out = Vec::new();
        put_currency(&r, f, pos, neg, &s, &mut |c| out.push(c));
        String::from_utf16(&out).unwrap()
    }

    // Native run 48995863837, m11_nls_probe (D838).
    #[test]
    fn numbers() {
        let f = LOCALE_NUMBER;
        let n = |v: &str| number_str(v, &f, LOCALE_NEGATIVE_NUMBER);
        assert_eq!(n("1234567.891").as_deref(), Some("1,234,567.89"));
        assert_eq!(n("-1234.5").as_deref(), Some("-1,234.50"));
        assert_eq!(n(".5").as_deref(), Some("0.50"));
        assert_eq!(n("-0").as_deref(), Some("0.00"));
        assert_eq!(n("999.999").as_deref(), Some("1,000.00"));
        assert_eq!(n("-.25").as_deref(), Some("-0.25"));
        assert_eq!(n("00012.3400").as_deref(), Some("12.34"));
        assert_eq!(n("1.005").as_deref(), Some("1.01"));
        assert_eq!(n("2.675").as_deref(), Some("2.68"));
        assert_eq!(n("9.995").as_deref(), Some("10.00"));
        assert_eq!(
            n("123456789012345678901234567890.123").as_deref(),
            Some("123,456,789,012,345,678,901,234,567,890.12")
        );
        for bad in ["12a", "1e5", "", " 12", "+12", "-", "."] {
            assert_eq!(n(bad), None, "{bad}");
        }
        let with = |digits: u32, v: &str| number_str(v, &NumberFormat { digits, ..f }, 1);
        assert_eq!(with(0, "0.5").as_deref(), Some("1"));
        assert_eq!(with(0, "-2.5").as_deref(), Some("-3"));
        assert_eq!(with(0, "-0.004").as_deref(), Some("0"));
        assert_eq!(with(0, "999.999").as_deref(), Some("1,000"));
        assert_eq!(with(1, "1.015").as_deref(), Some("1.0"));
        assert_eq!(with(3, "-0.004").as_deref(), Some("-0.004"));
        assert_eq!(with(9, "0.0001").as_deref(), Some("0.000100000"));
        let lz = NumberFormat { leading_zero: 0, ..f };
        assert_eq!(number_str("0.5", &lz, 1).as_deref(), Some(".50"));
        assert_eq!(number_str("-0.5", &lz, 1).as_deref(), Some("-.50"));
        let orders = ["(1,234.50)", "-1,234.50", "- 1,234.50", "1,234.50-", "1,234.50 -"];
        for (o, want) in orders.iter().enumerate() {
            assert_eq!(number_str("-1234.5", &f, o as u32).as_deref(), Some(*want));
        }
        assert!(valid_number_order(4) && !valid_number_order(5));
        // A sign and separators only the user can choose (D1280).
        let sign = units("neg");
        let own = NumberFormat { thousand: &[], sign: &sign, ..f };
        let orders = ["(1234.50)", "neg1234.50", "neg 1234.50", "1234.50neg", "1234.50 neg"];
        for (o, want) in orders.iter().enumerate() {
            assert_eq!(number_str("-1234.5", &own, o as u32).as_deref(), Some(*want));
        }
        assert_eq!(number_str("1234.5", &own, 1).as_deref(), Some("1234.50"));
        let grouping = [
            (0, "12345678901.50"),
            (3, "12,345,678,901.50"),
            (32, "12,34,56,78,901.50"),
            (30, "12345678,901.50"),
            (320, "123456,78,901.50"),
            (330, "12345,678,901.50"),
            (3210, "12345,6,78,901.50"),
            (4, "123,4567,8901.50"),
            (9, "12,345678901.50"),
            (10, "1234567890,1.50"),
            (99, "12,345678901.50"),
        ];
        for (g, want) in grouping {
            assert_eq!(number_str("12345678901.5", &NumberFormat { grouping: g, ..f }, 1).as_deref(), Some(want));
        }
        let sep = units("abcd");
        assert!(valid_number_format(&f));
        assert!(!valid_number_format(&NumberFormat { digits: 10, ..f }));
        assert!(!valid_number_format(&NumberFormat { leading_zero: 2, ..f }));
        assert!(!valid_number_format(&NumberFormat { decimal: &sep, ..f }));
        assert!(!valid_number_format(&NumberFormat { decimal: &[], ..f }));
        assert!(valid_number_format(&NumberFormat { thousand: &[], ..f }));
    }

    #[test]
    fn currency() {
        let f = LOCALE_NUMBER;
        let c = |v: &str, p: u32, n: u32| currency_str(v, &f, p, n, "$");
        assert_eq!(c("1234567.891", 0, 0), "$1,234,567.89");
        assert_eq!(c("-1234.5", 0, 0), "($1,234.50)");
        assert_eq!(currency_str("-1234.5", &f, 0, 0, INVARIANT_CURRENCY), "(\u{a4}1,234.50)");
        let positive = ["$1,234.50", "1,234.50$", "$ 1,234.50", "1,234.50 $"];
        for (o, want) in positive.iter().enumerate() {
            assert_eq!(c("1234.5", o as u32, 0), *want);
        }
        let negative = [
            "($1,234.50)",
            "-$1,234.50",
            "$-1,234.50",
            "$1,234.50-",
            "(1,234.50$)",
            "-1,234.50$",
            "1,234.50-$",
            "1,234.50$-",
            "-1,234.50 $",
            "-$ 1,234.50",
            "1,234.50 $-",
            "$ 1,234.50-",
            "$ -1,234.50",
            "1,234.50- $",
            "($ 1,234.50)",
            "(1,234.50 $)",
        ];
        for (o, want) in negative.iter().enumerate() {
            assert_eq!(c("-1234.5", 0, o as u32), *want);
        }
        let sign = units("~");
        let own = NumberFormat { sign: &sign, ..f };
        assert_eq!([1, 13].map(|o| currency_str("-1234.5", &own, 0, o, "$")), ["~$1,234.50", "1,234.50~ $"]);
        assert!(valid_currency_orders(3, 15) && !valid_currency_orders(4, 0) && !valid_currency_orders(0, 16));
        assert_eq!(currency_str("1234.5", &f, 3, 0, "EUR"), "1,234.50 EUR");
        assert_eq!(currency_str("1234.5", &f, 3, 0, ""), "1,234.50 ");
        assert_eq!(currency_str("2.5", &NumberFormat { digits: 0, ..f }, 3, 0, "$"), "3 $");
    }

    #[test]
    fn invariant_pictures() {
        let d = date(2024, 2, 29).unwrap();
        assert_eq!(date_str(INVARIANT_SHORT_DATE, &d), "02/29/2024");
        assert_eq!(date_str(INVARIANT_LONG_DATE, &d), "Thursday, 29 February 2024");
        assert_eq!(date_str(INVARIANT_YEAR_MONTH, &d), "2024 February");
        assert_eq!(time_str(INVARIANT_TIME_FORMAT, 13, 5, 9, 0), "13:05:09");
        assert_eq!(time_str(INVARIANT_TIME_FORMAT, 0, 30, 0, 0), "00:30:00");
        assert_eq!(time_str(INVARIANT_TIME_FORMAT, 13, 5, 9, TIME_NOSECONDS), "13:05");
        assert_eq!(time_str(INVARIANT_TIME_FORMAT, 0, 30, 0, TIME_NOMINUTESORSECONDS), "00");
        assert_eq!(time_str(INVARIANT_TIME_FORMAT, 13, 5, 9, TIME_FORCE24HOURFORMAT), "13:05:09");
    }

    #[test]
    fn times() {
        assert_eq!(time_str(TIME_FORMAT, 13, 5, 9, 0), "1:05:09 PM");
        assert_eq!(time_str(TIME_FORMAT, 0, 0, 0, 0), "12:00:00 AM");
        assert_eq!(time_str("h hh hhh H HH m mm s ss t tt ttt", 13, 5, 9, 0), "1 01 01 13 13 5 05 9 09 P PM p");
        assert_eq!(time_str("ttt", 14, 41, 28, TIME_NOMINUTESORSECONDS), "p");
        assert_eq!(time_str("ttt", 2, 2, 22, 0), "a");
        assert_eq!(time_str(TIME_FORMAT, 13, 5, 9, TIME_NOSECONDS), "1:05 PM");
        assert_eq!(time_str(TIME_FORMAT, 13, 5, 9, TIME_NOMINUTESORSECONDS), "1 PM");
        assert_eq!(time_str(TIME_FORMAT, 13, 5, 9, TIME_NOTIMEMARKER), "1:05:09");
        assert_eq!(time_str(TIME_FORMAT, 13, 5, 9, TIME_FORCE24HOURFORMAT), "13:05:09 PM");
        assert_eq!(time_str("hh'h'mm'm'ss's' tt", 13, 5, 9, TIME_NOSECONDS), "01h05m P");
        assert_eq!(time_str("tt h:mm", 13, 5, 9, TIME_NOTIMEMARKER), "1:05");
        // Learn's example.
        assert_eq!(time_str("hh':'mm':'ss tt", 23, 29, 40, 0), "11:29:40 PM");
        assert_eq!(time_str("'at' h 'o''clock'", 13, 0, 0, 0), "at 1 o'clock");
    }
}
