//! Calendar time for `gmtime`, `localtime`, `mktime`, `_mkgmtime`,
//! `_tzset` and `strftime` (D178), without guest memory.
//!
//! Days are counted with the proleptic Gregorian calendar (the civil-date
//! algorithm from the literature: days since 1970-01-01 from a year, month
//! and day and back). A [`Zone`] holds what `_tzset` derived, either from
//! the `TZ` variable or from the operating system's time zone. `TZ`'s
//! daylight saving time follows United States rules, as Microsoft
//! documents ("_tzset"); the operating system's follows its own transition
//! dates. Names come from the DLL; this module only formats.

use crate::time::MAX_TIME64;
use nt_types::abi::{SystemTime, TimeZoneInformation};

/// `struct tm`: nine `int`s, in the header's order (its layout asserts are
/// in [`crate::abi`]).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tm {
    pub sec: i32,
    pub min: i32,
    pub hour: i32,
    pub mday: i32,
    pub mon: i32,
    pub year: i32,
    pub wday: i32,
    pub yday: i32,
    pub isdst: i32,
}

impl Tm {
    /// Every field -1, what the `_s` functions store on a range error.
    pub const INVALID: Tm =
        Tm { sec: -1, min: -1, hour: -1, mday: -1, mon: -1, year: -1, wday: -1, yday: -1, isdst: -1 };

    pub fn to_array(&self) -> [i32; 9] {
        [self.sec, self.min, self.hour, self.mday, self.mon, self.year, self.wday, self.yday, self.isdst]
    }

    pub fn from_array(a: [i32; 9]) -> Tm {
        Tm { sec: a[0], min: a[1], hour: a[2], mday: a[3], mon: a[4], year: a[5], wday: a[6], yday: a[7], isdst: a[8] }
    }
}

/// Days from 1970-01-01 to `y`-`m`-`d` (`m` 1 to 12).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The year, month (1 to 12) and day of a day number from
/// [`days_from_civil`].
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub fn is_leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

/// The days of month `m` (1 to 12) of year `y`.
fn month_days(y: i64, m: i64) -> i64 {
    match m {
        2 => 28 + i64::from(is_leap(y)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The broken-down form of `t` seconds since 1970 (any value), with
/// `isdst` 0.
pub fn breakdown(t: i64) -> Tm {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    Tm {
        sec: (secs % 60) as i32,
        min: (secs / 60 % 60) as i32,
        hour: (secs / 3600) as i32,
        mday: d as i32,
        mon: (m - 1) as i32,
        year: (y - 1900) as i32,
        wday: (days + 4).rem_euclid(7) as i32,
        yday: (days - days_from_civil(y, 1, 1)) as i32,
        isdst: 0,
    }
}

/// The fields of any UTC time as `gmtime` and `_mkgmtime` have them: the last day of
/// 1969, of which they take the afternoon, is a Thursday to them as the day after it
/// is (native run C13).
pub fn utc(t: i64) -> Tm {
    let tm = breakdown(t);
    if t < 0 { Tm { wday: 4, ..tm } } else { tm }
}

/// The fields of a UTC time from 1970 to [`MAX_TIME64`], or `None`.
pub fn gmtime(t: i64) -> Option<Tm> {
    (0..=MAX_TIME64).contains(&t).then(|| utc(t))
}

/// A daylight saving transition, as a `TIME_ZONE_INFORMATION` date gives
/// it: month 1 to 12, week 1 to 5 (5 is the last), weekday (Sunday 0) and
/// the local time of day in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub month: i64,
    pub week: i64,
    pub wday: i64,
    pub time: i64,
}

impl Rule {
    /// Seconds since 1970 (as local time) of this transition in year `y`.
    fn at(&self, y: i64) -> i64 {
        let first = days_from_civil(y, self.month, 1);
        let wday_first = (first + 4).rem_euclid(7);
        let mut day = first + (self.wday - wday_first).rem_euclid(7) + 7 * (self.week - 1);
        let next = if self.month == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, self.month + 1, 1) };
        while day >= next {
            day -= 7;
        }
        day * 86_400 + self.time
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    /// No daylight saving time.
    None,
    /// United States rules, for a `TZ` value with a daylight zone.
    Us,
    /// The operating system's: start (in standard time) and end (in
    /// daylight time).
    Os { start: Rule, end: Rule },
}

/// What `_tzset` derived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    /// `_timezone`: UTC minus local standard time, in seconds.
    pub timezone: i64,
    /// `_dstbias`: added to `timezone` during daylight saving time.
    pub dstbias: i64,
    /// `_daylight`.
    pub daylight: bool,
    pub rules: Rules,
}

impl Zone {
    pub const UTC: Zone = Zone { timezone: 0, dstbias: 0, daylight: false, rules: Rules::None };

    /// The start and end of daylight saving time in year `y`, as local
    /// standard time.
    fn window(&self, y: i64) -> Option<(i64, i64)> {
        let (start, end) = match self.rules {
            Rules::None => return None,
            Rules::Us if y >= 2007 => {
                (Rule { month: 3, week: 2, wday: 0, time: 7200 }, Rule { month: 11, week: 1, wday: 0, time: 7200 })
            }
            Rules::Us => {
                (Rule { month: 4, week: 1, wday: 0, time: 7200 }, Rule { month: 10, week: 5, wday: 0, time: 7200 })
            }
            Rules::Os { start, end } => (start, end),
        };
        Some((start.at(y), end.at(y) + self.dstbias))
    }

    /// Whether `local` (local standard time, seconds since 1970) is in
    /// daylight saving time.
    pub fn is_dst(&self, local: i64) -> bool {
        if !self.daylight {
            return false;
        }
        let y = civil_from_days(local.div_euclid(86_400)).0;
        match self.window(y) {
            None => false,
            Some((s, e)) if s <= e => (s..e).contains(&local),
            Some((s, e)) => local >= s || local < e,
        }
    }
}

/// A `SYSTEMTIME` transition (`wMonth`, `wDayOfWeek`, `wDay` as the week,
/// `wHour`, `wMinute`, `wSecond`) as a rule.
fn os_rule(t: &SystemTime) -> Rule {
    Rule {
        month: i64::from(t.month),
        week: i64::from(t.day),
        wday: i64::from(t.day_of_week),
        time: i64::from(t.hour) * 3600 + i64::from(t.minute) * 60 + i64::from(t.second),
    }
}

/// The zone a `TIME_ZONE_INFORMATION` describes: `_timezone` is the bias
/// plus the standard bias, in seconds; daylight time exists when the
/// daylight date has a month, and its bias is relative to standard time.
pub fn zone_from_tzi(tzi: &TimeZoneInformation) -> Zone {
    let (bias, std_bias, dst_bias) = (i64::from(tzi.bias), i64::from(tzi.standard_bias), i64::from(tzi.daylight_bias));
    let daylight = tzi.daylight_date.month != 0;
    Zone {
        timezone: (bias + std_bias) * 60,
        dstbias: if daylight { (dst_bias - std_bias) * 60 } else { 0 },
        daylight,
        rules: if daylight {
            Rules::Os { start: os_rule(&tzi.daylight_date), end: os_rule(&tzi.standard_date) }
        } else {
            Rules::None
        },
    }
}

/// `_localtime64`: `None` outside 1970 to [`MAX_TIME64`].
pub fn localtime(t: i64, zone: &Zone) -> Option<Tm> {
    if !(0..=MAX_TIME64).contains(&t) {
        return None;
    }
    let local = t - zone.timezone;
    if zone.is_dst(local) {
        let mut tm = breakdown(local - zone.dstbias);
        tm.isdst = 1;
        Some(tm)
    } else {
        Some(breakdown(local))
    }
}

/// The seconds since 1970 that the (possibly unnormalized) fields name,
/// as wall-clock time.
fn fields_seconds(tm: &Tm) -> i64 {
    let mon = i64::from(tm.mon);
    let y = i64::from(tm.year) + 1900 + mon.div_euclid(12);
    let days = days_from_civil(y, mon.rem_euclid(12) + 1, 1) + i64::from(tm.mday) - 1;
    days * 86_400 + i64::from(tm.hour) * 3600 + i64::from(tm.min) * 60 + i64::from(tm.sec)
}

/// `_mktime64`: the time the local fields name and the normalized fields,
/// or `None` outside 1970 to [`MAX_TIME64`]. A positive `isdst` means the
/// fields are daylight time, zero standard time, and a negative one asks
/// the zone.
pub fn mktime(tm: &Tm, zone: &Zone) -> Option<(i64, Tm)> {
    let local = fields_seconds(tm);
    let dst = match tm.isdst {
        x if x > 0 => zone.daylight,
        0 => false,
        _ => zone.is_dst(local),
    };
    let t = local + zone.timezone + if dst { zone.dstbias } else { 0 };
    Some((t, localtime(t, zone)?))
}

/// `_mkgmtime64`: as [`mktime`] for UTC fields, of any time.
pub fn mkgmtime(tm: &Tm) -> (i64, Tm) {
    let t = fields_seconds(tm);
    (t, utc(t))
}

/// Parse a `TZ` value: `tzn[+|-]hh[:mm[:ss]][dzn]` ("_tzset", Microsoft
/// Learn). Returns the zone and the lengths of the standard and daylight
/// names at the start and end of `tz`. `None` when there is no value. The
/// standard name is the first three characters whatever they are: `A5` is a
/// zone of that name without a difference, `ABCDE5` one with the daylight name
/// `DE5` (native run 51923981536, `[zones]`). For msvcrt (`legacy`) whatever
/// follows the difference is a daylight zone, not only a letter (known only
/// from Wine).
///
/// The rules are those of the United States without a daylight name too: a
/// program that sets `_daylight` then has them (the same run). `dstbias` is the
/// first value of `_dstbias`, which no `TZ` changes.
pub fn parse_tz(tz: &[u8], legacy: bool) -> Option<(Zone, usize, core::ops::Range<usize>)> {
    if tz.is_empty() {
        return None;
    }
    let name = tz.len().min(3);
    let mut i = name;
    let neg = match tz.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let number = |i: &mut usize| {
        let mut v = 0i64;
        while let Some(c @ b'0'..=b'9') = tz.get(*i) {
            v = v * 10 + i64::from(c - b'0');
            *i += 1;
        }
        v
    };
    let mut secs = number(&mut i) * 3600;
    if tz.get(i) == Some(&b':') {
        i += 1;
        secs += number(&mut i) * 60;
        if tz.get(i) == Some(&b':') {
            i += 1;
            secs += number(&mut i);
        }
    }
    let timezone = if neg { -secs } else { secs };
    let dzn = i..tz.len().min(i + 3);
    let daylight = !dzn.is_empty() && (legacy || tz[dzn.start].is_ascii_alphabetic());
    let zone = Zone { timezone, dstbias: -3600, daylight, rules: Rules::Us };
    Some((zone, name, if daylight { dzn } else { i..i }))
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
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

/// The `LC_TIME` conventions D107's locales use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeLocale {
    /// The "C" locale: `%c` is `%a %b %e %T %Y` (Windows run 42213276670).
    C,
    /// English (United States): short dates `M/d/yyyy`, times `h:mm:ss tt`.
    EnglishUs,
}

/// What a `_Gettnames` block holds, in [`time_names`]'s order.
pub type Names<'a> = [&'a [u8]; 43];

/// The `LC_TIME` names and pictures of a locale, in `_Gettnames`'s order
/// (D897): seven abbreviated days from Sunday, seven days, twelve
/// abbreviated months, twelve months, AM, PM, the short date, the long
/// date and the time picture.
pub const fn time_names(locale: TimeLocale) -> [&'static str; 43] {
    let mut t = [""; 43];
    let mut i = 0;
    while i < 7 {
        t[i] = DAYS[i].split_at(3).0;
        t[7 + i] = DAYS[i];
        i += 1;
    }
    i = 0;
    while i < 12 {
        t[14 + i] = MONTHS[i].split_at(3).0;
        t[26 + i] = MONTHS[i];
        i += 1;
    }
    t[38] = "AM";
    t[39] = "PM";
    let [short, long, time] = match locale {
        // r3 `timenames-C-gettnames-p-320` to `-p-336`.
        TimeLocale::C => ["MM/dd/yy", "dddd, MMMM dd, yyyy", "HH:mm:ss"],
        // r3 `timenames-en-US-gettnames-p-320` to `-p-336`.
        TimeLocale::EnglishUs => ["M/d/yyyy", "dddd, MMMM d, yyyy", "h:mm:ss tt"],
    };
    t[40] = short;
    t[41] = long;
    t[42] = time;
    t
}

/// The order in which msvcrt's `_Gettnames` block has the texts of
/// [`time_names`]: each short name before its long one (native run 51923981536,
/// `[tnames]`).
pub const fn paired(i: usize) -> usize {
    match i {
        0..14 => i / 2 + 7 * (i % 2),
        14..38 => 14 + (i - 14) / 2 + 12 * (i % 2),
        _ => i,
    }
}

/// The units of [`time_names`]'s texts, each with its NUL.
pub const fn names_units(locale: TimeLocale) -> usize {
    let names = time_names(locale);
    let (mut n, mut i) = (0, 0);
    while i < names.len() {
        n += names[i].len() + 1;
        i += 1;
    }
    n
}

/// [`time_names`]'s texts in UTF-16, one after the other, each with its NUL;
/// `N` is [`names_units`].
pub const fn wide_names<const N: usize>(locale: TimeLocale) -> [u16; N] {
    let names = time_names(locale);
    let mut out = [0; N];
    let (mut n, mut i) = (0, 0);
    while i < names.len() {
        let text = names[i].as_bytes();
        let mut c = 0;
        while c < text.len() {
            out[n + c] = text[c] as u16;
            c += 1;
        }
        n += text.len() + 1;
        i += 1;
    }
    out
}

/// `_Getdays`'s (`months` false) or `_Getmonths`'s text, each name after a
/// colon, the abbreviation first (D897, r3 `timenames-C-getdays
/// :Sun:Sunday:Mon:...`, `-getmonths :Jan:January:...`), into `out`; its
/// length.
pub fn names_text(months: bool, out: &mut [u8; 256]) -> usize {
    let names: &[&str] = if months { &MONTHS } else { &DAYS };
    let mut n = 0;
    for name in names {
        for part in [&name[..3], name] {
            out[n] = b':';
            out[n + 1..n + 1 + part.len()].copy_from_slice(part.as_bytes());
            n += 1 + part.len();
        }
    }
    n
}

/// What `strftime` needs beyond the fields: the zone and its names.
#[derive(Debug)]
pub struct Context<'a> {
    pub locale: TimeLocale,
    /// The names and pictures of the block `_Strftime` was given, which
    /// [`Context::locale`]'s give way to; `%c` is then `%x %X` in "C" too (D897,
    /// r3 `timenames-C-strftime-block-C ...|03/05/24 14:07:09|...` where NULL
    /// gives `Tue Mar  5 14:07:09 2024`).
    pub names: Option<&'a Names<'a>>,
    pub zone: &'a Zone,
    pub std_name: &'a [u8],
    pub dst_name: &'a [u8],
    /// The conversions of the runtimes before Visual Studio 2015 (Learn,
    /// "Visual C++ change history 2003 - 2015"): `%c` is `%x %X` in the "C"
    /// locale too, `%z` is `%Z`, and `%C %D %e %F %g %G %h %n %r %R %t %T %u
    /// %V` are invalid.
    pub legacy: bool,
}

/// Why `strftime` failed: a bad conversion or a field out of range is an
/// invalid parameter; output that does not fit is not.
#[derive(Debug, PartialEq, Eq)]
pub enum FtimeError {
    Invalid,
    Full,
}

/// Where `strftime`'s output goes: a buffer of [`capacity`](Self::capacity) bytes,
/// written piece by piece, in order, each piece whole and only when it
/// fits (D688 rule 7: the CRTs stream it into the program's buffer, whose
/// size can be up to `i32::MAX`, rather than allocate one as large).
pub trait Output {
    /// The bytes the output holds.
    fn capacity(&self) -> usize;
    /// Store `s` at byte `at`; `at + s.len()` is at most
    /// [`capacity`](Self::capacity).
    fn store(&mut self, at: usize, s: &[u8]);
}

impl Output for [u8] {
    fn capacity(&self) -> usize {
        self.len()
    }

    fn store(&mut self, at: usize, s: &[u8]) {
        self[at..at + s.len()].copy_from_slice(s);
    }
}

struct Writer<'a, O: Output + ?Sized> {
    out: &'a mut O,
    n: usize,
}

impl<O: Output + ?Sized> Writer<'_, O> {
    fn put(&mut self, s: &[u8]) -> Result<(), FtimeError> {
        if self.n + s.len() > self.out.capacity() {
            return Err(FtimeError::Full);
        }
        self.out.store(self.n, s);
        self.n += s.len();
        Ok(())
    }

    /// `v` in at least `width` digits, padded with `pad` unless `alt`
    /// (`#`) removes the padding.
    fn num(&mut self, v: i64, width: usize, pad: u8, alt: bool) -> Result<(), FtimeError> {
        let mut buf = [0u8; 24];
        let mut i = buf.len();
        let neg = v < 0;
        let mut u = v.unsigned_abs();
        loop {
            i -= 1;
            buf[i] = b'0' + (u % 10) as u8;
            u /= 10;
            if u == 0 {
                break;
            }
        }
        if !alt {
            while buf.len() - i < width {
                i -= 1;
                buf[i] = pad;
            }
        }
        if neg {
            i -= 1;
            buf[i] = b'-';
        }
        self.put(&buf[i..])
    }
}

fn valid(tm: &Tm) -> bool {
    (0..=59).contains(&tm.sec)
        && (0..=59).contains(&tm.min)
        && (0..=23).contains(&tm.hour)
        && (1..=31).contains(&tm.mday)
        && (0..=11).contains(&tm.mon)
        && (0..=6).contains(&tm.wday)
        && (0..=365).contains(&tm.yday)
        && (-1900..=8099).contains(&tm.year)
}

/// The ISO 8601 week-based year and week of `tm`.
fn iso_week(tm: &Tm) -> (i64, i64) {
    let year = i64::from(tm.year) + 1900;
    let yday = i64::from(tm.yday);
    let wday = (i64::from(tm.wday) + 6) % 7; // Monday 0
    let week = (yday - wday + 10) / 7;
    if week < 1 {
        let py = year - 1;
        let pdays = if is_leap(py) { 366 } else { 365 };
        let pw = (yday + pdays - wday + 10) / 7;
        return (py, pw);
    }
    let days = if is_leap(year) { 366 } else { 365 };
    if week == 53 && yday - wday + 3 >= days {
        return (year + 1, 1);
    }
    (year, week)
}

/// Format `tm` with the bytes of `format` (without its terminator) into
/// `out`. Returns the length, without a terminator. On an error the pieces
/// that fitted before it are in `out`.
pub fn strftime<O: Output + ?Sized>(out: &mut O, format: &[u8], tm: &Tm, cx: &Context) -> Result<usize, FtimeError> {
    let mut w = Writer { out, n: 0 };
    let mut i = 0;
    while i < format.len() {
        let c = format[i];
        i += 1;
        if c != b'%' {
            w.put(&[c])?;
            continue;
        }
        let alt = format.get(i) == Some(&b'#');
        if alt {
            i += 1;
        }
        // C99's modifiers, "parsed but ignored" since Visual Studio 2015 (Learn,
        // "Visual C++ change history 2003 - 2015").
        if !cx.legacy && matches!(format.get(i), Some(b'E' | b'O')) {
            i += 1;
        }
        let Some(&spec) = format.get(i) else { return Err(FtimeError::Invalid) };
        i += 1;
        let spec = match spec {
            b'C' | b'D' | b'e' | b'F' | b'g' | b'G' | b'h' | b'n' | b'r' | b'R' | b't' | b'T' | b'u' | b'V'
                if cx.legacy =>
            {
                return Err(FtimeError::Invalid);
            }
            b'z' if cx.legacy => b'Z',
            spec => spec,
        };
        conversion(&mut w, spec, alt, tm, cx)?;
    }
    Ok(w.n)
}

/// `tm` in a date or time picture of a block (D1329): `d` to `dddd`, `M` to
/// `MMMM`, `yy` and `yyyy`, `h`, `H`, `m` and `s` alone or doubled, `t` (the
/// first letter of AM or PM) and `tt`, as `GetDateFormat` has them; text between
/// apostrophes and every other character as it is. A run longer than its form
/// has its excess letters first, and one `y` is a letter (known only from Wine).
fn picture<O: Output + ?Sized>(
    w: &mut Writer<'_, O>,
    text: &[u8],
    tm: &Tm,
    names: &Names<'_>,
) -> Result<(), FtimeError> {
    let half = names[if tm.hour < 12 { 38 } else { 39 }];
    let (day, month, year) = (tm.wday as usize, tm.mon as usize, i64::from(tm.year) + 1900);
    let mut quoted = false;
    let mut rest = text;
    while let Some(&c) = rest.first() {
        if c == b'\'' {
            quoted = !quoted;
            rest = &rest[1..];
            continue;
        }
        let run = rest.iter().take_while(|&&x| x == c).count();
        let form = match c {
            _ if quoted => 0,
            b'd' | b'M' => run.min(4),
            b'y' => [0, 0, 2, 2, 4][run.min(4)],
            b'h' | b'H' | b'm' | b's' | b't' => run.min(2),
            _ => 0,
        };
        if c != b't' || quoted {
            w.put(&rest[..run - form])?;
        }
        rest = &rest[run..];
        match (c, form) {
            (_, 0) => {}
            (b'd', 1 | 2) => w.num(i64::from(tm.mday), form, b'0', false)?,
            (b'd', 3) => w.put(names[day])?,
            (b'd', _) => w.put(names[7 + day])?,
            (b'M', 1 | 2) => w.num(i64::from(tm.mon) + 1, form, b'0', false)?,
            (b'M', 3) => w.put(names[14 + month])?,
            (b'M', _) => w.put(names[26 + month])?,
            (b'y', 2) => w.num(year.rem_euclid(100), 2, b'0', false)?,
            (b'y', _) => w.num(year, 4, b'0', false)?,
            (b'h', _) => w.num(i64::from(hour12(tm)), form, b'0', false)?,
            (b'H', _) => w.num(i64::from(tm.hour), form, b'0', false)?,
            (b'm', _) => w.num(i64::from(tm.min), form, b'0', false)?,
            (b's', _) => w.num(i64::from(tm.sec), form, b'0', false)?,
            (_, 1) => w.put(half.get(..1).unwrap_or(&[]))?,
            (_, _) => w.put(half)?,
        }
    }
    Ok(())
}

/// The hour from 1 to 12.
fn hour12(tm: &Tm) -> i32 {
    match tm.hour % 12 {
        0 => 12,
        h => h,
    }
}

fn conversion<O: Output + ?Sized>(
    w: &mut Writer<'_, O>,
    spec: u8,
    alt: bool,
    tm: &Tm,
    cx: &Context,
) -> Result<(), FtimeError> {
    let needs_fields = !matches!(spec, b'%' | b'n' | b't' | b'z' | b'Z');
    if needs_fields && !valid(tm) {
        return Err(FtimeError::Invalid);
    }
    let year = i64::from(tm.year) + 1900;
    let hour12 = hour12(tm);
    if let Some(names) = cx.names {
        let text = match spec {
            b'a' => names[tm.wday as usize],
            b'A' => names[7 + tm.wday as usize],
            b'b' | b'h' => names[14 + tm.mon as usize],
            b'B' => names[26 + tm.mon as usize],
            b'p' => names[if tm.hour < 12 { 38 } else { 39 }],
            b'x' => return picture(w, names[if alt { 41 } else { 40 }], tm, names),
            b'X' => return picture(w, names[42], tm, names),
            _ => &[],
        };
        if matches!(spec, b'a' | b'A' | b'b' | b'h' | b'B' | b'p') {
            return w.put(text);
        }
    }
    let us = cx.locale == TimeLocale::EnglishUs;
    match spec {
        b'a' => w.put(&DAYS[tm.wday as usize].as_bytes()[..3]),
        b'A' => w.put(DAYS[tm.wday as usize].as_bytes()),
        b'b' | b'h' => w.put(&MONTHS[tm.mon as usize].as_bytes()[..3]),
        b'B' => w.put(MONTHS[tm.mon as usize].as_bytes()),
        b'c' if alt => {
            conversion(w, b'x', true, tm, cx)?;
            w.put(b" ")?;
            conversion(w, b'X', false, tm, cx)
        }
        b'c' if cx.locale == TimeLocale::C && !cx.legacy && cx.names.is_none() => {
            for &part in b"ab" {
                conversion(w, part, false, tm, cx)?;
                w.put(b" ")?;
            }
            conversion(w, b'e', false, tm, cx)?;
            w.put(b" ")?;
            conversion(w, b'T', false, tm, cx)?;
            w.put(b" ")?;
            conversion(w, b'Y', false, tm, cx)
        }
        b'c' => {
            conversion(w, b'x', false, tm, cx)?;
            w.put(b" ")?;
            conversion(w, b'X', false, tm, cx)
        }
        b'x' if alt => {
            conversion(w, b'A', false, tm, cx)?;
            w.put(b", ")?;
            conversion(w, b'B', false, tm, cx)?;
            w.put(b" ")?;
            w.num(i64::from(tm.mday), 2, b'0', us)?;
            w.put(b", ")?;
            w.num(year, 4, b'0', false)
        }
        b'x' if us => {
            w.num(i64::from(tm.mon) + 1, 1, b'0', false)?;
            w.put(b"/")?;
            w.num(i64::from(tm.mday), 1, b'0', false)?;
            w.put(b"/")?;
            w.num(year, 4, b'0', false)
        }
        b'x' | b'D' => {
            w.num(i64::from(tm.mon) + 1, 2, b'0', alt)?;
            w.put(b"/")?;
            w.num(i64::from(tm.mday), 2, b'0', alt)?;
            w.put(b"/")?;
            w.num(year.rem_euclid(100), 2, b'0', alt)
        }
        b'X' if us => {
            w.num(i64::from(hour12), 1, b'0', false)?;
            w.put(b":")?;
            w.num(i64::from(tm.min), 2, b'0', false)?;
            w.put(b":")?;
            w.num(i64::from(tm.sec), 2, b'0', false)?;
            w.put(b" ")?;
            conversion(w, b'p', false, tm, cx)
        }
        b'X' | b'T' => {
            w.num(i64::from(tm.hour), 2, b'0', alt && spec == b'T')?;
            w.put(b":")?;
            w.num(i64::from(tm.min), 2, b'0', alt && spec == b'T')?;
            w.put(b":")?;
            w.num(i64::from(tm.sec), 2, b'0', alt && spec == b'T')
        }
        b'C' => w.num(year.div_euclid(100), 2, b'0', alt),
        b'd' => w.num(i64::from(tm.mday), 2, b'0', alt),
        b'e' => w.num(i64::from(tm.mday), 2, b' ', alt),
        b'F' => {
            w.num(year, 4, b'0', alt)?;
            w.put(b"-")?;
            w.num(i64::from(tm.mon) + 1, 2, b'0', alt)?;
            w.put(b"-")?;
            w.num(i64::from(tm.mday), 2, b'0', alt)
        }
        b'g' => w.num(iso_week(tm).0.rem_euclid(100), 2, b'0', false),
        b'G' => w.num(iso_week(tm).0, 4, b'0', false),
        b'H' => w.num(i64::from(tm.hour), 2, b'0', alt),
        b'I' => w.num(i64::from(hour12), 2, b'0', alt),
        b'j' => w.num(i64::from(tm.yday) + 1, 3, b'0', alt),
        b'm' => w.num(i64::from(tm.mon) + 1, 2, b'0', alt),
        b'M' => w.num(i64::from(tm.min), 2, b'0', alt),
        b'n' => w.put(b"\n"),
        b'p' => w.put(if tm.hour < 12 { b"AM" } else { b"PM" }),
        b'r' => {
            w.num(i64::from(hour12), 2, b'0', alt)?;
            w.put(b":")?;
            w.num(i64::from(tm.min), 2, b'0', alt)?;
            w.put(b":")?;
            w.num(i64::from(tm.sec), 2, b'0', alt)?;
            w.put(b" ")?;
            conversion(w, b'p', false, tm, cx)
        }
        b'R' => {
            w.num(i64::from(tm.hour), 2, b'0', alt)?;
            w.put(b":")?;
            w.num(i64::from(tm.min), 2, b'0', alt)
        }
        b'S' => w.num(i64::from(tm.sec), 2, b'0', alt),
        b't' => w.put(b"\t"),
        b'u' => w.num(if tm.wday == 0 { 7 } else { i64::from(tm.wday) }, 1, b'0', false),
        b'U' => w.num((i64::from(tm.yday) + 7 - i64::from(tm.wday)) / 7, 2, b'0', alt),
        b'V' => w.num(iso_week(tm).1, 2, b'0', alt),
        b'w' => w.num(i64::from(tm.wday), 1, b'0', false),
        b'W' => w.num((i64::from(tm.yday) + 7 - (i64::from(tm.wday) + 6) % 7) / 7, 2, b'0', alt),
        b'y' => w.num(year.rem_euclid(100), 2, b'0', alt),
        b'Y' => w.num(year, 4, b'0', alt),
        b'z' => {
            let off = -(cx.zone.timezone + if tm.isdst > 0 { cx.zone.dstbias } else { 0 });
            w.put(if off < 0 { b"-" } else { b"+" })?;
            let off = off.abs() / 60;
            w.num(off / 60, 2, b'0', false)?;
            w.num(off % 60, 2, b'0', false)
        }
        b'Z' => w.put(if tm.isdst > 0 { cx.dst_name } else { cx.std_name }),
        b'%' => w.put(b"%"),
        _ => Err(FtimeError::Invalid),
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    fn tm(y: i32, mon: i32, d: i32, h: i32, mi: i32, s: i32) -> Tm {
        Tm { sec: s, min: mi, hour: h, mday: d, mon, year: y - 1900, ..Tm::default() }
    }

    #[test]
    fn civil_round_trips_and_fixed_anchors() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        for z in [-1_000_000, -1, 0, 59, 365, 11_016, 24_855, 376_199] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
    }

    #[test]
    fn gmtime_fields_and_range() {
        let t = gmtime(951_782_400).unwrap(); // 2000-02-29 00:00:00, a Tuesday
        assert_eq!((t.year, t.mon, t.mday, t.wday, t.yday, t.isdst), (100, 1, 29, 2, 59, 0));
        let t = gmtime(2_147_483_648).unwrap(); // 2038-01-19 03:14:08
        assert_eq!((t.year, t.mon, t.mday, t.hour, t.min, t.sec), (138, 0, 19, 3, 14, 8));
        let t = gmtime(MAX_TIME64).unwrap();
        assert_eq!((t.year, t.mon, t.mday, t.hour, t.min, t.sec, t.yday), (1101, 0, 19, 7, 59, 59, 18));
        assert_eq!(gmtime(-1), None);
        assert_eq!(gmtime(MAX_TIME64 + 1), None);
        assert_eq!(gmtime(0).unwrap().wday, 4);
    }

    #[test]
    fn tz_values_and_us_rules() {
        let (z, n, d) = parse_tz(b"PST8PDT", false).unwrap();
        assert_eq!((z.timezone, z.dstbias, z.daylight, n, d), (28_800, -3600, true, 3, 4..7));
        let (z, _, d) = parse_tz(b"GST-1:30", false).unwrap();
        assert_eq!((z.timezone, z.daylight, d), (-5400, false, 8..8));
        assert_eq!(parse_tz(b"", false), None);
        // What is no letter after the difference is a zone to msvcrt only.
        assert!(!parse_tz(b"GST-1 x", false).unwrap().0.daylight);
        let (z, _, d) = parse_tz(b"GST-1 x", true).unwrap();
        assert_eq!((z.daylight, d), (true, 5..7));
        assert!(!parse_tz(b"GST-1", true).unwrap().0.daylight);
        // Native run 51923981536, `[zones]`.
        for legacy in [false, true] {
            for (tz, timezone, std, dst) in [
                (&b"A5"[..], 0, 2, 2..2),
                (b"ABC", 0, 3, 3..3),
                (b"ABCDE5FGHIJ", 0, 3, 3..6),
                (b"ABC5:30:15DEF", 19_815, 3, 10..13),
                (b"XYZ-3:30QRS", -12_600, 3, 8..11),
                (b"ABC5DEF,M3.2.0,M11.1.0", 18_000, 3, 4..7),
            ] {
                let (z, n, d) = parse_tz(tz, legacy).unwrap();
                assert_eq!((z.timezone, z.daylight, n, d), (timezone, !dst.is_empty(), std, dst));
            }
        }
        let (pst, _, _) = parse_tz(b"PST8PDT", false).unwrap();
        // 2024-03-10 09:59:59 UTC is 01:59:59 PST; a second later 03:00 PDT.
        let before = localtime(1_710_064_799, &pst).unwrap();
        assert_eq!((before.hour, before.min, before.isdst), (1, 59, 0));
        let after = localtime(1_710_064_800, &pst).unwrap();
        assert_eq!((after.hour, after.min, after.isdst), (3, 0, 1));
        // 2024-11-03 08:59:59 UTC is 01:59:59 PDT; then 01:00 PST.
        assert_eq!(localtime(1_730_624_399, &pst).unwrap().isdst, 1);
        let end = localtime(1_730_624_400, &pst).unwrap();
        assert_eq!((end.hour, end.isdst), (1, 0));
        // 2006 used the first Sunday of April.
        assert_eq!(localtime(1_143_885_600, &pst).unwrap().isdst, 0); // 2006-04-01 10:00 UTC
        assert_eq!(localtime(1_144_056_600, &pst).unwrap().isdst, 1); // 2006-04-03 09:30 UTC
    }

    #[test]
    fn zone_from_time_zone_information() {
        let mut tzi = TimeZoneInformation::default();
        assert_eq!(zone_from_tzi(&tzi), Zone::UTC);
        // Central European: bias -60, DST from the last Sunday of March at
        // 02:00 to the last Sunday of October at 03:00, bias -60.
        tzi.bias = -60;
        let date = |month, hour| SystemTime { month, day: 5, hour, ..SystemTime::default() };
        tzi.standard_date = date(10, 3);
        tzi.daylight_date = date(3, 2);
        tzi.daylight_bias = -60;
        let z = zone_from_tzi(&tzi);
        assert_eq!((z.timezone, z.dstbias, z.daylight), (-3600, -3600, true));
        // 2024-03-31 01:00 UTC is 03:00 CEST; 00:59:59 UTC is 01:59:59 CET.
        assert_eq!(localtime(1_711_846_800, &z).unwrap().hour, 3);
        assert_eq!(localtime(1_711_846_799, &z).unwrap().isdst, 0);
        // 2024-10-27 01:00 UTC is 02:00 CET again.
        let back = localtime(1_729_990_800, &z).unwrap();
        assert_eq!((back.hour, back.isdst), (2, 0));
        assert_eq!(localtime(1_729_990_799, &z).unwrap().isdst, 1);
    }

    #[test]
    fn mktime_normalizes_and_checks_range() {
        let (t, n) = mktime(&tm(2000, 1, 30, 0, 0, 0), &Zone::UTC).unwrap();
        assert_eq!(t, 951_868_800);
        assert_eq!((n.mon, n.mday, n.wday, n.yday), (2, 1, 3, 60));
        let (t, _) = mktime(&tm(1970, 0, 1, 0, 0, -1 + 61), &Zone::UTC).unwrap();
        assert_eq!(t, 60);
        assert_eq!(mktime(&tm(1969, 11, 31, 23, 59, 59), &Zone::UTC), None);
        let (pst, _, _) = parse_tz(b"PST8PDT", false).unwrap();
        let mut july = tm(2024, 6, 1, 12, 0, 0);
        july.isdst = -1;
        let (t, n) = mktime(&july, &pst).unwrap();
        assert_eq!((t, n.isdst, n.hour), (1_719_860_400, 1, 12));
        assert_eq!(mkgmtime(&tm(2038, 0, 19, 3, 14, 8)).0, 2_147_483_648);
        // Native run C13.
        let (t, n) = mkgmtime(&tm(1969, 11, 31, 12, 0, 0));
        assert_eq!((t, n.wday, n.yday, n.hour), (-43_200, 4, 364, 12));
    }

    fn fmt(f: &[u8], tm: &Tm, locale: TimeLocale) -> Result<([u8; 128], usize), FtimeError> {
        let mut out = [0u8; 128];
        let cx = Context { locale, names: None, zone: &Zone::UTC, std_name: b"UTC", dst_name: b"", legacy: false };
        let n = strftime(&mut out[..], f, tm, &cx)?;
        Ok((out, n))
    }

    /// An output that records each piece stored and where.
    struct Pieces {
        len: usize,
        got: [(usize, usize); 8],
        n: usize,
    }

    impl Output for Pieces {
        fn capacity(&self) -> usize {
            self.len
        }

        fn store(&mut self, at: usize, s: &[u8]) {
            self.got[self.n] = (at, s.len());
            self.n += 1;
        }
    }

    #[test]
    fn strftime_stores_whole_pieces_in_order_until_one_does_not_fit() {
        let t = gmtime(795_184_889).unwrap(); // 1995-03-14 12:41:29
        let cx = Context {
            locale: TimeLocale::C,
            names: None,
            zone: &Zone::UTC,
            std_name: b"",
            dst_name: b"",
            legacy: false,
        };
        let mut o = Pieces { len: 6, got: [(0, 0); 8], n: 0 };
        // "1995", "-", "03": the month does not fit after 5 bytes.
        assert_eq!(strftime(&mut o, b"%Y-%m", &t, &cx), Err(FtimeError::Full));
        assert_eq!(&o.got[..o.n], &[(0, 4), (4, 1)]);
        let mut o = Pieces { len: 7, got: [(0, 0); 8], n: 0 };
        assert_eq!(strftime(&mut o, b"%y-%m", &t, &cx), Ok(5));
        assert_eq!(&o.got[..o.n], &[(0, 2), (2, 1), (3, 2)]);
    }

    /// r3's `_Getdays`, `_Getmonths` and `_Gettnames` texts (D897).
    #[test]
    fn time_names_follow_r3() {
        let mut b = [0u8; 256];
        let n = names_text(false, &mut b);
        assert_eq!(&b[..n], b":Sun:Sunday:Mon:Monday:Tue:Tuesday:Wed:Wednesday:Thu:Thursday:Fri:Friday:Sat:Saturday");
        let n = names_text(true, &mut b);
        assert_eq!(
            &b[..n],
            &b":Jan:January:Feb:February:Mar:March:Apr:April:May:May:Jun:June:Jul:July:Aug:August:Sep:September:Oct:October:Nov:November:Dec:December"[..]
        );
        let c = time_names(TimeLocale::C);
        assert_eq!((c[0], c[7], c[14], c[26], c[38], c[39]), ("Sun", "Sunday", "Jan", "January", "AM", "PM"));
        assert_eq!((c[40], c[41], c[42]), ("MM/dd/yy", "dddd, MMMM dd, yyyy", "HH:mm:ss"));
        let us = time_names(TimeLocale::EnglishUs);
        assert_eq!((us[40], us[41], us[42]), ("M/d/yyyy", "dddd, MMMM d, yyyy", "h:mm:ss tt"));
    }

    /// A program may give `_Strftime` a block with names and pictures of its own.
    #[test]
    fn msvcrt_names_follow_the_native_run() {
        // The block ends 263 bytes after its pointers on both widths.
        assert_eq!(names_units(TimeLocale::C), 263);
        let names = time_names(TimeLocale::C);
        let order: [&str; 43] = core::array::from_fn(|i| names[paired(i)]);
        assert_eq!(order[..4], ["Sun", "Sunday", "Mon", "Monday"]);
        assert_eq!(order[12..18], ["Sat", "Saturday", "Jan", "January", "Feb", "February"]);
        assert_eq!(order[36..], ["Dec", "December", "AM", "PM", "MM/dd/yy", "dddd, MMMM dd, yyyy", "HH:mm:ss"]);
        let wide: [u16; names_units(TimeLocale::EnglishUs)] = wide_names(TimeLocale::EnglishUs);
        for (text, name) in wide.split_inclusive(|&c| c == 0).zip(time_names(TimeLocale::EnglishUs)) {
            assert!(text.iter().copied().eq(name.encode_utf16().chain([0])), "{name}");
        }
    }

    #[test]
    fn strftime_uses_the_names_and_pictures_of_a_block() {
        let t = gmtime(1_159_081_383).unwrap(); // 2006-09-24 07:03:03, a Sunday
        let mut names = time_names(TimeLocale::C).map(str::as_bytes);
        (names[0], names[7], names[22], names[34]) = (b"do", b"domenica", b"set", b"settembre");
        (names[38], names[39]) = (b"mat", b"pom");
        (names[40], names[41], names[42]) = (b"dd.MM.yyyy", b"dddd d MMMM yy", b"HH'h'mm");
        let put = |names: &Names, format: &[u8]| {
            let mut out = [0u8; 128];
            let cx = Context {
                locale: TimeLocale::EnglishUs,
                names: Some(names),
                zone: &Zone::UTC,
                std_name: b"",
                dst_name: b"",
                legacy: true,
            };
            let n = strftime(&mut out[..], format, &t, &cx).unwrap();
            std::string::String::from_utf8(out[..n].to_vec()).unwrap()
        };
        assert_eq!(put(&names, b"%a %A %b %B %p"), "do domenica set settembre mat");
        assert_eq!(put(&names, b"%x|%X|%c"), "24.09.2006|07h03|24.09.2006 07h03");
        assert_eq!(put(&names, b"%#x|%#X|%#c"), "domenica 24 settembre 06|07h03|domenica 24 settembre 06 07h03");
        assert_eq!(put(&names, b"%d %H %Y"), "24 07 2006");
        for (picture, want) in [
            (&b"ddd MMM"[..], "do set"),
            (b"M-d h:m:s t tt", "9-24 7:3:3 m mat"),
            (b"MMMMMM ddddd", "MMsettembre ddomenica"),
            (b"y yyy yyyyy", "y y06 y2006"),
            (b"hhh ttt", "h07 mat"),
            (b"'day' d 'to''day' 'dd", "day 24 today dd"),
            (b"D Y %a", "D Y %a"),
            (b"", ""),
        ] {
            names[40] = picture;
            assert_eq!(put(&names, b"%x"), want);
        }
    }

    #[test]
    fn asctime_of_days_and_years_there_are_not() {
        for legacy in [false, true] {
            let text = |t: &Tm| asctime(t, legacy);
            let mut t = Tm { mday: 31, mon: 5, year: 90, ..Tm::default() };
            assert_eq!(text(&t), None);
            t.mday = 30;
            assert!(text(&t).is_some());
            (t.mon, t.mday) = (1, 29);
            assert_eq!(text(&t), None);
            t.year = 104;
            assert!(text(&t).is_some());
            (t.year, t.mday) = (10_000 - 1900, 28);
            assert_eq!(&text(&t).unwrap()[20..], b":000\n\0");
            t.year = -1;
            assert_eq!(text(&t), None);
            t.year = 113;
            t.sec = 60;
            assert_eq!(text(&t).is_some(), !legacy);
        }
    }

    #[test]
    fn strftime_before_visual_studio_2015() {
        let t = gmtime(795_184_889).unwrap();
        let cx = |legacy| Context {
            locale: TimeLocale::C,
            names: None,
            zone: &Zone::UTC,
            std_name: b"UTC",
            dst_name: b"",
            legacy,
        };
        let mut out = [0u8; 64];
        let n = strftime(&mut out[..], b"%c|%z|%Z", &t, &cx(true)).unwrap();
        assert_eq!(&out[..n], b"03/14/95 12:41:29|UTC|UTC");
        for c in *b"CDeFgGhnrRtTuV" {
            assert_eq!(strftime(&mut out[..], &[b'%', c], &t, &cx(true)), Err(FtimeError::Invalid));
            assert!(strftime(&mut out[..], &[b'%', c], &t, &cx(false)).is_ok());
        }
        let n = strftime(&mut out[..], b"%Ey %OH %#Od", &t, &cx(false)).unwrap();
        assert_eq!(&out[..n], b"95 12 14");
        for f in [b"%E".as_slice(), b"%EOy", b"%E#y", b"%Eq"] {
            assert_eq!(strftime(&mut out[..], f, &t, &cx(false)), Err(FtimeError::Invalid));
        }
        assert_eq!(strftime(&mut out[..], b"%Ey", &t, &cx(true)), Err(FtimeError::Invalid));
    }

    #[test]
    fn strftime_c_locale_conversions() {
        let t = gmtime(795_184_889).unwrap(); // 1995-03-14 12:41:29, a Tuesday
        let cases: [(&[u8], &[u8]); 16] = [
            (b"%a %A %b %B %h", b"Tue Tuesday Mar March Mar"),
            (b"%c", b"Tue Mar 14 12:41:29 1995"),
            (b"%#c", b"Tuesday, March 14, 1995 12:41:29"),
            (b"%x|%X|%#x", b"03/14/95|12:41:29|Tuesday, March 14, 1995"),
            (b"%d %e %#d %j %#j", b"14 14 14 073 73"),
            (b"%D %F %T %R %r", b"03/14/95 1995-03-14 12:41:29 12:41 12:41:29 PM"),
            (b"%H %I %M %S %p", b"12 12 41 29 PM"),
            (b"%m %y %Y %C", b"03 95 1995 19"),
            (b"%u %w %U %W %V %g %G", b"2 2 11 11 11 95 1995"),
            (b"%z %Z %%", b"+0000 UTC %"),
            (b"%n%t", b"\n\t"),
            (b"%#H:%#M", b"12:41"),
            (b"plain", b"plain"),
            (b"", b""),
            (b"%e", b"14"),
            (b"%#e", b"14"),
        ];
        for (f, want) in cases {
            let (out, n) = fmt(f, &t, TimeLocale::C).unwrap();
            assert_eq!(&out[..n], want, "{}", core::str::from_utf8(f).unwrap());
        }
        let (out, n) = fmt(b"%c|%x|%X", &t, TimeLocale::EnglishUs).unwrap();
        assert_eq!(&out[..n], b"3/14/1995 12:41:29 PM|3/14/1995|12:41:29 PM");
        // r3's fixed time through the "C" locale, the "C" block and the
        // English (United States) one (`timenames-C-strftime-null`,
        // `-block-C`, `-block-en-US`, D897).
        let r3 = gmtime(1_709_647_629).unwrap(); // 2024-03-05 14:07:09, a Tuesday
        let f: &[u8] = b"%a|%A|%b|%B|%p|%x|%X|%c|%#x";
        let block = |locale| time_names(locale).map(str::as_bytes);
        let (c_names, us_names) = (block(TimeLocale::C), block(TimeLocale::EnglishUs));
        for (locale, names, want) in [
            (
                TimeLocale::C,
                None,
                &b"Tue|Tuesday|Mar|March|PM|03/05/24|14:07:09|Tue Mar  5 14:07:09 2024|Tuesday, March 05, 2024"[..],
            ),
            (
                TimeLocale::EnglishUs,
                Some(&c_names),
                b"Tue|Tuesday|Mar|March|PM|03/05/24|14:07:09|03/05/24 14:07:09|Tuesday, March 05, 2024",
            ),
            (
                TimeLocale::EnglishUs,
                None,
                b"Tue|Tuesday|Mar|March|PM|3/5/2024|2:07:09 PM|3/5/2024 2:07:09 PM|Tuesday, March 5, 2024",
            ),
            (
                TimeLocale::C,
                Some(&us_names),
                b"Tue|Tuesday|Mar|March|PM|3/5/2024|2:07:09 PM|3/5/2024 2:07:09 PM|Tuesday, March 5, 2024",
            ),
        ] {
            let mut out = [0u8; 128];
            let cx = Context { locale, names, zone: &Zone::UTC, std_name: b"", dst_name: b"", legacy: false };
            let n = strftime(&mut out[..], f, &r3, &cx).unwrap();
            assert_eq!(&out[..n], want, "{locale:?}");
        }
        let jan1 = gmtime(1_104_537_600).unwrap(); // 2005-01-01, a Saturday: ISO week 53 of 2004
        let (out, n) = fmt(b"%V %G %e", &jan1, TimeLocale::C).unwrap();
        assert_eq!(&out[..n], b"53 2004  1");
        assert_eq!(fmt(b"%Q", &t, TimeLocale::C).err(), Some(FtimeError::Invalid));
        assert_eq!(fmt(b"%", &t, TimeLocale::C).err(), Some(FtimeError::Invalid));
        let mut bad = t;
        bad.mon = 12;
        assert_eq!(fmt(b"%m", &bad, TimeLocale::C).err(), Some(FtimeError::Invalid));
        assert_eq!(fmt(b"%%", &bad, TimeLocale::C).unwrap().1, 1);
        let mut small = [0u8; 4];
        let cx = Context {
            locale: TimeLocale::C,
            names: None,
            zone: &Zone::UTC,
            std_name: b"",
            dst_name: b"",
            legacy: false,
        };
        assert_eq!(strftime(&mut small[..], b"%Y-", &t, &cx), Err(FtimeError::Full));
    }
}

/// Fixed English asctime representation, including LF and NUL. yday/isdst do
/// not affect this representation. Reject invalid fields before indexing.
/// A year past 9999 has thousands that go on after `9` in ASCII, and a day its
/// month has not is refused; msvcrt (`legacy`) refuses a second of 60 too, which
/// ucrtbase takes (native run 51923981536, `[asctime]`).
pub fn asctime(tm: &Tm, legacy: bool) -> Option<[u8; 26]> {
    if !(0..=if legacy { 59 } else { 60 }).contains(&tm.sec)
        || !(0..=59).contains(&tm.min)
        || !(0..=23).contains(&tm.hour)
        || !(0..=11).contains(&tm.mon)
        || !(0..=6).contains(&tm.wday)
        || tm.year < 0
        || !(1..=month_days(i64::from(tm.year) + 1900, i64::from(tm.mon) + 1)).contains(&i64::from(tm.mday))
    {
        return None;
    }
    let mut b = *b"Sun Jan  1 00:00:00 1900\n\0";
    b[..3].copy_from_slice(&b"SunMonTueWedThuFriSat"[3 * tm.wday as usize..3 * tm.wday as usize + 3]);
    b[4..7].copy_from_slice(&b"JanFebMarAprMayJunJulAugSepOctNovDec"[3 * tm.mon as usize..3 * tm.mon as usize + 3]);
    for (at, value) in [(8, tm.mday), (11, tm.hour), (14, tm.min), (17, tm.sec)] {
        b[at] = b'0' + (value / 10) as u8;
        b[at + 1] = b'0' + (value % 10) as u8;
    }
    if tm.mday < 10 {
        b[8] = b' ';
    }
    let y = i64::from(tm.year) + 1900;
    b[20] = b'0'.wrapping_add((y / 1000) as u8);
    for (at, unit) in [(21, 100), (22, 10), (23, 1)] {
        b[at] = b'0' + (y / unit % 10) as u8;
    }
    Some(b)
}
#[cfg(test)]
mod asctime_tests {
    use super::*;
    #[test]
    fn fixed_representation_and_ignored_fields() {
        let t = Tm::from_array([55, 3, 2, 2, 0, 80, 3, -1, -1]);
        assert_eq!(asctime(&t, false), Some(*b"Wed Jan  2 02:03:55 1980\n\0"));
        let mut t = t;
        t.year = 8099;
        t.mon = 11;
        t.mday = 31;
        t.wday = 6;
        assert_eq!(asctime(&t, false), Some(*b"Sat Dec 31 02:03:55 9999\n\0"));
    }
    #[test]
    fn invalid_fields_never_index_or_truncate() {
        for (field, value) in [(0, -1), (0, 61), (1, 60), (2, 24), (3, 0), (3, 32), (4, 12), (5, -1), (6, 7)] {
            let mut a = [0, 0, 0, 1, 0, 0, 0, 0, 0];
            a[field] = value;
            assert_eq!(asctime(&Tm::from_array(a), false), None);
        }
    }
}
