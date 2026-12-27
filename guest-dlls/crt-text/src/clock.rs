//! The clock and calendar time over `crt::calendar` (D177, D178, D892, D893,
//! D897), for the calling runtime (D1329): its time zone ([`ZoneSlots`]), its
//! `TZ`, its thread's `tm` and text buffers and its errors.

use core::mem::offset_of;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

use crt::calendar::{self, Rule, Rules, TimeLocale, Tm, Zone};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, PTR_BYTES};
use guest_common::sync::AtomicPointer;
use nt_types::Ptr;
use nt_types::abi::TimeZoneInformation;

use crate::errno::{self, EINVAL};
use crate::imports::{
    GetLastError, GetLocalTime, GetSystemTimeAsFileTime, GetTimeZoneInformation, SetLocalTime, WideCharToMultiByte,
};
use crate::invalid;
use crate::ptr::cstr;
use crate::runtime::Runtime;
use crate::time::{ftime_tl, put_text, wcsftime_tl};

/// A runtime's `_timezone`, `_daylight`, `_dstbias` and `_tzname`, which a
/// program can read and write, and the rest of its zone.
#[derive(Clone, Copy)]
pub struct ZoneSlots {
    pub timezone: &'static AtomicI32,
    pub daylight: &'static AtomicI32,
    pub dstbias: &'static AtomicI32,
    /// Two pointers to [`ZoneData::names`].
    pub tzname: &'static [AtomicPointer; 2],
    pub data: &'static ZoneData,
}

/// What `_tzset` keeps for itself: the daylight rules of `localtime` and
/// `mktime` (before it, those of the United States), the two names, of 64
/// bytes each, whether it ran, and the `TZ` it saw last.
pub struct ZoneData {
    rules: [AtomicU64; 2],
    kind: AtomicI32,
    names: [[AtomicU64; 8]; 2],
    set: AtomicBool,
    /// The bytes of the last `TZ` with its NUL, or an empty text when the zone is
    /// the operating system's or the value is too long to keep.
    seen: [AtomicU64; SEEN_WORDS],
}

/// A `TZ` of up to `8 * SEEN_WORDS - 1` bytes is remembered; a longer one is
/// read again by each `_tzset`.
const SEEN_WORDS: usize = 16;

impl ZoneData {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self {
            rules: [const { AtomicU64::new(0) }; 2],
            kind: AtomicI32::new(1),
            names: [const { [const { AtomicU64::new(0) }; 8] }; 2],
            set: AtomicBool::new(false),
            seen: [const { AtomicU64::new(0) }; SEEN_WORDS],
        }
    }
}

/// The UTC time in seconds.
fn now() -> i64 {
    let mut ticks = 0u64;
    GetSystemTimeAsFileTime(ptr::addr_of(&mut ticks));
    crt::time::filetime_to_time64(ticks).unwrap_or(-1)
}

/// `_time64`: the UTC time, stored at `out` too unless that is NULL.
pub fn time64_to(out: u64) -> i64 {
    let seconds = now();
    if out != 0 {
        ptr::write_u64(out, seconds as u64);
    }
    seconds
}

/// `_time32` (D1030): as [`time64_to`], -1 past 2038 (D892's rule, inferred).
pub fn time32_to(out: u64) -> i32 {
    let seconds = time32(now());
    if out != 0 {
        ptr::write_u32(out, seconds as u32);
    }
    seconds
}

/// The latest time the `__time32_t` functions represent, 23:59:59 January
/// 18, 2038, UTC (Learn "ctime, ...", "mktime, ...", "_mkgmtime, ...",
/// "_futime, ...": D893).
pub const MAX_TIME32: i64 = 2_147_471_999;
const HALF_DAY: i64 = 12 * 60 * 60;

/// The latest `__time64_t`, 23:59:59 December 31, 3000, UTC.
pub const MAX_TIME64: i64 = 32_535_215_999;

/// A `time_t` as `__time32_t`: -1 when it does not fit (D892's rule,
/// inferred: the "no time" value).
pub fn time32(t: i64) -> i32 {
    i32::try_from(t).unwrap_or(-1)
}

/// The time at `src`: a `__time32_t` (`t32`) or a `__time64_t`.
pub fn read_time(src: u64, t32: bool) -> i64 {
    if t32 { i64::from(ptr::read_u32(src) as i32) } else { ptr::read_u64(src) as i64 }
}

/// What `_ftime*` reports, in `st`: the UTC time, its milliseconds, the
/// state's `_timezone` in minutes and whether daylight time is in effect
/// now, after the state's `_tzset` if nobody ran it (D892).
pub fn ftime_now(st: impl Runtime) -> (i64, u16, i16, i16) {
    let z = zone_in(st);
    let mut ticks = 0u64;
    GetSystemTimeAsFileTime(&mut ticks as *mut u64 as u64);
    let time = crt::time::filetime_to_time64(ticks).unwrap_or(-1);
    let dst = calendar::localtime(time, &z).is_some_and(|tm| tm.isdst > 0);
    (time, (ticks / 10_000 % 1000) as u16, (z.timezone / 60) as i16, i16::from(dst))
}

pub fn ftime64_in(st: impl Runtime, out: u64) {
    if out == 0 {
        return invalid::fail_in(st, ());
    }
    let (time, millitm, timezone, dstflag) = ftime_now(st);
    GuestPtr::<crt::abi::Timeb64>::new(out).write(crt::abi::Timeb64 { time, millitm, timezone, dstflag, _pad0: 0 });
}

/// `_ftime32` (D893): `_ftime64` into a `__timeb32`; a time past 2038 is
/// -1 (inferred, D892's rule).
pub fn ftime32_in(st: impl Runtime, out: u64) {
    if out == 0 {
        return invalid::fail_in(st, ());
    }
    let (time, millitm, timezone, dstflag) = ftime_now(st);
    GuestPtr::<crt::abi::Timeb32>::new(out).write(crt::abi::Timeb32 {
        time: time32(time),
        millitm,
        timezone,
        dstflag,
        _pad0: 0,
    });
}

/// `_ftime64_s` and `_ftime32_s` (D893, Learn "_ftime_s, ..."): the plain
/// function, then 0; NULL is an invalid parameter returning `EINVAL`.
pub fn ftime64_s_in(st: impl Runtime, out: u64) -> i32 {
    if out == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ftime64_in(st, out);
    0
}

pub fn ftime32_s_in(st: impl Runtime, out: u64) -> i32 {
    if out == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ftime32_in(st, out);
    0
}

/// The local time as `GetLocalTime` gives it: the `tm` (its day of the
/// year from the date; `tm_isdst` 1 when the operating system's zone is in
/// daylight time) and the milliseconds.
pub fn local_now() -> (Tm, u32) {
    let mut s = nt_types::abi::SystemTime::default();
    GetLocalTime(ptr::addr_of(&mut s));
    let f = s.fields();
    let mut tm = Tm {
        sec: i32::from(f.second),
        min: i32::from(f.minute),
        hour: i32::from(f.hour),
        mday: i32::from(f.day),
        mon: i32::from(f.month) - 1,
        year: i32::from(f.year) - 1900,
        wday: i32::from(f.weekday),
        yday: 0,
        isdst: 0,
    };
    if let Some((_, n)) = calendar::mkgmtime(&tm) {
        tm.yday = n.yday;
    }
    let mut tzi = TimeZoneInformation::default();
    // `TIME_ZONE_ID_DAYLIGHT`.
    tm.isdst = i32::from(GetTimeZoneInformation(ptr::addr_of(&mut tzi)) == 2);
    (tm, u32::from(f.milliseconds))
}

/// `unsigned _getsystime(struct tm *tp)` (D893; no Learn page, inferred
/// from its name and `_setsystime`'s): the operating system's local time
/// into `*tp`, returning the milliseconds. NULL is an invalid parameter
/// (inferred).
pub fn getsystime_in(st: impl Runtime, tp: u64) -> u32 {
    if tp == 0 {
        return invalid::fail_in(st, 0);
    }
    let (tm, ms) = local_now();
    write_tm(tp, &tm);
    ms
}

/// `unsigned _setsystime(struct tm *tp, unsigned ms)` (D893; no Learn page,
/// inferred): `SetLocalTime` of the fields, 0 on success, else the
/// operating system's error, also recorded in `_doserrno` and `errno`. It
/// goes through kernelbase's `SetLocalTime`, which minwine refuses with
/// `ERROR_PRIVILEGE_NOT_HELD` (the host clock is never the guest's). NULL,
/// or fields no `SYSTEMTIME` holds, is an invalid parameter (inferred).
pub fn setsystime_in(st: impl Runtime, tp: u64, ms: u32) -> u32 {
    if tp == 0 {
        return invalid::fail_in(st, EINVAL as u32);
    }
    let t = read_tm(tp);
    let field = |v: i32| u16::try_from(v).ok();
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second), Ok(milliseconds)) = (
        field(t.year + 1900),
        field(t.mon + 1),
        field(t.mday),
        field(t.hour),
        field(t.min),
        field(t.sec),
        u16::try_from(ms),
    ) else {
        return invalid::fail_in(st, EINVAL as u32);
    };
    let mut s = nt_types::abi::SystemTime::from_fields(&rtl::time::TimeFields {
        year: year as _,
        month: month as _,
        day: day as _,
        hour: hour as _,
        minute: minute as _,
        second: second as _,
        milliseconds: milliseconds as _,
        weekday: 0,
    });
    if SetLocalTime(ptr::addr_of(&mut s)) != 0 {
        return 0;
    }
    let e = GetLastError();
    st.os_error(e);
    e
}

pub const NAME_LEN: u64 = 64;

pub fn name_addr(st: impl Runtime, i: usize) -> u64 {
    st.zone_slots().data.names[i].as_ptr() as u64
}

pub fn set_name(st: impl Runtime, i: usize, s: &[u8]) {
    let n = s.len().min(NAME_LEN as usize - 1);
    ptr::copy(name_addr(st, i), s.as_ptr() as u64, n as u64);
    GuestPtr::<u8>::new(name_addr(st, i)).add(n).write(0);
}

pub fn pack(r: &Rule) -> u64 {
    (r.month as u64) | (r.week as u64) << 8 | (r.wday as u64) << 16 | (r.time as u64) << 24
}

pub fn unpack(v: u64) -> Rule {
    Rule {
        month: (v & 0xff) as i64,
        week: (v >> 8 & 0xff) as i64,
        wday: (v >> 16 & 0xff) as i64,
        time: (v >> 24) as i64,
    }
}

/// [`zone`] of `st` (D888): the OS state runs its own `_tzset`.
pub fn zone_in(st: impl Runtime) -> Zone {
    let s = st.zone_slots();
    if !s.data.set.load(Ordering::Acquire) {
        tzset_in(st);
    }
    let rules = match s.data.kind.load(Ordering::Relaxed) {
        0 => Rules::None,
        1 => Rules::Us,
        _ => Rules::Os {
            start: unpack(s.data.rules[0].load(Ordering::Relaxed)),
            end: unpack(s.data.rules[1].load(Ordering::Relaxed)),
        },
    };
    Zone {
        timezone: i64::from(s.timezone.load(Ordering::Relaxed)),
        dstbias: i64::from(s.dstbias.load(Ordering::Relaxed)),
        daylight: s.daylight.load(Ordering::Relaxed) != 0,
        rules,
    }
}

pub fn store(st: impl Runtime, z: &Zone) {
    let s = st.zone_slots();
    s.timezone.store(z.timezone as i32, Ordering::Relaxed);
    s.daylight.store(i32::from(z.daylight), Ordering::Relaxed);
    s.dstbias.store(z.dstbias as i32, Ordering::Relaxed);
    let kind = match z.rules {
        Rules::None => 0,
        Rules::Us => 1,
        Rules::Os { start, end } => {
            s.data.rules[0].store(pack(&start), Ordering::Relaxed);
            s.data.rules[1].store(pack(&end), Ordering::Relaxed);
            2
        }
    };
    s.data.kind.store(kind, Ordering::Relaxed);
}

/// The operating system's zone into `st`'s copy, its names converted with
/// the ANSI code page.
pub fn from_os(st: impl Runtime) {
    let mut tzi = TimeZoneInformation::default();
    let at = GuestPtr::<TimeZoneInformation>::new(ptr::addr_of(&mut tzi));
    GetTimeZoneInformation(at.addr());
    store(st, &calendar::zone_from_tzi(&at.read()));
    let names = [field!(at, TimeZoneInformation.standard_name), field!(at, TimeZoneInformation.daylight_name)];
    for (i, src) in names.into_iter().enumerate() {
        let n = WideCharToMultiByte(0, 0, src.addr(), -1, name_addr(st, i), NAME_LEN as i32 - 1, 0, 0);
        GuestPtr::<u8>::new(name_addr(st, i)).add(if n > 0 { n as usize - 1 } else { 0 }).write(0);
    }
}

/// The bytes of a `TZ` as [`ZoneData::seen`] keeps them; all 0 for one that is
/// too long.
fn seen(tz: &[u8]) -> [u64; SEEN_WORDS] {
    let mut words = [0u64; SEEN_WORDS];
    if tz.len() < 8 * SEEN_WORDS {
        for (i, &c) in tz.iter().enumerate() {
            words[i / 8] |= u64::from(c) << (8 * (i % 8));
        }
    }
    words
}

/// `_tzset` of `st` (D888): `TZ` from `st`'s narrow environment table, or
/// else the operating system's zone. The OS state's ignores a `TZ` the
/// application's `_putenv` set and takes one `_o__putenv` set (r1
/// `tz-os-tzset-after-app-tz`, `tz-os-tzset-after-os-tz-cst`).
///
/// Native run 51923981536, `[zones]`, for both runtimes: with the `TZ` of the
/// last `_tzset` it does nothing, so what the program stored in `_daylight` and
/// `_dstbias` stays and counts. Another `TZ` sets `_timezone`, `_daylight` and
/// the names and leaves `_dstbias` alone. msvcrt's `_daylight` is then the first
/// character of the daylight name, 0 for none; ucrtbase's 1 or 0.
pub fn tzset_in<R: Runtime>(st: R) {
    let slots = st.zone_slots();
    slots.tzname[0].store(name_addr(st, 0), Ordering::Relaxed);
    slots.tzname[1].store(name_addr(st, 1), Ordering::Relaxed);
    let tz = st.getenv(c"TZ".as_ptr() as u64);
    let value = if tz == 0 { &[] } else { cstr(tz) };
    let words = seen(value);
    let last = &slots.data.seen;
    if words[0] != 0 && last.iter().zip(words).all(|(a, b)| a.load(Ordering::Relaxed) == b) {
        return;
    }
    match calendar::parse_tz(value, R::LEGACY) {
        Some((z, std, dst)) => {
            let bias = slots.dstbias.load(Ordering::Relaxed);
            store(st, &Zone { dstbias: i64::from(bias), ..z });
            if R::LEGACY {
                slots.daylight.store(value[dst.clone()].first().map_or(0, |&c| i32::from(c)), Ordering::Relaxed);
            }
            set_name(st, 0, &value[..std]);
            set_name(st, 1, &value[dst]);
        }
        None => from_os(st),
    }
    for (word, new) in last.iter().zip(words) {
        word.store(new, Ordering::Relaxed);
    }
    slots.data.set.store(true, Ordering::Release);
}

pub fn tzname_in(st: impl Runtime) -> u64 {
    let slots = st.zone_slots();
    if slots.tzname[0].load(Ordering::Relaxed) == 0 {
        // The documented PST8PDT defaults until `_tzset` runs.
        set_name(st, 0, b"PST");
        set_name(st, 1, b"PDT");
        slots.tzname[0].store(name_addr(st, 0), Ordering::Relaxed);
        slots.tzname[1].store(name_addr(st, 1), Ordering::Relaxed);
    }
    slots.tzname[0].addr()
}

/// A whole `struct tm` (36 bytes, no padding).
pub fn write_tm(dst: u64, tm: &Tm) {
    GuestPtr::<Tm>::new(dst).write(*tm);
}

pub fn read_tm(src: u64) -> Tm {
    GuestPtr::<Tm>::new(src).read()
}

/// The `_s` conversions: `EINVAL` for a NULL pointer (with the handler)
/// or a time outside the range (without), the fields then all -1
/// ("localtime_s", "gmtime_s", Microsoft Learn), in `st` (D154).
pub fn convert_s(st: impl Runtime, dst: u64, src: u64, t32: bool, f: impl FnOnce(i64) -> Option<Tm>) -> i32 {
    if dst == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if src == 0 {
        write_tm(dst, &Tm::INVALID);
        return invalid::fail_in(st, EINVAL);
    }
    match f(read_time(src, t32)) {
        Some(tm) => {
            write_tm(dst, &tm);
            0
        }
        None => {
            write_tm(dst, &Tm::INVALID);
            errno::set_in(st, EINVAL);
            EINVAL
        }
    }
}

/// The plain conversions: the thread's `tm`, or NULL with `EINVAL` (a NULL
/// or negative time is an invalid parameter; a time past year 3000 is not),
/// in `st` (D154): `st`'s own `tm` of the thread (D888, r1
/// `buffers-gmtime-*`) and its errors.
pub fn convert_in(st: impl Runtime, src: u64, t32: bool, f: impl FnOnce(i64) -> Option<Tm>) -> u64 {
    if src == 0 || read_time(src, t32) < 0 {
        return invalid::fail_in(st, 0);
    }
    match f(read_time(src, t32)) {
        Some(tm) => {
            write_tm(st.tm_buf(), &tm);
            st.tm_buf()
        }
        None => {
            errno::set_in(st, EINVAL);
            0
        }
    }
}

pub fn gmtime64_in(st: impl Runtime, src: u64) -> u64 {
    utc_in(st, src, false)
}

/// `_gmtime64` and `_gmtime32`. msvcrt converts a time shortly before 1970 too
/// (native run 52106714478 shows it for -1; that the limit is 12 hours, the
/// widest zone's, is inferred; D1418).
fn utc_in<R: Runtime>(st: R, src: u64, t32: bool) -> u64 {
    if R::LEGACY && src != 0 {
        let t = read_time(src, t32);
        if (-HALF_DAY..0).contains(&t) {
            write_tm(st.tm_buf(), &calendar::breakdown(t));
            return st.tm_buf();
        }
    }
    convert_in(st, src, t32, calendar::gmtime)
}

pub fn localtime64_in(st: impl Runtime, src: u64) -> u64 {
    let z = zone_in(st);
    convert_in(st, src, false, |t| calendar::localtime(t, &z))
}

pub fn localtime64_s_in(st: impl Runtime, dst: u64, src: u64) -> i32 {
    let z = zone_in(st);
    convert_s(st, dst, src, false, |t| calendar::localtime(t, &z))
}

/// `mktime` and `_mkgmtime`: the time, with the caller's `tm` normalized;
/// -1 with `EINVAL` outside the range (the `tm` is then unchanged), in
/// `st` (D154).
pub fn make(st: impl Runtime, tm: u64, max: i64, f: impl FnOnce(&Tm) -> Option<(i64, Tm)>) -> i64 {
    if tm == 0 {
        return invalid::fail_in(st, -1);
    }
    match f(&read_tm(tm)).filter(|&(t, _)| t <= max) {
        Some((t, n)) => {
            write_tm(tm, &n);
            t
        }
        None => {
            errno::set_in(st, EINVAL);
            -1
        }
    }
}

pub fn mktime64_in(st: impl Runtime, tm: u64) -> i64 {
    let z = zone_in(st);
    make(st, tm, MAX_TIME64, |t| calendar::mktime(t, &z))
}

pub fn difftime64_in(st: impl Runtime, end: i64, start: i64) -> f64 {
    if end < 0 || start < 0 {
        return invalid::fail_in(st, 0.0);
    }
    (end - start) as f64
}

pub fn gmtime32_in(st: impl Runtime, src: u64) -> u64 {
    utc_in(st, src, true)
}

pub fn gmtime32_s_in(st: impl Runtime, dst: u64, src: u64) -> i32 {
    convert_s(st, dst, src, true, calendar::gmtime)
}

pub fn localtime32_in(st: impl Runtime, src: u64) -> u64 {
    let z = zone_in(st);
    convert_in(st, src, true, |t| calendar::localtime(t, &z))
}

pub fn localtime32_s_in(st: impl Runtime, dst: u64, src: u64) -> i32 {
    let z = zone_in(st);
    convert_s(st, dst, src, true, |t| calendar::localtime(t, &z))
}

/// msvcrt's goes past [`MAX_TIME32`] (native run 52106714478 shows one second; that
/// it goes to the type's end is inferred; D1418).
pub fn mktime32_in<R: Runtime>(st: R, tm: u64) -> i32 {
    let z = zone_in(st);
    let max = if R::LEGACY { i64::from(i32::MAX) } else { MAX_TIME32 };
    make(st, tm, max, |t| calendar::mktime(t, &z)) as i32
}

pub fn mkgmtime32_in(st: impl Runtime, tm: u64) -> i32 {
    make(st, tm, MAX_TIME32, calendar::mkgmtime) as i32
}

pub fn difftime32_in(st: impl Runtime, end: i32, start: i32) -> f64 {
    difftime64_in(st, i64::from(end), i64::from(start))
}

/// The local `tm` of the time at `src` in `st`'s zone, or `None` past the
/// width's last time (D893: 23:59:59 January 18, 2038, or December 31,
/// 3000, UTC; Learn "ctime, ...").
pub fn ctime_tm(st: impl Runtime, src: u64, t32: bool) -> Option<Tm> {
    let t = read_time(src, t32);
    if t > if t32 { MAX_TIME32 } else { MAX_TIME64 } {
        return None;
    }
    calendar::localtime(t, &zone_in(st))
}

/// `_ctime64_s`, `_ctime32_s` and their wide forms (D893), Learn's error
/// table: a NULL buffer or a size of 0 is `EINVAL` with the buffer
/// untouched; a size below 26, a NULL or a negative time `EINVAL` with an
/// empty string; all through the invalid-parameter handler. A time past
/// the width's range is `EINVAL` with an empty string and no handler
/// (inferred, as `_localtime64_s`).
pub fn ctime_s_at(st: impl Runtime, out: u64, n: u64, src: u64, t32: bool, wide: bool) -> i32 {
    if out == 0 || n == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if n < 26 || src == 0 || read_time(src, t32) < 0 {
        put_text(out, b"\0", wide);
        return invalid::fail_in(st, EINVAL);
    }
    let Some(mut tm) = ctime_tm(st, src, t32) else {
        put_text(out, b"\0", wide);
        errno::set_in(st, EINVAL);
        return EINVAL;
    };
    asctime_buffer(st, out, n, ptr::addr_of(&mut tm), wide)
}

pub fn ctime64_s_in(st: impl Runtime, out: u64, n: u64, src: u64) -> i32 {
    ctime_s_at(st, out, n, src, false, false)
}

pub fn ctime32_s_in(st: impl Runtime, out: u64, n: u64, src: u64) -> i32 {
    ctime_s_at(st, out, n, src, true, false)
}

pub fn wctime64_s_in(st: impl Runtime, out: u64, n: u64, src: u64) -> i32 {
    ctime_s_at(st, out, n, src, false, true)
}

pub fn wctime32_s_in(st: impl Runtime, out: u64, n: u64, src: u64) -> i32 {
    ctime_s_at(st, out, n, src, true, true)
}

/// `_wctime64` and `_wctime32` (D893): `_wasctime(_localtime64(t))`, as
/// `_ctime64` is, so they share the state's thread `tm` and `_wasctime`
/// buffer. A NULL or negative time is an invalid parameter (NULL,
/// `EINVAL`); past the width's range NULL with `EINVAL`, no handler.
pub fn wctime_at(st: impl Runtime, src: u64, t32: bool) -> u64 {
    if src == 0 || read_time(src, t32) < 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(tm) = ctime_tm(st, src, t32) else {
        errno::set_in(st, EINVAL);
        return 0;
    };
    write_tm(st.tm_buf(), &tm);
    wasctime_in(st, st.tm_buf())
}

pub fn wctime64_in(st: impl Runtime, src: u64) -> u64 {
    wctime_at(st, src, false)
}

pub fn wctime32_in(st: impl Runtime, src: u64) -> u64 {
    wctime_at(st, src, true)
}

/// ucrtbase's `_Gettnames` block: 43 narrow string pointers, a word holding 1, 43
/// wide string pointers and a pointer to the wide locale name, then the
/// strings (D897, r3 `timenames-*-gettnames-p-*`).
pub const TNAMES_WORDS: u64 = 88;

/// The word after the narrow pointers: 1 in every block r3 shows (its
/// meaning is not observed).
pub const TNAMES_ONE: u64 = 43;

/// The wide locale name every block carries, "C" included (r3
/// `timenames-C-gettnames-p-696 1494 w en-US`).
pub const TNAMES_LOCALE: &[u8] = b"en-US";

/// msvcrt's `_Gettnames` block, then the narrow strings (native run
/// 51923981536, `[tnames]`; the names of the three numbers are inferred).
#[repr(C)]
struct LegacyNames {
    narrow: [Ptr; 43],
    /// The language of the names, 0x409 for "C" too.
    language: u32,
    /// `CAL_GREGORIAN`.
    calendar: u32,
    /// 1 in the run's blocks.
    users: u32,
    /// Into the runtime's own tables, not the block.
    wide: [Ptr; 43],
}
const _: () = assert!(size_of::<LegacyNames>() == if PTR_BYTES == 8 { 0x2c0 } else { 0x164 });

/// The texts msvcrt's wide pointers point to.
static WIDE_C: [u16; calendar::names_units(TimeLocale::C)] = calendar::wide_names(TimeLocale::C);
static WIDE_ENGLISH_US: [u16; calendar::names_units(TimeLocale::EnglishUs)] =
    calendar::wide_names(TimeLocale::EnglishUs);

/// `s` and its NUL at `at`; the address after it.
fn put_name(at: u64, s: &[u8]) -> u64 {
    ptr::write_bytes(GuestPtr::new(at), s);
    let end = at + s.len() as u64;
    ptr::write_u8(end, 0);
    end + 1
}

/// The `_Gettnames` block of `st`'s `LC_TIME` locale, in a block `malloc`
/// gives in `st` (freed with `free`, as the MSVC STL does): the layout r3
/// shows, its size exactly its end (r3 `-gettnames-size 1506` for "C",
/// 1508 for en-US); msvcrt's is [`LegacyNames`]. 0 when it cannot be allocated.
pub fn gettnames_in<R: Runtime>(st: R) -> u64 {
    let locale = st.time_locale(0);
    if R::LEGACY {
        return legacy_gettnames(st, locale);
    }
    let names = calendar::time_names(locale);
    let head = TNAMES_WORDS * PTR_BYTES;
    let units = calendar::names_units(locale) as u64;
    let wide_at = (head + units).next_multiple_of(2);
    let b = st.alloc(wide_at + 2 * (units + TNAMES_LOCALE.len() as u64 + 1), false);
    if b == 0 {
        return 0;
    }
    let mut at = b + head;
    for (i, n) in names.iter().enumerate() {
        ptr::write_ptr(b + PTR_BYTES * i as u64, at);
        at = put_name(at, n.as_bytes());
    }
    ptr::write_ptr(b + PTR_BYTES * TNAMES_ONE, 1);
    let mut at = b + wide_at;
    for (i, n) in names.iter().map(|n| n.as_bytes()).chain([TNAMES_LOCALE]).enumerate() {
        ptr::write_ptr(b + PTR_BYTES * (TNAMES_ONE + 1 + i as u64), at);
        for &c in n {
            ptr::write_u16(at, u16::from(c));
            at += 2;
        }
        ptr::write_u16(at, 0);
        at += 2;
    }
    b
}

/// msvcrt's block: the narrow texts in [`calendar::paired`]'s order, the last
/// ending it.
fn legacy_gettnames(st: impl Runtime, locale: TimeLocale) -> u64 {
    let names = calendar::time_names(locale);
    let head = size_of::<LegacyNames>() as u64;
    let b = st.alloc(head + calendar::names_units(locale) as u64, false);
    if b == 0 {
        return 0;
    }
    let mut at = b + head;
    for i in (0..names.len()).map(calendar::paired) {
        ptr::write_ptr(b + PTR_BYTES * i as u64, at);
        at = put_name(at, names[i].as_bytes());
    }
    let block = GuestPtr::<LegacyNames>::new(b);
    field!(block, LegacyNames.language).write(0x409);
    field!(block, LegacyNames.calendar).write(1);
    field!(block, LegacyNames.users).write(1);
    let wide = match locale {
        TimeLocale::C => WIDE_C.as_ptr(),
        TimeLocale::EnglishUs => WIDE_ENGLISH_US.as_ptr(),
    };
    let mut at = wide as u64;
    for (i, n) in names.iter().enumerate() {
        ptr::write_ptr(b + offset_of!(LegacyNames, wide) as u64 + PTR_BYTES * i as u64, at);
        at += 2 * (n.len() as u64 + 1);
    }
    b
}

/// `_Getdays` (`months` false) or `_Getmonths` in `st`'s `LC_TIME` locale:
/// the names text ([`calendar::names_text`]) in a block `malloc` gives in
/// `st`, narrow or `wide`; 0 when it cannot be allocated. Every `LC_TIME`
/// locale of minwine names days and months in English, as "C" and en-US
/// do on Windows (r3 `timenames-C-getdays`, `-en-US-getdays`).
pub fn names_in(st: impl Runtime, months: bool, wide: bool) -> u64 {
    let mut text = [0u8; 256];
    let n = calendar::names_text(months, &mut text) as u64;
    let unit = if wide { 2 } else { 1 };
    let b = st.alloc(unit * (n + 1), false);
    if b == 0 {
        return 0;
    }
    put_text(b, &text[..=n as usize], wide);
    b
}

pub fn getdays_in(st: impl Runtime) -> u64 {
    names_in(st, false, false)
}

pub fn getmonths_in(st: impl Runtime) -> u64 {
    names_in(st, true, false)
}

pub fn w_getdays_in(st: impl Runtime) -> u64 {
    names_in(st, false, true)
}

pub fn w_getmonths_in(st: impl Runtime) -> u64 {
    names_in(st, true, true)
}

/// The narrow names and pictures of the `_Gettnames` block at `tnames`, which
/// are first in both runtimes' layouts, or `None` for NULL: then the calling
/// state's locale (r3 `timenames-*-strftime-null`, `-block-*`). `_Wcsftime`
/// reads the narrow ones too.
fn block_names(tnames: u64) -> Option<calendar::Names<'static>> {
    let name = |i: usize| match ptr::read_ptr(tnames + PTR_BYTES * i as u64) {
        0 => &[],
        at => cstr(at),
    };
    (tnames != 0).then(|| core::array::from_fn(name))
}

pub fn strftime_names_in(st: impl Runtime, buf: u64, size: u64, format: u64, tm: u64, tnames: u64) -> u64 {
    ftime_tl(st, buf, size, format, tm, st.time_locale(0), block_names(tnames).as_ref())
}

pub fn wcsftime_names_in(st: impl Runtime, buf: u64, size: u64, format: u64, tm: u64, tnames: u64) -> u64 {
    wcsftime_tl(st, buf, size, format, tm, st.time_locale(0), block_names(tnames).as_ref())
}

/// `asctime`'s text into `out`, a failure reported in `st` (D154). The older
/// runtime writes the day with a leading zero, not a blank (Learn, "asctime",
/// Visual Studio 2012 and today).
pub fn asctime_buffer<R: Runtime>(st: R, out: u64, cap: u64, src: u64, wide: bool) -> i32 {
    if out != 0 && cap != 0 {
        if wide {
            ptr::write_u16(out, 0);
        } else {
            ptr::write_u8(out, 0);
        }
    }
    if out == 0 || cap < 26 || src == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let Some(mut text) = calendar::asctime(&read_tm(src), R::LEGACY) else {
        return invalid::fail_in(st, EINVAL);
    };
    if R::LEGACY_DATES && text[8] == b' ' {
        text[8] = b'0';
    }
    for (i, &c) in text.iter().enumerate() {
        if wide {
            GuestPtr::<u16>::new(out).add(i).write(c as u16);
        } else {
            GuestPtr::<u8>::new(out).add(i).write(c);
        }
    }
    0
}

pub fn asctime_s_in(st: impl Runtime, out: u64, cap: u64, src: u64) -> i32 {
    asctime_buffer(st, out, cap, src, false)
}

pub fn wasctime_s_in(st: impl Runtime, out: u64, cap: u64, src: u64) -> i32 {
    asctime_buffer(st, out, cap, src, true)
}

pub fn asctime_in(st: impl Runtime, src: u64) -> u64 {
    let out = st.asctime_buf();
    if asctime_buffer(st, out, 26, src, false) != 0 { 0 } else { out }
}

pub fn wasctime_in(st: impl Runtime, src: u64) -> u64 {
    let out = st.wasctime_buf();
    if asctime_buffer(st, out, 26, src, true) != 0 { 0 } else { out }
}

/// `_mkgmtime64`: no time zone is read.
pub fn mkgmtime64_in(st: impl Runtime, tm: u64) -> i64 {
    make(st, tm, MAX_TIME64, calendar::mkgmtime)
}

/// `_ctime64` (D796), Learn "ctime, ...": `asctime(_localtime64(sourceTime))`,
/// so it shares the thread's `tm` with `gmtime` and `localtime` and its text
/// buffer with `asctime`. A NULL or negative time is an invalid parameter
/// (NULL, `EINVAL`); a time past 23:59:59 December 31, 3000 UTC is NULL with
/// `EINVAL` without the handler, as `_localtime64` reports it.
pub fn ctime64_in(st: impl Runtime, src: u64) -> u64 {
    match localtime64_in(st, src) {
        0 => 0,
        tm => asctime_in(st, tm),
    }
}

/// `_ctime32` (D1030): as [`ctime64_in`] for a `__time32_t`; past 23:59:59
/// January 18, 2038 UTC NULL with `EINVAL`, no handler (Learn "ctime, ...", as
/// `_wctime32`, D893).
pub fn ctime32_in(st: impl Runtime, src: u64) -> u64 {
    if src == 0 || read_time(src, true) < 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(tm) = ctime_tm(st, src, true) else {
        errno::set_in(st, EINVAL);
        return 0;
    };
    write_tm(st.tm_buf(), &tm);
    asctime_in(st, st.tm_buf())
}
