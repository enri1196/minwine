//! Time (D177, D178): the UTC clock through kernelbase, and calendar time
//! over `crt::calendar`.
//!
//! `_tzset` reads `TZ` from the CRT's environment, or else the operating
//! system's zone (`GetTimeZoneInformation`), into `_timezone`,
//! `_daylight`, `_dstbias` and `_tzname`, as Microsoft documents
//! ("_tzset"). `localtime` and `mktime` run it once if the program did
//! not. `gmtime`, `localtime` and `mktime` share one `tm` per thread.
//! `strftime` formats in the current `LC_TIME` locale (D107).

use core::sync::atomic::{AtomicI32, Ordering};
use guest_common::sync::AtomicPointer;
use nt_types::Ptr;

use crt::calendar::{self, Zone};
use guest_common::ptr::{self, GuestPtr};
// The cores this DLL shares with msvcrt.dll (D1322, D1329).
pub(crate) use crt_text::clock::*;
pub(crate) use crt_text::time::*;

use crate::errno::{self, EINVAL, ERANGE, State};
use crate::invalid;

/// `__time64_t _time64(__time64_t *destTime)`
#[unsafe(no_mangle)]
pub extern "C" fn _time64(out: Ptr) -> i64 {
    time64_to(nt_types::wide(out))
}

/// `__time32_t _time32(__time32_t *destTime)` (Hogwarts Legacy, D1030).
#[unsafe(no_mangle)]
pub extern "C" fn _time32(out: Ptr) -> i32 {
    time32_to(nt_types::wide(out))
}

twin! {
    /// `void _ftime32(struct __timeb32 *timeptr)`: see [`ftime32_in`]; the
    /// twin reads the OS state's zone (D888).
    _ftime32, _o__ftime32 => ftime32_in(out: Ptr)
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

twin! {
    /// `unsigned _getsystime(struct tm *tp)`: see [`getsystime_in`].
    _getsystime, _o__getsystime => getsystime_in(tp: Ptr) -> u32
}

twin! {
    /// `unsigned _setsystime(struct tm *tp, unsigned ms)`: see
    /// [`setsystime_in`].
    _setsystime, _o__setsystime => setsystime_in(tp: Ptr, ms: u32) -> u32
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
/// `_tzname`: two pointers to the names.
static TZNAME: [[AtomicPointer; 2]; 2] = [const { [const { AtomicPointer::new(0) }; 2] }; 2];
static ZONES: [ZoneData; 2] = [const { ZoneData::new() }; 2];

/// The variables of `st`'s zone.
pub fn slots(st: State) -> ZoneSlots {
    let i = st.index();
    ZoneSlots {
        timezone: &TIMEZONE[i],
        daylight: &DAYLIGHT[i],
        dstbias: &DSTBIAS[i],
        tzname: &TZNAME[i],
        data: &ZONES[i],
    }
}

/// The application's zone `_tzset` derived, running it first if nobody did.
pub fn zone() -> Zone {
    zone_in(State::App)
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

twin! {
    /// `struct tm *_localtime64(const __time64_t *time)`: the twin reads the
    /// OS state's zone and fills its own `tm` (D888).
    _localtime64, _o__localtime64 => localtime64_in(src: Ptr) -> u64
}

twin! {
    /// `errno_t _localtime64_s(struct tm *tmDest, const __time64_t *time)`:
    /// the twin reads the OS state's zone (D888).
    _localtime64_s, _o__localtime64_s => localtime64_s_in(dst: Ptr, src: Ptr) -> i32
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
    mkgmtime64_in(State::App, tm)
}

/// `_mkgmtime64`'s OS-mode twin (D154, D887): no time zone is read.
#[unsafe(no_mangle)]
pub extern "C" fn _o__mkgmtime64(tm: Ptr) -> i64 {
    let tm = nt_types::wide(tm);
    mkgmtime64_in(State::Os, tm)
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

twin! {
    /// `struct tm *_gmtime32(const __time32_t *time)`: the twin fills the OS
    /// state's own `tm` (D888).
    _gmtime32, _o__gmtime32 => gmtime32_in(src: Ptr) -> u64
}

twin! {
    /// `errno_t _gmtime32_s(struct tm *tmDest, const __time32_t *time)`
    _gmtime32_s, _o__gmtime32_s => gmtime32_s_in(dst: Ptr, src: Ptr) -> i32
}

twin! {
    /// `struct tm *_localtime32(const __time32_t *time)`: the twin reads the
    /// OS state's zone and fills its own `tm` (D888).
    _localtime32, _o__localtime32 => localtime32_in(src: Ptr) -> u64
}

twin! {
    /// `errno_t _localtime32_s(struct tm *tmDest, const __time32_t *time)`:
    /// the twin reads the OS state's zone (D888).
    _localtime32_s, _o__localtime32_s => localtime32_s_in(dst: Ptr, src: Ptr) -> i32
}

twin! {
    /// `__time32_t _mktime32(struct tm *timeptr)`: the twin reads the OS
    /// state's zone (D888).
    _mktime32, _o__mktime32 => mktime32_in(tm: Ptr) -> i32
}

twin! {
    /// `__time32_t _mkgmtime32(struct tm *timeptr)`: no time zone is read.
    _mkgmtime32, _o__mkgmtime32 => mkgmtime32_in(tm: Ptr) -> i32
}

twin! {
    /// `double _difftime32(__time32_t end, __time32_t start)`: as
    /// `_difftime64`.
    _difftime32, _o__difftime32 => difftime32_in(end: i32, start: i32) -> f64
}

// ------------------------------------------------------------- ctime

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

twin! {
    /// `size_t strftime(char *dest, size_t maxsize, const char *format, const
    /// struct tm *timeptr)`: the twin formats in the OS state's `LC_TIME`
    /// locale and time zone (D888, D890).
    strftime, _o_strftime => strftime_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr) -> u64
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

twin! {
    /// `size_t _wcsftime_l(wchar_t *dest, size_t maxsize, const wchar_t
    /// *format, const struct tm *timeptr, _locale_t locale)` (D895):
    /// `wcsftime` in the `_locale_t`'s `LC_TIME` locale, or the calling
    /// state's for NULL.
    _wcsftime_l, _o__wcsftime_l => wcsftime_l_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr, locale: Ptr) -> u64
}

// ------------------------------------------------------ the time names (D897)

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

twin! {
    /// `errno_t asctime_s(char *buffer, size_t size, const struct tm *tm)`
    asctime_s, _o_asctime_s => asctime_s_in(out: Ptr, cap: Ptr, src: Ptr) -> i32
}
twin! {
    /// `errno_t _wasctime_s(wchar_t *buffer, size_t size, const struct tm *tm)`
    _wasctime_s, _o__wasctime_s => wasctime_s_in(out: Ptr, cap: Ptr, src: Ptr) -> i32
}
twin! {
    /// `char *asctime(const struct tm *tm)`: the thread's text buffer; the
    /// twin's is the OS state's own (D888, r1 `buffers-asctime-*`).
    asctime, _o_asctime => asctime_in(src: Ptr) -> u64
}
twin! {
    /// `wchar_t *_wasctime(const struct tm *tm)`: as [`asctime`], wide; the
    /// twin's buffer is the OS state's own (D888, r1 `buffers-wasctime-*`).
    _wasctime, _o__wasctime => wasctime_in(src: Ptr) -> u64
}

/// `char *_ctime64(const __time64_t *sourceTime)` (D796): see [`ctime64_in`].
#[unsafe(no_mangle)]
pub extern "C" fn _ctime64(src: Ptr) -> u64 {
    ctime64_in(State::App, nt_types::wide(src))
}

/// `char *_ctime32(const __time32_t *sourceTime)` (D1030): see [`ctime32_in`].
#[unsafe(no_mangle)]
pub extern "C" fn _ctime32(src: Ptr) -> u64 {
    ctime32_in(State::App, nt_types::wide(src))
}
