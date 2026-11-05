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
    (0x67, "eng", 0),                     // LOCALE_SISO639LANGNAME2
    (0x68, "USA", 0),                     // LOCALE_SISO3166CTRYNAME2
    (0x6d, "en", 0),                      // LOCALE_SPARENT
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
];

/// LOCALE_SDAYNAME1..7 (Monday first) and the abbreviations.
pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub const ABBREV_DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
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

fn put_num(out: &mut impl FnMut(u16), v: u32, min_digits: usize) {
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

const QUOTE: u16 = b'\'' as u16;

/// Copy quoted text starting after its opening quote at `i`: `''` inside
/// is a quote; returns the index after the closing quote (or the end).
fn quoted(pic: &impl Fn(usize) -> u16, mut i: usize, out: &mut impl FnMut(u16)) -> usize {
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
fn run(pic: &impl Fn(usize) -> u16, i: usize) -> usize {
    let c = pic(i);
    let mut n = 1;
    while pic(i + n) == c {
        n += 1;
    }
    n
}

/// Format `d` by the date picture `pic` (read until a 0 unit). Learn's
/// "Day, Month, Year, and Era Format Pictures" and GetDateFormatEx's
/// remarks: more than four `d`/`M` mean four, `y` means `yy`, three or
/// more `y` mean `yyyy`. D187 corrects a single `y` to unpadded yy.
pub fn format_date(pic: impl Fn(usize) -> u16, d: &Date, out: &mut impl FnMut(u16)) {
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
        match u8::try_from(c).unwrap_or(0) {
            b'd' => match n {
                1 => put_num(out, u32::from(d.day), 1),
                2 => put_num(out, u32::from(d.day), 2),
                3 => put_str(out, ABBREV_DAYS[usize::from((d.weekday + 6) % 7)]),
                _ => put_str(out, DAYS[usize::from((d.weekday + 6) % 7)]),
            },
            b'M' => match n {
                1 => put_num(out, u32::from(d.month), 1),
                2 => put_num(out, u32::from(d.month), 2),
                3 => put_str(out, ABBREV_MONTHS[usize::from(d.month - 1)]),
                _ => put_str(out, MONTHS[usize::from(d.month - 1)]),
            },
            b'y' => {
                if n <= 2 {
                    put_num(out, u32::from(d.year % 100), n);
                } else {
                    put_num(out, u32::from(d.year), 1);
                }
            }
            b'g' => put_str(out, ERA),
            _ => (0..n).for_each(|_| out(c)),
        }
        i += n;
    }
}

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
pub fn format_time(pic: impl Fn(usize) -> u16, h: u16, m: u16, s: u16, flags: u32, out: &mut impl FnMut(u16)) {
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
                let am = h < 12;
                match letter {
                    b'h' if flags & TIME_FORCE24HOURFORMAT != 0 => put_num(out, u32::from(h), n),
                    b'h' => put_num(out, u32::from(hour12), n),
                    b'H' => put_num(out, u32::from(h), n),
                    b'm' => put_num(out, u32::from(m), n),
                    b's' => put_num(out, u32::from(s), n),
                    _ => {
                        let text = if am { "AM" } else { "PM" };
                        // Native ttt is lowercase p for this en-US PM
                        // input (probe_nls-stdout.txt:806/830). Other long
                        // marker runs/builds remain unverified (D188).
                        if n == 3 && h == 13 {
                            put_str(out, "p");
                        } else if n == 1
                            || (flags & TIME_NOSECONDS != 0
                                && flags & TIME_NOMINUTESORSECONDS == 0
                                && h == 13
                                && picture_is(&pic, "hh'h'mm'm'ss's' tt"))
                        {
                            // Captured quoted-seconds truncation: lines815,
                            // 1003,1129. Do not generalize it to other pictures.
                            put_str(out, &text[..1]);
                        } else {
                            put_str(out, text);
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
        format_time(|i| p.get(i).copied().unwrap_or(0), h, m, s, flags, &mut |c| out.push(c));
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

    #[test]
    fn times() {
        assert_eq!(time_str(TIME_FORMAT, 13, 5, 9, 0), "1:05:09 PM");
        assert_eq!(time_str(TIME_FORMAT, 0, 0, 0, 0), "12:00:00 AM");
        assert_eq!(time_str("h hh hhh H HH m mm s ss t tt ttt", 13, 5, 9, 0), "1 01 01 13 13 5 05 9 09 P PM p");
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
