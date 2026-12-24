//! Time (D177, D178): the UTC clock through kernelbase, and calendar time
//! over `crt::calendar`.
//!
//! `_tzset` reads `TZ` from the CRT's environment, or else the operating
//! system's zone (`GetTimeZoneInformation`), into `_timezone`,
//! `_daylight`, `_dstbias` and `_tzname`, as Microsoft documents
//! ("_tzset"). `localtime` and `mktime` run it once if the program did
//! not. `gmtime`, `localtime` and `mktime` share one `tm` per thread.
//! `strftime` formats in the current `LC_TIME` locale (D107).

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use guest_common::ptr::PTR_BYTES;
use guest_common::sync::AtomicPointer;
use nt_types::Ptr;

use crt::calendar::{self, Context, FtimeError, Rule, Rules, TimeLocale, Tm, Zone};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::TimeZoneInformation;

use crate::errno::{self, EINVAL, ERANGE, State};
use crate::imports::{GetTimeZoneInformation, WideCharToMultiByte};
use crate::invalid;

#[unsafe(no_mangle)]
pub extern "C" fn _time64(out: Ptr) -> i64 {
    let out = nt_types::wide(out);
    let mut ticks = 0u64;
    crate::imports::GetSystemTimeAsFileTime(&mut ticks as *mut u64 as u64);
    let seconds = crt::time::filetime_to_time64(ticks).unwrap_or(-1);
    if out != 0 {
        ptr::write_u64(out, seconds as u64);
    }
    seconds
}

/// `__time32_t _time32(__time32_t *destTime)` (Hogwarts Legacy, D1030):
/// [`_time64`] as `__time32_t`, -1 past 2038 (D892's rule, inferred), into
/// `destTime` too when it is not NULL.
#[unsafe(no_mangle)]
pub extern "C" fn _time32(out: Ptr) -> i32 {
    let out = nt_types::wide(out);
    let seconds = time32(_time64(0));
    if out != 0 {
        ptr::write_u32(out, seconds as u32);
    }
    seconds
}

/// The latest time the `__time32_t` functions represent, 23:59:59 January
/// 18, 2038, UTC (Learn "ctime, ...", "mktime, ...", "_mkgmtime, ...",
/// "_futime, ...": D893).
pub(crate) const MAX_TIME32: i64 = 2_147_471_999;
/// The latest `__time64_t`, 23:59:59 December 31, 3000, UTC.
const MAX_TIME64: i64 = 32_535_215_999;

/// A `time_t` as `__time32_t`: -1 when it does not fit (D892's rule,
/// inferred: the "no time" value).
pub(crate) fn time32(t: i64) -> i32 {
    i32::try_from(t).unwrap_or(-1)
}

/// The time at `src`: a `__time32_t` (`t32`) or a `__time64_t`.
fn read_time(src: u64, t32: bool) -> i64 {
    if t32 { i64::from(ptr::read_u32(src) as i32) } else { ptr::read_u64(src) as i64 }
}

/// What `_ftime*` reports, in `st`: the UTC time, its milliseconds, the
/// state's `_timezone` in minutes and whether daylight time is in effect
/// now, after the state's `_tzset` if nobody ran it (D892).
fn ftime_now(st: State) -> (i64, u16, i16, i16) {
    let z = zone_in(st);
    let mut ticks = 0u64;
    crate::imports::GetSystemTimeAsFileTime(&mut ticks as *mut u64 as u64);
    let time = crt::time::filetime_to_time64(ticks).unwrap_or(-1);
    let dst = calendar::localtime(time, &z).is_some_and(|tm| tm.isdst > 0);
    (time, (ticks / 10_000 % 1000) as u16, (z.timezone / 60) as i16, i16::from(dst))
}

fn ftime64_in(st: State, out: u64) {
    if out == 0 {
        return invalid::fail_in(st, ());
    }
    let (time, millitm, timezone, dstflag) = ftime_now(st);
    GuestPtr::<crt::abi::Timeb64>::new(out).write(crt::abi::Timeb64 { time, millitm, timezone, dstflag, _pad0: 0 });
}

/// `_ftime32` (D893): `_ftime64` into a `__timeb32`; a time past 2038 is
/// -1 (inferred, D892's rule).
fn ftime32_in(st: State, out: u64) {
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

twin! {
    /// `void _ftime32(struct __timeb32 *timeptr)`: see [`ftime32_in`]; the
    /// twin reads the OS state's zone (D888).
    _ftime32, _o__ftime32 => ftime32_in(out: Ptr)
}

/// `_ftime64_s` and `_ftime32_s` (D893, Learn "_ftime_s, ..."): the plain
/// function, then 0; NULL is an invalid parameter returning `EINVAL`.
fn ftime64_s_in(st: State, out: u64) -> i32 {
    if out == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ftime64_in(st, out);
    0
}

fn ftime32_s_in(st: State, out: u64) -> i32 {
    if out == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ftime32_in(st, out);
    0
}

twin! {
    /// `errno_t _ftime64_s(struct __timeb64 *timeptr)`: see [`ftime64_s_in`].
    _ftime64_s, _o__ftime64_s => ftime64_s_in(out: Ptr) -> i32
}

twin! {
    /// `errno_t _ftime32_s(struct __timeb32 *timeptr)`: see [`ftime64_s_in`].
    _ftime32_s, _o__ftime32_s => ftime32_s_in(out: Ptr) -> i32
}

/// `TIME_UTC`, the one base `timespec_get` supports.
const TIME_UTC: i32 = 1;

/// The UTC time in seconds and nanoseconds.
fn timespec_now() -> (i64, i32) {
    let mut ticks = 0u64;
    crate::imports::GetSystemTimeAsFileTime(&mut ticks as *mut u64 as u64);
    (crt::time::filetime_to_time64(ticks).unwrap_or(-1), (ticks % 10_000_000 * 100) as i32)
}

/// `_timespec64_get` and `_timespec32_get` (D893, Learn "timespec_get,
/// ..."): `base` when it is `TIME_UTC` and the time is stored, else 0. A
/// NULL `ts` is an invalid parameter (inferred: Learn names no error); a
/// time past 2038 is 0 for the 32-bit form (inferred).
fn timespec_get_in(st: State, ts: u64, base: i32, t32: bool) -> i32 {
    if ts == 0 {
        return invalid::fail_in(st, 0);
    }
    if base != TIME_UTC {
        return 0;
    }
    let (sec, nsec) = timespec_now();
    if t32 {
        let Ok(sec) = i32::try_from(sec) else { return 0 };
        GuestPtr::<crt::abi::Timespec32>::new(ts).write(crt::abi::Timespec32 { sec, nsec });
    } else {
        GuestPtr::<crt::abi::Timespec64>::new(ts).write(crt::abi::Timespec64 { sec, nsec, _pad0: 0 });
    }
    base
}

fn timespec64_get_in(st: State, ts: u64, base: i32) -> i32 {
    timespec_get_in(st, ts, base, false)
}

fn timespec32_get_in(st: State, ts: u64, base: i32) -> i32 {
    timespec_get_in(st, ts, base, true)
}

twin! {
    /// `int _timespec64_get(struct _timespec64 *ts, int base)`: see
    /// [`timespec_get_in`].
    _timespec64_get, _o__timespec64_get => timespec64_get_in(ts: Ptr, base: i32) -> i32
}

twin! {
    /// `int _timespec32_get(struct _timespec32 *ts, int base)`: see
    /// [`timespec_get_in`].
    _timespec32_get, _o__timespec32_get => timespec32_get_in(ts: Ptr, base: i32) -> i32
}

/// The local time as `GetLocalTime` gives it: the `tm` (its day of the
/// year from the date; `tm_isdst` 1 when the operating system's zone is in
/// daylight time) and the milliseconds.
fn local_now() -> (Tm, u32) {
    let mut s = nt_types::abi::SystemTime::default();
    crate::imports::GetLocalTime(ptr::addr_of(&mut s));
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
fn getsystime_in(st: State, tp: u64) -> u32 {
    if tp == 0 {
        return invalid::fail_in(st, 0);
    }
    let (tm, ms) = local_now();
    write_tm(tp, &tm);
    ms
}

twin! {
    /// `unsigned _getsystime(struct tm *tp)`: see [`getsystime_in`].
    _getsystime, _o__getsystime => getsystime_in(tp: Ptr) -> u32
}

/// `unsigned _setsystime(struct tm *tp, unsigned ms)` (D893; no Learn page,
/// inferred): `SetLocalTime` of the fields, 0 on success, else the
/// operating system's error, also recorded in `_doserrno` and `errno`. It
/// goes through kernelbase's `SetLocalTime`, which minwine refuses with
/// `ERROR_PRIVILEGE_NOT_HELD` (the host clock is never the guest's). NULL,
/// or fields no `SYSTEMTIME` holds, is an invalid parameter (inferred).
fn setsystime_in(st: State, tp: u64, ms: u32) -> u32 {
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
    if crate::imports::SetLocalTime(ptr::addr_of(&mut s)) != 0 {
        return 0;
    }
    let e = crate::imports::GetLastError();
    crate::lowio::set_os_error_in(st, e);
    e
}

twin! {
    /// `unsigned _setsystime(struct tm *tp, unsigned ms)`: see
    /// [`setsystime_in`].
    _setsystime, _o__setsystime => setsystime_in(tp: Ptr, ms: u32) -> u32
}

/// `MM/DD/YY` (`time` false) or `HH:MM:SS` of the operating system's local
/// time, with its terminator (Learn "_strdate, ...", "_strtime, ...").
fn date_or_time(time: bool) -> [u8; 9] {
    let (tm, _) = local_now();
    let parts = if time { [tm.hour, tm.min, tm.sec] } else { [tm.mon + 1, tm.mday, tm.year % 100] };
    let sep = if time { b':' } else { b'/' };
    let mut b = [0u8; 9];
    for (i, v) in parts.into_iter().enumerate() {
        b[3 * i] = b'0' + (v / 10) as u8;
        b[3 * i + 1] = b'0' + (v % 10) as u8;
        if i < 2 {
            b[3 * i + 2] = sep;
        }
    }
    b
}

/// Store `text` (with its terminator) at `out` as bytes or UTF-16 units.
fn put_text(out: u64, text: &[u8], wide: bool) {
    for (i, &c) in text.iter().enumerate() {
        if wide {
            GuestPtr::<u16>::new(out).add(i).write(u16::from(c));
        } else {
            GuestPtr::<u8>::new(out).add(i).write(c);
        }
    }
}

/// `_strdate`, `_strtime` and their wide forms (D893): the text into
/// `out`, which must hold 9 characters; NULL is an invalid parameter
/// returning NULL (Learn).
fn strdate_at(st: State, out: u64, time: bool, wide: bool) -> u64 {
    if out == 0 {
        return invalid::fail_in(st, 0);
    }
    put_text(out, &date_or_time(time), wide);
    out
}

/// The `_s` forms (D893, Learn's error tables): NULL or size 0 is
/// `EINVAL` with the buffer untouched; a size below 9 `EINVAL` with an
/// empty string; all through the invalid-parameter handler.
fn strdate_s_at(st: State, out: u64, size: u64, time: bool, wide: bool) -> i32 {
    if out == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if size < 9 {
        put_text(out, b"\0", wide);
        return invalid::fail_in(st, EINVAL);
    }
    put_text(out, &date_or_time(time), wide);
    0
}

fn strdate_in(st: State, out: u64) -> u64 {
    strdate_at(st, out, false, false)
}
fn wstrdate_in(st: State, out: u64) -> u64 {
    strdate_at(st, out, false, true)
}
fn strtime_in(st: State, out: u64) -> u64 {
    strdate_at(st, out, true, false)
}
fn wstrtime_in(st: State, out: u64) -> u64 {
    strdate_at(st, out, true, true)
}
fn strdate_s_in(st: State, out: u64, size: u64) -> i32 {
    strdate_s_at(st, out, size, false, false)
}
fn wstrdate_s_in(st: State, out: u64, size: u64) -> i32 {
    strdate_s_at(st, out, size, false, true)
}
fn strtime_s_in(st: State, out: u64, size: u64) -> i32 {
    strdate_s_at(st, out, size, true, false)
}
fn wstrtime_s_in(st: State, out: u64, size: u64) -> i32 {
    strdate_s_at(st, out, size, true, true)
}

twin! {
    /// `char *_strdate(char *datestr)`: see [`strdate_at`].
    _strdate, _o__strdate => strdate_in(out: Ptr) -> u64
}
twin! {
    /// `wchar_t *_wstrdate(wchar_t *datestr)`
    _wstrdate, _o__wstrdate => wstrdate_in(out: Ptr) -> u64
}
twin! {
    /// `char *_strtime(char *timestr)`
    _strtime, _o__strtime => strtime_in(out: Ptr) -> u64
}
twin! {
    /// `wchar_t *_wstrtime(wchar_t *timestr)`
    _wstrtime, _o__wstrtime => wstrtime_in(out: Ptr) -> u64
}
twin! {
    /// `errno_t _strdate_s(char *buffer, size_t size)`: see [`strdate_s_at`].
    _strdate_s, _o__strdate_s => strdate_s_in(out: Ptr, size: Ptr) -> i32
}
twin! {
    /// `errno_t _wstrdate_s(wchar_t *buffer, size_t size)`
    _wstrdate_s, _o__wstrdate_s => wstrdate_s_in(out: Ptr, size: Ptr) -> i32
}
twin! {
    /// `errno_t _strtime_s(char *buffer, size_t size)`
    _strtime_s, _o__strtime_s => strtime_s_in(out: Ptr, size: Ptr) -> i32
}
twin! {
    /// `errno_t _wstrtime_s(wchar_t *buffer, size_t size)`
    _wstrtime_s, _o__wstrtime_s => wstrtime_s_in(out: Ptr, size: Ptr) -> i32
}

twin! {
    /// `void _ftime64(struct __timeb64 *timeptr)` (D892): the UTC time, its
    /// milliseconds, the state's `_timezone` in minutes and whether daylight
    /// time is in effect now, after the state's `_tzset` if nobody ran it
    /// (Learn "_ftime, _ftime32, _ftime64"); NULL is an invalid parameter
    /// with `EINVAL`. The twin reads the OS state's zone (D888).
    _ftime64, _o__ftime64 => ftime64_in(out: Ptr)
}

// ------------------------------------------------------------- zone

// Each CRT state has its own zone, indexed by [`State::index`] (D888, r1
// `tz-*`): both start from the same values, the application's `_tzset`
// leaves the OS copy alone, and the OS `_tzset` reads `TZ` from the OS
// state's environment table.

/// `_timezone`, `_daylight` and `_dstbias`, as the C objects (`long`,
/// `int`, `long`), of each state. Before `_tzset` they hold the documented
/// PST8PDT defaults (r1 `tz-app-initial`, `tz-os-initial`: equal).
static TIMEZONE: [AtomicI32; 2] = [const { AtomicI32::new(28_800) }; 2];
static DAYLIGHT: [AtomicI32; 2] = [const { AtomicI32::new(1) }; 2];
static DSTBIAS: [AtomicI32; 2] = [const { AtomicI32::new(-3600) }; 2];
/// The zone's daylight rules, for `localtime` and `mktime`.
static RULES: [[AtomicU64; 2]; 2] = [const { [const { AtomicU64::new(0) }; 2] }; 2];
static RULE_KIND: [AtomicI32; 2] = [const { AtomicI32::new(1) }; 2];
/// `_tzname`: two pointers to 64-byte names.
static NAMES: [[[AtomicU64; 8]; 2]; 2] = [const { [const { [const { AtomicU64::new(0) }; 8] }; 2] }; 2];
static TZNAME: [[AtomicPointer; 2]; 2] = [const { [const { AtomicPointer::new(0) }; 2] }; 2];
static SET: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

const NAME_LEN: u64 = 64;

fn name_addr(st: State, i: usize) -> u64 {
    NAMES[st.index()][i].as_ptr() as u64
}

fn set_name(st: State, i: usize, s: &[u8]) {
    let n = s.len().min(NAME_LEN as usize - 1);
    ptr::copy(name_addr(st, i), s.as_ptr() as u64, n as u64);
    GuestPtr::<u8>::new(name_addr(st, i)).add(n).write(0);
}

fn pack(r: &Rule) -> u64 {
    (r.month as u64) | (r.week as u64) << 8 | (r.wday as u64) << 16 | (r.time as u64) << 24
}

fn unpack(v: u64) -> Rule {
    Rule {
        month: (v & 0xff) as i64,
        week: (v >> 8 & 0xff) as i64,
        wday: (v >> 16 & 0xff) as i64,
        time: (v >> 24) as i64,
    }
}

/// The application's zone `_tzset` derived, running it first if nobody did.
pub fn zone() -> Zone {
    zone_in(State::App)
}

/// [`zone`] of `st` (D888): the OS state runs its own `_tzset`.
fn zone_in(st: State) -> Zone {
    let i = st.index();
    if !SET[i].load(Ordering::Acquire) {
        tzset_in(st);
    }
    let rules = match RULE_KIND[i].load(Ordering::Relaxed) {
        0 => Rules::None,
        1 => Rules::Us,
        _ => Rules::Os {
            start: unpack(RULES[i][0].load(Ordering::Relaxed)),
            end: unpack(RULES[i][1].load(Ordering::Relaxed)),
        },
    };
    Zone {
        timezone: i64::from(TIMEZONE[i].load(Ordering::Relaxed)),
        dstbias: i64::from(DSTBIAS[i].load(Ordering::Relaxed)),
        daylight: DAYLIGHT[i].load(Ordering::Relaxed) != 0,
        rules,
    }
}

fn store(st: State, z: &Zone) {
    let i = st.index();
    TIMEZONE[i].store(z.timezone as i32, Ordering::Relaxed);
    DAYLIGHT[i].store(i32::from(z.daylight), Ordering::Relaxed);
    DSTBIAS[i].store(z.dstbias as i32, Ordering::Relaxed);
    let kind = match z.rules {
        Rules::None => 0,
        Rules::Us => 1,
        Rules::Os { start, end } => {
            RULES[i][0].store(pack(&start), Ordering::Relaxed);
            RULES[i][1].store(pack(&end), Ordering::Relaxed);
            2
        }
    };
    RULE_KIND[i].store(kind, Ordering::Relaxed);
}

/// The operating system's zone into `st`'s copy, its names converted with
/// the ANSI code page.
fn from_os(st: State) {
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

/// `_tzset` of `st` (D888): `TZ` from `st`'s narrow environment table, or
/// else the operating system's zone. The OS state's ignores a `TZ` the
/// application's `_putenv` set and takes one `_o__putenv` set (r1
/// `tz-os-tzset-after-app-tz`, `tz-os-tzset-after-os-tz-cst`).
fn tzset_in(st: State) {
    let i = st.index();
    TZNAME[i][0].store(name_addr(st, 0), Ordering::Relaxed);
    TZNAME[i][1].store(name_addr(st, 1), Ordering::Relaxed);
    let tz = crate::startup::getenv_in(st, c"TZ".as_ptr() as u64);
    let parsed = if tz == 0 { None } else { calendar::parse_tz(crate::ptr::cstr(tz)) };
    match parsed {
        Some((z, std, dst)) => {
            let s = crate::ptr::cstr(tz);
            store(st, &z);
            set_name(st, 0, &s[..std]);
            set_name(st, 1, &s[dst]);
        }
        None => from_os(st),
    }
    SET[i].store(true, Ordering::Release);
}

twin! {
    /// `void _tzset(void)`: the state's own zone; neither reaches the other
    /// (D888, r1 `tz-os-unchanged-after-app-tzset`,
    /// `tz-app-tzset-after-os-tz-cst`).
    _tzset, _o__tzset => tzset_in()
}

fn timezone_in(st: State) -> u64 {
    TIMEZONE[st.index()].as_ptr() as u64
}

fn daylight_in(st: State) -> u64 {
    DAYLIGHT[st.index()].as_ptr() as u64
}

fn dstbias_in(st: State) -> u64 {
    DSTBIAS[st.index()].as_ptr() as u64
}

twin! {
    /// `long *__timezone(void)`: the state's own `_timezone` (D888).
    __timezone, _o___timezone => timezone_in() -> u64
}

twin! {
    /// `int *__daylight(void)`: the state's own `_daylight` (D888).
    __daylight, _o___daylight => daylight_in() -> u64
}

twin! {
    /// `long *__dstbias(void)`: the state's own `_dstbias` (D888).
    __dstbias, _o___dstbias => dstbias_in() -> u64
}

fn tzname_in(st: State) -> u64 {
    let i = st.index();
    if TZNAME[i][0].load(Ordering::Relaxed) == 0 {
        // The documented PST8PDT defaults until `_tzset` runs.
        set_name(st, 0, b"PST");
        set_name(st, 1, b"PDT");
        TZNAME[i][0].store(name_addr(st, 0), Ordering::Relaxed);
        TZNAME[i][1].store(name_addr(st, 1), Ordering::Relaxed);
    }
    TZNAME[i][0].addr()
}

twin! {
    /// `char **__tzname(void)`: the state's own `_tzname` (D888).
    __tzname, _o___tzname => tzname_in() -> u64
}

fn get_out(st: State, out: u64, v: i32) -> i32 {
    if out == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    ptr::write_u32(out, v as u32);
    0
}

fn get_timezone_in(st: State, out: u64) -> i32 {
    get_out(st, out, TIMEZONE[st.index()].load(Ordering::Relaxed))
}

fn get_daylight_in(st: State, out: u64) -> i32 {
    get_out(st, out, DAYLIGHT[st.index()].load(Ordering::Relaxed))
}

fn get_dstbias_in(st: State, out: u64) -> i32 {
    get_out(st, out, DSTBIAS[st.index()].load(Ordering::Relaxed))
}

twin! {
    /// `errno_t _get_timezone(long *seconds)`: the state's own (D888, r1
    /// `tz-o-get-timezone-matches`).
    _get_timezone, _o__get_timezone => get_timezone_in(out: Ptr) -> i32
}

twin! {
    /// `errno_t _get_daylight(int *hours)`: the state's own (D888).
    _get_daylight, _o__get_daylight => get_daylight_in(out: Ptr) -> i32
}

twin! {
    /// `errno_t _get_dstbias(long *seconds)`: the state's own (D888).
    _get_dstbias, _o__get_dstbias => get_dstbias_in(out: Ptr) -> i32
}

/// `_get_tzname` of `st`: the size the name needs with its terminator, and
/// the name when a buffer is given; errors in `st` (D154).
fn get_tzname_in(st: State, ret: u64, buf: u64, size: u64, index: i32) -> i32 {
    if ret == 0 || !(0..=1).contains(&index) || (buf == 0 && size != 0) || (buf != 0 && size == 0) {
        return invalid::fail_in(st, EINVAL);
    }
    tzname_in(st);
    let name = crate::ptr::cstr(name_addr(st, index as usize));
    let need = name.len() as u64 + 1;
    ptr::write_ptr(ret, need);
    if buf == 0 {
        return 0;
    }
    if need > size {
        ptr::write_u8(buf, 0);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    ptr::copy(buf, name.as_ptr() as u64, need);
    0
}

twin! {
    /// `errno_t _get_tzname(size_t *returnValue, char *timeZoneName, size_t
    /// sizeInBytes, int index)`: the state's own names (D888).
    _get_tzname, _o__get_tzname => get_tzname_in(ret: Ptr, buf: Ptr, size: Ptr, index: i32) -> i32
}

// ------------------------------------------------------------- conversions

/// A whole `struct tm` (36 bytes, no padding).
fn write_tm(dst: u64, tm: &Tm) {
    GuestPtr::<Tm>::new(dst).write(*tm);
}

fn read_tm(src: u64) -> Tm {
    GuestPtr::<Tm>::new(src).read()
}

/// The `_s` conversions: `EINVAL` for a NULL pointer (with the handler)
/// or a time outside the range (without), the fields then all -1
/// ("localtime_s", "gmtime_s", Microsoft Learn), in `st` (D154).
fn convert_s(st: State, dst: u64, src: u64, t32: bool, f: impl FnOnce(i64) -> Option<Tm>) -> i32 {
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
fn convert_in(st: State, src: u64, t32: bool, f: impl FnOnce(i64) -> Option<Tm>) -> u64 {
    if src == 0 || read_time(src, t32) < 0 {
        return invalid::fail_in(st, 0);
    }
    match f(read_time(src, t32)) {
        Some(tm) => {
            write_tm(st.tm(), &tm);
            st.tm()
        }
        None => {
            errno::set_in(st, EINVAL);
            0
        }
    }
}

fn gmtime64_in(st: State, src: u64) -> u64 {
    convert_in(st, src, false, calendar::gmtime)
}

twin! {
    /// `struct tm *_gmtime64(const __time64_t *time)`: the twin fills the
    /// OS state's own `tm` (D888); no time zone is read.
    _gmtime64, _o__gmtime64 => gmtime64_in(src: Ptr) -> u64
}

/// `errno_t _gmtime64_s(struct tm *tmDest, const __time64_t *time)`
#[unsafe(no_mangle)]
pub extern "C" fn _gmtime64_s(dst: Ptr, src: Ptr) -> i32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    convert_s(State::App, dst, src, false, calendar::gmtime)
}

/// `_gmtime64_s`'s OS-mode twin (D154, D887): no time zone is read.
#[unsafe(no_mangle)]
pub extern "C" fn _o__gmtime64_s(dst: Ptr, src: Ptr) -> i32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    convert_s(State::Os, dst, src, false, calendar::gmtime)
}

fn localtime64_in(st: State, src: u64) -> u64 {
    let z = zone_in(st);
    convert_in(st, src, false, |t| calendar::localtime(t, &z))
}

twin! {
    /// `struct tm *_localtime64(const __time64_t *time)`: the twin reads the
    /// OS state's zone and fills its own `tm` (D888).
    _localtime64, _o__localtime64 => localtime64_in(src: Ptr) -> u64
}

fn localtime64_s_in(st: State, dst: u64, src: u64) -> i32 {
    let z = zone_in(st);
    convert_s(st, dst, src, false, |t| calendar::localtime(t, &z))
}

twin! {
    /// `errno_t _localtime64_s(struct tm *tmDest, const __time64_t *time)`:
    /// the twin reads the OS state's zone (D888).
    _localtime64_s, _o__localtime64_s => localtime64_s_in(dst: Ptr, src: Ptr) -> i32
}

/// `mktime` and `_mkgmtime`: the time, with the caller's `tm` normalized;
/// -1 with `EINVAL` outside the range (the `tm` is then unchanged), in
/// `st` (D154).
fn make(st: State, tm: u64, max: i64, f: impl FnOnce(&Tm) -> Option<(i64, Tm)>) -> i64 {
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

fn mktime64_in(st: State, tm: u64) -> i64 {
    let z = zone_in(st);
    make(st, tm, MAX_TIME64, |t| calendar::mktime(t, &z))
}

twin! {
    /// `__time64_t _mktime64(struct tm *timeptr)`: the twin reads the OS
    /// state's zone (D888).
    _mktime64, _o__mktime64 => mktime64_in(tm: Ptr) -> i64
}

/// `__time64_t _mkgmtime64(struct tm *timeptr)`
#[unsafe(no_mangle)]
pub extern "C" fn _mkgmtime64(tm: Ptr) -> i64 {
    let tm = nt_types::wide(tm);
    make(State::App, tm, MAX_TIME64, calendar::mkgmtime)
}

/// `_mkgmtime64`'s OS-mode twin (D154, D887): no time zone is read.
#[unsafe(no_mangle)]
pub extern "C" fn _o__mkgmtime64(tm: Ptr) -> i64 {
    let tm = nt_types::wide(tm);
    make(State::Os, tm, MAX_TIME64, calendar::mkgmtime)
}

fn difftime64_in(st: State, end: i64, start: i64) -> f64 {
    if end < 0 || start < 0 {
        return invalid::fail_in(st, 0.0);
    }
    (end - start) as f64
}

twin! {
    /// `double _difftime64(__time64_t end, __time64_t start)`: both must be in
    /// the range `_time64` returns.
    _difftime64, _o__difftime64 => difftime64_in(end: i64, start: i64) -> f64
}

// The `__time32_t` conversions (D893): the 64-bit cores reading a 32-bit
// time. `_gmtime32` and `_localtime32` take any time from 0 to the end of
// the 32-bit range (Learn "localtime, ...": "03:14:07, January 19, 2038");
// `_mktime32` and `_mkgmtime32` give -1 with `EINVAL` past 23:59:59
// January 18, 2038, UTC, the `tm` unchanged (Learn "mktime, ...").

fn gmtime32_in(st: State, src: u64) -> u64 {
    convert_in(st, src, true, calendar::gmtime)
}

twin! {
    /// `struct tm *_gmtime32(const __time32_t *time)`: the twin fills the OS
    /// state's own `tm` (D888).
    _gmtime32, _o__gmtime32 => gmtime32_in(src: Ptr) -> u64
}

fn gmtime32_s_in(st: State, dst: u64, src: u64) -> i32 {
    convert_s(st, dst, src, true, calendar::gmtime)
}

twin! {
    /// `errno_t _gmtime32_s(struct tm *tmDest, const __time32_t *time)`
    _gmtime32_s, _o__gmtime32_s => gmtime32_s_in(dst: Ptr, src: Ptr) -> i32
}

fn localtime32_in(st: State, src: u64) -> u64 {
    let z = zone_in(st);
    convert_in(st, src, true, |t| calendar::localtime(t, &z))
}

twin! {
    /// `struct tm *_localtime32(const __time32_t *time)`: the twin reads the
    /// OS state's zone and fills its own `tm` (D888).
    _localtime32, _o__localtime32 => localtime32_in(src: Ptr) -> u64
}

fn localtime32_s_in(st: State, dst: u64, src: u64) -> i32 {
    let z = zone_in(st);
    convert_s(st, dst, src, true, |t| calendar::localtime(t, &z))
}

twin! {
    /// `errno_t _localtime32_s(struct tm *tmDest, const __time32_t *time)`:
    /// the twin reads the OS state's zone (D888).
    _localtime32_s, _o__localtime32_s => localtime32_s_in(dst: Ptr, src: Ptr) -> i32
}

fn mktime32_in(st: State, tm: u64) -> i32 {
    let z = zone_in(st);
    make(st, tm, MAX_TIME32, |t| calendar::mktime(t, &z)) as i32
}

twin! {
    /// `__time32_t _mktime32(struct tm *timeptr)`: the twin reads the OS
    /// state's zone (D888).
    _mktime32, _o__mktime32 => mktime32_in(tm: Ptr) -> i32
}

fn mkgmtime32_in(st: State, tm: u64) -> i32 {
    make(st, tm, MAX_TIME32, calendar::mkgmtime) as i32
}

twin! {
    /// `__time32_t _mkgmtime32(struct tm *timeptr)`: no time zone is read.
    _mkgmtime32, _o__mkgmtime32 => mkgmtime32_in(tm: Ptr) -> i32
}

fn difftime32_in(st: State, end: i32, start: i32) -> f64 {
    difftime64_in(st, i64::from(end), i64::from(start))
}

twin! {
    /// `double _difftime32(__time32_t end, __time32_t start)`: as
    /// `_difftime64`.
    _difftime32, _o__difftime32 => difftime32_in(end: i32, start: i32) -> f64
}

// ------------------------------------------------------------- ctime

/// The local `tm` of the time at `src` in `st`'s zone, or `None` past the
/// width's last time (D893: 23:59:59 January 18, 2038, or December 31,
/// 3000, UTC; Learn "ctime, ...").
fn ctime_tm(st: State, src: u64, t32: bool) -> Option<Tm> {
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
fn ctime_s_at(st: State, out: u64, n: u64, src: u64, t32: bool, wide: bool) -> i32 {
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

fn ctime64_s_in(st: State, out: u64, n: u64, src: u64) -> i32 {
    ctime_s_at(st, out, n, src, false, false)
}
fn ctime32_s_in(st: State, out: u64, n: u64, src: u64) -> i32 {
    ctime_s_at(st, out, n, src, true, false)
}
fn wctime64_s_in(st: State, out: u64, n: u64, src: u64) -> i32 {
    ctime_s_at(st, out, n, src, false, true)
}
fn wctime32_s_in(st: State, out: u64, n: u64, src: u64) -> i32 {
    ctime_s_at(st, out, n, src, true, true)
}

twin! {
    /// `errno_t _ctime64_s(char *buffer, size_t numberOfElements, const
    /// __time64_t *sourceTime)`: see [`ctime_s_at`]; the twin reads the OS
    /// state's zone (D888).
    _ctime64_s, _o__ctime64_s => ctime64_s_in(out: Ptr, n: Ptr, src: Ptr) -> i32
}
twin! {
    /// `errno_t _ctime32_s(char *buffer, size_t numberOfElements, const
    /// __time32_t *sourceTime)`
    _ctime32_s, _o__ctime32_s => ctime32_s_in(out: Ptr, n: Ptr, src: Ptr) -> i32
}
twin! {
    /// `errno_t _wctime64_s(wchar_t *buffer, size_t numberOfElements, const
    /// __time64_t *sourceTime)`
    _wctime64_s, _o__wctime64_s => wctime64_s_in(out: Ptr, n: Ptr, src: Ptr) -> i32
}
twin! {
    /// `errno_t _wctime32_s(wchar_t *buffer, size_t numberOfElements, const
    /// __time32_t *sourceTime)`
    _wctime32_s, _o__wctime32_s => wctime32_s_in(out: Ptr, n: Ptr, src: Ptr) -> i32
}

/// `_wctime64` and `_wctime32` (D893): `_wasctime(_localtime64(t))`, as
/// `_ctime64` is, so they share the state's thread `tm` and `_wasctime`
/// buffer. A NULL or negative time is an invalid parameter (NULL,
/// `EINVAL`); past the width's range NULL with `EINVAL`, no handler.
fn wctime_at(st: State, src: u64, t32: bool) -> u64 {
    if src == 0 || read_time(src, t32) < 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(tm) = ctime_tm(st, src, t32) else {
        errno::set_in(st, EINVAL);
        return 0;
    };
    write_tm(st.tm(), &tm);
    wasctime_in(st, st.tm())
}

fn wctime64_in(st: State, src: u64) -> u64 {
    wctime_at(st, src, false)
}
fn wctime32_in(st: State, src: u64) -> u64 {
    wctime_at(st, src, true)
}

twin! {
    /// `wchar_t *_wctime64(const __time64_t *sourceTime)`: see
    /// [`wctime_at`]; the twin reads the OS state's zone and buffers (D888).
    _wctime64, _o__wctime64 => wctime64_in(src: Ptr) -> u64
}
twin! {
    /// `wchar_t *_wctime32(const __time32_t *sourceTime)`
    _wctime32, _o__wctime32 => wctime32_in(src: Ptr) -> u64
}

// ------------------------------------------------------------- strftime

/// The program's buffer as `strftime`'s output: each piece copied into it
/// when it is formatted, where it lands (D688 rule 7's streaming sink: the
/// size can be up to `i32::MAX`, so no copy of it is allocated).
struct ProgramBuffer {
    at: GuestPtr<u8>,
    len: usize,
}

impl calendar::Output for ProgramBuffer {
    fn capacity(&self) -> usize {
        self.len
    }

    fn store(&mut self, at: usize, s: &[u8]) {
        ptr::write_bytes(self.at.add(at), s);
    }
}

/// `strftime` into `buf` of `size` bytes in CRT state `st`: its `LC_TIME`
/// locale, its time zone and zone names (D888, D890), its `errno` and
/// handler; 0 when the result and its terminator do not fit. The `_l` forms
/// (D895) take `LC_TIME` from their `_locale_t` (the zone stays the calling
/// state's); NULL is the state's own locale, as the plain functions pass.
fn ftime(st: State, buf: u64, size: u64, format: u64, tm: u64, locale: u64) -> u64 {
    ftime_tl(st, buf, size, format, tm, time_locale(st, locale))
}

/// The `LC_TIME` conventions of a passed `_locale_t`, or of `st`'s locale
/// for NULL.
fn time_locale(st: State, locale: u64) -> TimeLocale {
    match crate::locale::locale_of(st, locale).get(5) {
        crt::locale::Locale::C => TimeLocale::C,
        _ => TimeLocale::EnglishUs,
    }
}

/// [`ftime`] with the conventions `tl`.
fn ftime_tl(st: State, buf: u64, size: u64, format: u64, tm: u64, tl: TimeLocale) -> u64 {
    if buf == 0 || size == 0 {
        return invalid::fail_in(st, 0);
    }
    ptr::write_u8(buf, 0);
    if format == 0 || tm == 0 {
        return invalid::fail_in(st, 0);
    }
    let t = read_tm(tm);
    let z = zone_in(st);
    let cx = Context {
        locale: tl,
        zone: &z,
        std_name: crate::ptr::cstr(name_addr(st, 0)),
        dst_name: crate::ptr::cstr(name_addr(st, 1)),
    };
    let size = size.min(i32::MAX as u64) as usize;
    let mut out = ProgramBuffer { at: GuestPtr::new(buf), len: size - 1 };
    match calendar::strftime(&mut out, crate::ptr::cstr(format), &t, &cx) {
        Ok(n) => {
            GuestPtr::<u8>::new(buf).add(n).write(0);
            n as u64
        }
        Err(FtimeError::Full) => {
            ptr::write_u8(buf, 0);
            errno::set_in(st, ERANGE);
            0
        }
        Err(FtimeError::Invalid) => {
            ptr::write_u8(buf, 0);
            invalid::fail_in(st, 0)
        }
    }
}

twin! {
    /// `size_t strftime(char *dest, size_t maxsize, const char *format, const
    /// struct tm *timeptr)`: the twin formats in the OS state's `LC_TIME`
    /// locale and time zone (D888, D890).
    strftime, _o_strftime => strftime_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr) -> u64
}

fn strftime_in(st: State, buf: u64, size: u64, format: u64, tm: u64) -> u64 {
    ftime(st, buf, size, format, tm, 0)
}

twin! {
    /// `size_t _strftime_l(char *dest, size_t maxsize, const char *format,
    /// const struct tm *timeptr, _locale_t locale)` (D895): `strftime` in the
    /// `_locale_t`'s `LC_TIME` locale, or the calling state's for NULL.
    _strftime_l, _o__strftime_l => ftime(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr, locale: Ptr) -> u64
}

twin! {
    /// `size_t wcsftime(wchar_t *dest, size_t maxsize, const wchar_t *format,
    /// const struct tm *timeptr)` (D764): `strftime`'s conversions, one at a
    /// time, their text widened from the ANSI code page (the zone names'); the
    /// format's other characters are copied as they are. 0 when the result and
    /// its terminator do not fit (`ERANGE`), as `strftime`. The twin was an
    /// alias; it formats as `_o_strftime` does now (D888, D890).
    wcsftime, _o_wcsftime => wcsftime_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr) -> u64
}

fn wcsftime_in(st: State, buf: u64, size: u64, format: u64, tm: u64) -> u64 {
    wcsftime_l_in(st, buf, size, format, tm, 0)
}

twin! {
    /// `size_t _wcsftime_l(wchar_t *dest, size_t maxsize, const wchar_t
    /// *format, const struct tm *timeptr, _locale_t locale)` (D895):
    /// `wcsftime` in the `_locale_t`'s `LC_TIME` locale, or the calling
    /// state's for NULL.
    _wcsftime_l, _o__wcsftime_l => wcsftime_l_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr, locale: Ptr) -> u64
}

fn wcsftime_l_in(st: State, buf: u64, size: u64, format: u64, tm: u64, locale: u64) -> u64 {
    wcsftime_tl(st, buf, size, format, tm, time_locale(st, locale))
}

/// [`wcsftime_l_in`] with the conventions `tl`.
fn wcsftime_tl(st: State, buf: u64, size: u64, format: u64, tm: u64, tl: TimeLocale) -> u64 {
    if buf == 0 || size == 0 {
        return invalid::fail_in(st, 0);
    }
    let out = GuestPtr::<u16>::new(buf);
    out.write(0);
    if format == 0 || tm == 0 {
        return invalid::fail_in(st, 0);
    }
    let cap = size.min(i32::MAX as u64);
    let fmt = GuestPtr::<u16>::new(format);
    let (mut i, mut n) = (0usize, 0u64);
    let full = || {
        out.write(0);
        errno::set_in(st, ERANGE);
        0
    };
    loop {
        let c = fmt.add(i).read();
        if c == 0 {
            break;
        }
        if c != u16::from(b'%') {
            if n + 1 >= cap {
                return full();
            }
            out.add(n as usize).write(c);
            n += 1;
            i += 1;
            continue;
        }
        // `%`, the `#` flag or an `E`/`O` modifier, then the conversion; a
        // character that is not ASCII is one `strftime` rejects.
        let mut spec = [b'%', 0, 0, 0, 0];
        let mut k = 1;
        i += 1;
        loop {
            let c = fmt.add(i).read();
            spec[k] = if c < 0x80 { c as u8 } else { 0xff };
            k += 1;
            if c == 0 {
                break;
            }
            i += 1;
            if k == 4 || !matches!(c, 0x23 | 0x45 | 0x4f) {
                break;
            }
        }
        spec[k] = 0;
        let mut narrow = [0u8; 256];
        // errno tells an empty conversion (a blank zone name) from a
        // failure; the caller's value stays when there is none.
        let saved = errno::get_in(st);
        errno::set_in(st, 0);
        let m = ftime_tl(st, ptr::addr_of(&mut narrow), narrow.len() as u64, spec.as_ptr() as u64, tm, tl);
        match errno::get_in(st) {
            0 => errno::set_in(st, saved),
            ERANGE => return full(),
            _ => {
                out.write(0);
                return 0;
            }
        }
        if m == 0 {
            continue;
        }
        let room = (cap - 1 - n).min(i32::MAX as u64) as i32;
        // 0 units would ask MultiByteToWideChar for the size instead.
        if room == 0 {
            return full();
        }
        let w = crate::imports::MultiByteToWideChar(
            0,
            0,
            narrow.as_ptr() as u64,
            m as i32,
            out.add(n as usize).addr(),
            room,
        );
        if w <= 0 {
            return full();
        }
        n += w as u64;
    }
    out.add(n as usize).write(0);
    n
}

// ------------------------------------------------------ the time names (D897)

/// `_Gettnames`' block: 43 narrow string pointers, a word holding 1, 43
/// wide string pointers and a pointer to the wide locale name, then the
/// strings (D897, r3 `timenames-*-gettnames-p-*`).
const TNAMES_WORDS: u64 = 88;
/// The word after the narrow pointers: 1 in every block r3 shows (its
/// meaning is not observed).
const TNAMES_ONE: u64 = 43;
/// The wide locale name every block carries, "C" included (r3
/// `timenames-C-gettnames-p-696 1494 w en-US`).
const TNAMES_LOCALE: &[u8] = b"en-US";

/// The `_Gettnames` block of `st`'s `LC_TIME` locale, in a block `malloc`
/// gives in `st` (freed with `free`, as the MSVC STL does): the layout r3
/// shows, its size exactly its end (r3 `-gettnames-size 1506` for "C",
/// 1508 for en-US). 0 when it cannot be allocated.
fn gettnames_in(st: State) -> u64 {
    let names = calendar::time_names(time_locale(st, 0));
    let narrow: u64 = names.iter().map(|n| n.len() as u64 + 1).sum();
    let wide_at = (TNAMES_WORDS * PTR_BYTES + narrow).next_multiple_of(2);
    let wide: u64 = names.iter().map(|n| 2 * (n.len() as u64 + 1)).sum();
    let size = wide_at + wide + 2 * (TNAMES_LOCALE.len() as u64 + 1);
    let b = crate::heap::alloc_in(st, size, false);
    if b == 0 {
        return 0;
    }
    let word = |i: u64, v: u64| ptr::write_ptr(b + PTR_BYTES * i, v);
    let mut at = b + TNAMES_WORDS * PTR_BYTES;
    for (i, n) in names.iter().enumerate() {
        word(i as u64, at);
        ptr::write_bytes(GuestPtr::new(at), n.as_bytes());
        GuestPtr::<u8>::new(at).add(n.len()).write(0);
        at += n.len() as u64 + 1;
    }
    word(TNAMES_ONE, 1);
    let mut at = b + wide_at;
    let mut put_wide = |i: u64, n: &[u8]| {
        word(i, at);
        for &c in n {
            ptr::write_u16(at, u16::from(c));
            at += 2;
        }
        ptr::write_u16(at, 0);
        at += 2;
    };
    for (i, n) in names.iter().enumerate() {
        put_wide(TNAMES_ONE + 1 + i as u64, n.as_bytes());
    }
    put_wide(TNAMES_WORDS - 1, TNAMES_LOCALE);
    b
}

twin! {
    /// `void *_Gettnames(void)` (D897): see [`gettnames_in`]; the twin
    /// reads the OS state's locale (r3 `timenames-twin-app-*-os-*
    /// gettnames=os`).
    _Gettnames, _o__Gettnames => gettnames_in() -> u64
}

twin! {
    /// `void *_W_Gettnames(void)` (D897): the block `_Gettnames` gives (r3
    /// `timenames-*-w-gettnames-same-as-gettnames yes`).
    _W_Gettnames, _o__W_Gettnames => gettnames_in() -> u64
}

/// `_Getdays` (`months` false) or `_Getmonths` in `st`'s `LC_TIME` locale:
/// the names text ([`calendar::names_text`]) in a block `malloc` gives in
/// `st`, narrow or `wide`; 0 when it cannot be allocated. Every `LC_TIME`
/// locale of minwine names days and months in English, as "C" and en-US
/// do on Windows (r3 `timenames-C-getdays`, `-en-US-getdays`).
fn names_in(st: State, months: bool, wide: bool) -> u64 {
    let mut text = [0u8; 256];
    let n = calendar::names_text(months, &mut text) as u64;
    let unit = if wide { 2 } else { 1 };
    let b = crate::heap::alloc_in(st, unit * (n + 1), false);
    if b == 0 {
        return 0;
    }
    put_text(b, &text[..=n as usize], wide);
    b
}

fn getdays_in(st: State) -> u64 {
    names_in(st, false, false)
}
fn getmonths_in(st: State) -> u64 {
    names_in(st, true, false)
}
fn w_getdays_in(st: State) -> u64 {
    names_in(st, false, true)
}
fn w_getmonths_in(st: State) -> u64 {
    names_in(st, true, true)
}

twin! {
    /// `char *_Getdays(void)` (D897): `:Sun:Sunday:Mon:...` (r3
    /// `timenames-C-getdays`); the twin reads the OS state's locale.
    _Getdays, _o__Getdays => getdays_in() -> u64
}
twin! {
    /// `char *_Getmonths(void)` (D897): `:Jan:January:Feb:...` (r3
    /// `timenames-C-getmonths`).
    _Getmonths, _o__Getmonths => getmonths_in() -> u64
}
twin! {
    /// `wchar_t *_W_Getdays(void)` (D897): `_Getdays` in UTF-16.
    _W_Getdays, _o__W_Getdays => w_getdays_in() -> u64
}
twin! {
    /// `wchar_t *_W_Getmonths(void)` (D897): `_Getmonths` in UTF-16.
    _W_Getmonths, _o__W_Getmonths => w_getmonths_in() -> u64
}

/// The conventions of a `_Gettnames` block (its short-date picture, word
/// 40), or `None` for NULL: then the calling state's locale (r3
/// `timenames-*-strftime-null`, `-block-*`).
fn block_locale(tnames: u64) -> Option<TimeLocale> {
    (tnames != 0).then(|| calendar::block_locale(crate::ptr::cstr(ptr::read_ptr(tnames + PTR_BYTES * 40))))
}

fn strftime_names_in(st: State, buf: u64, size: u64, format: u64, tm: u64, tnames: u64) -> u64 {
    let tl = block_locale(tnames).unwrap_or_else(|| time_locale(st, 0));
    ftime_tl(st, buf, size, format, tm, tl)
}

fn wcsftime_names_in(st: State, buf: u64, size: u64, format: u64, tm: u64, tnames: u64) -> u64 {
    let tl = block_locale(tnames).unwrap_or_else(|| time_locale(st, 0));
    wcsftime_tl(st, buf, size, format, tm, tl)
}

twin! {
    /// `size_t _Strftime(char *dest, size_t maxsize, const char *format,
    /// const struct tm *timeptr, void *lc_time_arg)` (D897): `strftime` in
    /// the conventions of a `_Gettnames` block, or in the calling state's
    /// locale for NULL; with a block `%c` is `%x %X` (r3
    /// `timenames-C-strftime-block-C`).
    _Strftime, _o__Strftime => strftime_names_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr, tnames: Ptr) -> u64
}

twin! {
    /// `size_t _Wcsftime(wchar_t *dest, size_t maxsize, const wchar_t
    /// *format, const struct tm *timeptr, void *lc_time_arg)` (D897):
    /// `_Strftime` as `wcsftime`.
    _Wcsftime, _o__Wcsftime => wcsftime_names_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr, tnames: Ptr) -> u64
}

/// `asctime`'s text into `out`, a failure reported in `st` (D154).
fn asctime_buffer(st: State, out: u64, cap: u64, src: u64, wide: bool) -> i32 {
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
    let Some(text) = calendar::asctime(&read_tm(src)) else {
        return invalid::fail_in(st, EINVAL);
    };
    for (i, &c) in text.iter().enumerate() {
        if wide {
            GuestPtr::<u16>::new(out).add(i).write(c as u16);
        } else {
            GuestPtr::<u8>::new(out).add(i).write(c);
        }
    }
    0
}
fn asctime_s_in(st: State, out: u64, cap: u64, src: u64) -> i32 {
    asctime_buffer(st, out, cap, src, false)
}
fn wasctime_s_in(st: State, out: u64, cap: u64, src: u64) -> i32 {
    asctime_buffer(st, out, cap, src, true)
}
twin! {
    /// `errno_t asctime_s(char *buffer, size_t size, const struct tm *tm)`
    asctime_s, _o_asctime_s => asctime_s_in(out: Ptr, cap: Ptr, src: Ptr) -> i32
}
twin! {
    /// `errno_t _wasctime_s(wchar_t *buffer, size_t size, const struct tm *tm)`
    _wasctime_s, _o__wasctime_s => wasctime_s_in(out: Ptr, cap: Ptr, src: Ptr) -> i32
}
fn asctime_in(st: State, src: u64) -> u64 {
    let out = st.asctime();
    if asctime_buffer(st, out, 26, src, false) != 0 { 0 } else { out }
}
twin! {
    /// `char *asctime(const struct tm *tm)`: the thread's text buffer; the
    /// twin's is the OS state's own (D888, r1 `buffers-asctime-*`).
    asctime, _o_asctime => asctime_in(src: Ptr) -> u64
}
fn wasctime_in(st: State, src: u64) -> u64 {
    let out = st.wasctime();
    if asctime_buffer(st, out, 26, src, true) != 0 { 0 } else { out }
}
twin! {
    /// `wchar_t *_wasctime(const struct tm *tm)`: as [`asctime`], wide; the
    /// twin's buffer is the OS state's own (D888, r1 `buffers-wasctime-*`).
    _wasctime, _o__wasctime => wasctime_in(src: Ptr) -> u64
}

/// `char *_ctime64(const __time64_t *sourceTime)` (D796), Learn "ctime,
/// ...": `asctime(_localtime64(sourceTime))`, so it shares the thread's
/// `tm` with `gmtime` and `localtime` and its text buffer with `asctime`.
/// A NULL or negative time is an invalid parameter (NULL, `EINVAL`); a
/// time past 23:59:59 December 31, 3000 UTC is NULL with `EINVAL` without
/// the handler, as `_localtime64` reports it.
#[unsafe(no_mangle)]
pub extern "C" fn _ctime64(src: Ptr) -> u64 {
    let src = nt_types::wide(src);
    let tm = _localtime64(nt_types::narrow(src));
    if tm == 0 {
        return 0;
    }
    asctime(nt_types::narrow(tm))
}

/// `char *_ctime32(const __time32_t *sourceTime)` (D1030): as [`_ctime64`]
/// for a `__time32_t`, in the thread's `tm` and `asctime` buffer. A NULL or
/// negative time is an invalid parameter (NULL, `EINVAL`); past 23:59:59
/// January 18, 2038 UTC NULL with `EINVAL`, no handler (Learn "ctime, ...",
/// as `_wctime32`, D893).
#[unsafe(no_mangle)]
pub extern "C" fn _ctime32(src: Ptr) -> u64 {
    let src = nt_types::wide(src);
    let st = State::App;
    if src == 0 || read_time(src, true) < 0 {
        return invalid::fail_in(st, 0);
    }
    let Some(tm) = ctime_tm(st, src, true) else {
        errno::set_in(st, EINVAL);
        return 0;
    };
    write_tm(st.tm(), &tm);
    asctime_in(st, st.tm())
}
