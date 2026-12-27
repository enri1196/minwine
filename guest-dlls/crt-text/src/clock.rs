//! The clock and calendar time over `crt::calendar` (D177, D178, D892, D893,
//! D897), for the calling runtime (D1329): its time zone ([`ZoneSlots`]), its
//! `TZ`, its thread's `tm` and text buffers and its errors.

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

use crt::abi::{Timeb32, Timeb64};
use crt::calendar::{self, Rule, Rules, TimeLocale, Tm, Zone};
use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, PTR_BYTES, Pod};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::{FileTime, SystemTime, TimeZoneInformation};

use crate::errno::{self, EINVAL};
use crate::imports::{
    GetLastError, GetLocalTime, GetSystemTimeAsFileTime, GetTimeZoneInformation, SetLocalTime, WideCharToMultiByte,
};
use crate::lock::hold;
use crate::ptr::cstr;
use crate::runtime::Runtime;
use crate::time::{ftime_tl, put_ascii, wcsftime_tl};
use crate::unit::{Unit, answer};
use crate::{environ, invalid};

/// A runtime's `_timezone`, `_daylight`, `_dstbias` and `_tzname`, which a
/// program can read and write, and the rest of its zone.
#[derive(Clone, Copy)]
pub struct ZoneSlots {
    pub timezone: &'static AtomicI32,
    pub daylight: &'static AtomicI32,
    pub dstbias: &'static AtomicI32,
    /// Two pointers to [`ZoneData::names`].
    pub tzname: &'static [Atomic<GuestPtr<u8>>; 2],
    pub data: &'static ZoneData,
    /// Held while `_tzset` changes the zone and while the zone is read: before
    /// D1461 a late `_tzset` could leave the zone of an older `TZ`, and a
    /// reader could get half of each.
    pub lock: &'static CriticalSectionStorage,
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

/// The UTC time as the operating system counts it.
fn ticks_now() -> u64 {
    let mut now = FileTime::default();
    GetSystemTimeAsFileTime(GuestPtr::of(&mut now));
    now.ticks()
}

/// `ticks` in seconds since 1970, -1 for a time that has none.
fn seconds_of(ticks: u64) -> i64 {
    crt::time::filetime_to_time64(ticks).unwrap_or(-1)
}

/// `_time64`: the UTC time, stored at `out` too unless that is NULL.
pub fn time64_to(out: GuestPtr<i64>) -> i64 {
    let seconds = seconds_of(ticks_now());
    answer(out, seconds);
    seconds
}

/// `_time32` (D1030): as [`time64_to`], -1 past 2038 (D892's rule, inferred).
pub fn time32_to(out: GuestPtr<i32>) -> i32 {
    let seconds = time32(seconds_of(ticks_now()));
    answer(out, seconds);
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

/// A `__time32_t` or a `__time64_t`.
pub trait Time: Pod {
    /// The last time its functions convert.
    const LAST: i64;
    fn seconds(self) -> i64;
}

impl Time for i32 {
    const LAST: i64 = MAX_TIME32;
    fn seconds(self) -> i64 {
        self.into()
    }
}

impl Time for i64 {
    const LAST: i64 = MAX_TIME64;
    fn seconds(self) -> i64 {
        self
    }
}

/// The time at `src`, or `None` where the plain functions have an invalid
/// parameter: NULL, or a time before 1970.
fn time_at<T: Time>(src: GuestPtr<T>) -> Option<i64> {
    if src.is_null() {
        return None;
    }
    Some(src.read().seconds()).filter(|&t| t >= 0)
}

/// What `_ftime*` reports, in `st`: the UTC time, its milliseconds, the
/// state's `_timezone` in minutes and whether daylight time is in effect
/// now, after the state's `_tzset` if nobody ran it (D892).
pub fn ftime_now(st: impl Runtime) -> (i64, u16, i16, i16) {
    let z = zone_in(st);
    let ticks = ticks_now();
    let time = seconds_of(ticks);
    let dst = calendar::localtime(time, &z).is_some_and(|tm| tm.isdst > 0);
    (time, (ticks / 10_000 % 1000) as u16, (z.timezone / 60) as i16, i16::from(dst))
}

pub fn ftime64_in(st: impl Runtime, out: GuestPtr<Timeb64>) {
    if out.is_null() {
        return invalid::fail_in(st, ());
    }
    let (time, millitm, timezone, dstflag) = ftime_now(st);
    out.write(Timeb64 { time, millitm, timezone, dstflag, _pad0: 0 });
}

/// `_ftime32` (D893): `_ftime64` into a `__timeb32`; a time past 2038 is
/// -1 (inferred, D892's rule).
pub fn ftime32_in(st: impl Runtime, out: GuestPtr<Timeb32>) {
    if out.is_null() {
        return invalid::fail_in(st, ());
    }
    let (time, millitm, timezone, dstflag) = ftime_now(st);
    out.write(Timeb32 { time: time32(time), millitm, timezone, dstflag, _pad0: 0 });
}

/// `_ftime64_s` and `_ftime32_s` (D893, Learn "_ftime_s, ..."): the plain
/// function, then 0; NULL is an invalid parameter returning `EINVAL`.
pub fn ftime64_s_in(st: impl Runtime, out: GuestPtr<Timeb64>) -> i32 {
    if out.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    ftime64_in(st, out);
    0
}

pub fn ftime32_s_in(st: impl Runtime, out: GuestPtr<Timeb32>) -> i32 {
    if out.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    ftime32_in(st, out);
    0
}

/// The local time as `GetLocalTime` gives it: the `tm` (its day of the
/// year from the date; `tm_isdst` 1 when the operating system's zone is in
/// daylight time) and the milliseconds.
pub fn local_now() -> (Tm, u32) {
    let mut s = SystemTime::default();
    GetLocalTime(GuestPtr::of(&mut s));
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
    tm.isdst = i32::from(GetTimeZoneInformation(GuestPtr::of(&mut tzi)) == 2);
    (tm, u32::from(f.milliseconds))
}

/// `unsigned _getsystime(struct tm *tp)` (D893; no Learn page, inferred
/// from its name and `_setsystime`'s): the operating system's local time
/// into `*tp`, returning the milliseconds. NULL is an invalid parameter
/// (inferred).
pub fn getsystime_in(st: impl Runtime, tp: GuestPtr<Tm>) -> u32 {
    if tp.is_null() {
        return invalid::fail_in(st, 0);
    }
    let (tm, ms) = local_now();
    tp.write(tm);
    ms
}

/// `unsigned _setsystime(struct tm *tp, unsigned ms)` (D893; no Learn page,
/// inferred): `SetLocalTime` of the fields, 0 on success, else the
/// operating system's error, also recorded in `_doserrno` and `errno`. It
/// goes through kernelbase's `SetLocalTime`, which minwine refuses with
/// `ERROR_PRIVILEGE_NOT_HELD` (the host clock is never the guest's). NULL,
/// or fields no `SYSTEMTIME` holds, is an invalid parameter (inferred).
pub fn setsystime_in(st: impl Runtime, tp: GuestPtr<Tm>, ms: u32) -> u32 {
    if tp.is_null() {
        return invalid::fail_in(st, EINVAL as u32);
    }
    let t = tp.read();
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
    let mut s = SystemTime::from_fields(&rtl::time::TimeFields {
        year: year as _,
        month: month as _,
        day: day as _,
        hour: hour as _,
        minute: minute as _,
        second: second as _,
        milliseconds: milliseconds as _,
        weekday: 0,
    });
    if SetLocalTime(GuestPtr::of(&mut s)) != 0 {
        return 0;
    }
    let e = GetLastError();
    st.os_error(e);
    e
}

/// The room of a name, its NUL included.
const NAME_LEN: usize = 64;

/// The name of standard or of daylight time, with a NUL.
pub type ZoneName = [u8; NAME_LEN];

/// Where the runtime keeps the name of standard time (0) or daylight time (1),
/// which `_tzname` points to.
fn name_ptr(data: &'static ZoneData, i: usize) -> GuestPtr<ZoneName> {
    GuestPtr::new(data.names[i].as_ptr() as u64)
}

/// The text of a name, without its NUL.
pub fn name_text(name: &ZoneName) -> &[u8] {
    &name[..name.iter().position(|&c| c == 0).unwrap_or(NAME_LEN)]
}

fn set_name(data: &'static ZoneData, i: usize, s: &[u8]) {
    let mut name = [0u8; NAME_LEN];
    let n = s.len().min(NAME_LEN - 1);
    name[..n].copy_from_slice(&s[..n]);
    name_ptr(data, i).write(name);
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

/// The zone of `st` (D888), after its `_tzset` if nobody ran it.
pub fn zone_in(st: impl Runtime) -> Zone {
    let slots = st.zone_slots();
    let _held = hold(slots.lock);
    ensure_zone(st, &slots);
    current_zone(&slots)
}

/// [`zone_in`] with the names that belong to it.
pub fn named_zone_in(st: impl Runtime) -> (Zone, [ZoneName; 2]) {
    let slots = st.zone_slots();
    let _held = hold(slots.lock);
    ensure_zone(st, &slots);
    (current_zone(&slots), [0, 1].map(|i| name_ptr(slots.data, i).read()))
}

/// Run `_tzset` if nobody did. The caller holds the lock.
fn ensure_zone(st: impl Runtime, slots: &ZoneSlots) {
    if !slots.data.set.load(Ordering::Relaxed) {
        set_zone(st, slots);
    }
}

/// The zone in the slots, whose lock the caller holds.
fn current_zone(slots: &ZoneSlots) -> Zone {
    let data = slots.data;
    let rules = match data.kind.load(Ordering::Relaxed) {
        0 => Rules::None,
        1 => Rules::Us,
        _ => Rules::Os {
            start: unpack(data.rules[0].load(Ordering::Relaxed)),
            end: unpack(data.rules[1].load(Ordering::Relaxed)),
        },
    };
    Zone {
        timezone: i64::from(slots.timezone.load(Ordering::Relaxed)),
        dstbias: i64::from(slots.dstbias.load(Ordering::Relaxed)),
        daylight: slots.daylight.load(Ordering::Relaxed) != 0,
        rules,
    }
}

fn store(slots: &ZoneSlots, z: &Zone) {
    slots.timezone.store(z.timezone as i32, Ordering::Relaxed);
    slots.daylight.store(i32::from(z.daylight), Ordering::Relaxed);
    slots.dstbias.store(z.dstbias as i32, Ordering::Relaxed);
    let kind = match z.rules {
        Rules::None => 0,
        Rules::Us => 1,
        Rules::Os { start, end } => {
            slots.data.rules[0].store(pack(&start), Ordering::Relaxed);
            slots.data.rules[1].store(pack(&end), Ordering::Relaxed);
            2
        }
    };
    slots.data.kind.store(kind, Ordering::Relaxed);
}

/// The operating system's zone into the slots, its names converted with
/// the ANSI code page.
fn from_os(slots: &ZoneSlots) {
    let mut tzi = TimeZoneInformation::default();
    let at = GuestPtr::of(&mut tzi);
    GetTimeZoneInformation(at);
    store(slots, &calendar::zone_from_tzi(&at.read()));
    let names = [field!(at, TimeZoneInformation.standard_name), field!(at, TimeZoneInformation.daylight_name)];
    for (i, src) in names.into_iter().enumerate() {
        let mut name = [0u8; NAME_LEN];
        let room = NAME_LEN as i32 - 1;
        let n = WideCharToMultiByte(
            0,
            0,
            src.cast(),
            -1,
            GuestPtr::of(&mut name).cast(),
            room,
            GuestPtr::null(),
            GuestPtr::null(),
        );
        // A name that does not fit is none.
        let len = if n > 0 { n as usize - 1 } else { 0 };
        set_name(slots.data, i, &name[..len]);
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
pub fn tzset_in(st: impl Runtime) {
    let slots = st.zone_slots();
    let _held = hold(slots.lock);
    set_zone(st, &slots);
}

/// `_tzset`'s work; the caller holds the slots' lock. The environment stays as
/// it is while its `TZ` is read.
fn set_zone(st: impl Runtime, slots: &ZoneSlots) {
    name_slots(slots);
    environ::with_value(st, b"TZ", |tz: Option<GuestPtr<u8>>| set_zone_to(st, slots, tz.map_or(&[], cstr)));
}

fn set_zone_to<R: Runtime>(_: R, slots: &ZoneSlots, value: &[u8]) {
    let words = seen(value);
    let last = &slots.data.seen;
    if words[0] != 0 && last.iter().zip(words).all(|(a, b)| a.load(Ordering::Relaxed) == b) {
        return;
    }
    match calendar::parse_tz(value, R::LEGACY) {
        Some((z, std, dst)) => {
            let bias = slots.dstbias.load(Ordering::Relaxed);
            store(slots, &Zone { dstbias: i64::from(bias), ..z });
            if R::LEGACY {
                slots.daylight.store(value[dst.clone()].first().map_or(0, |&c| i32::from(c)), Ordering::Relaxed);
            }
            set_name(slots.data, 0, &value[..std]);
            set_name(slots.data, 1, &value[dst]);
        }
        None => from_os(slots),
    }
    for (word, new) in last.iter().zip(words) {
        word.store(new, Ordering::Relaxed);
    }
    slots.data.set.store(true, Ordering::Release);
}

/// `_tzname`'s two pointers.
fn name_slots(slots: &ZoneSlots) {
    for (i, slot) in slots.tzname.iter().enumerate() {
        slot.store(name_ptr(slots.data, i).cast());
    }
}

/// The names of Learn's default zone, PST8PDT, until `_tzset` runs.
fn default_names(slots: &ZoneSlots) {
    if slots.tzname[0].load().is_null() {
        set_name(slots.data, 0, b"PST");
        set_name(slots.data, 1, b"PDT");
        name_slots(slots);
    }
}

/// `__tzname`: `_tzname`, two pointers.
pub fn tzname_in(st: impl Runtime) -> GuestPtr<GuestPtr<u8>> {
    let slots = st.zone_slots();
    let _held = hold(slots.lock);
    default_names(&slots);
    slots.tzname[0].ptr()
}

/// A copy of the name of standard time (0) or daylight time (1).
pub fn zone_name_in(st: impl Runtime, i: usize) -> ZoneName {
    let slots = st.zone_slots();
    let _held = hold(slots.lock);
    default_names(&slots);
    name_ptr(slots.data, i).read()
}

/// The `_s` conversions: `EINVAL` for a NULL pointer (with the handler)
/// or a time outside the range (without), the fields then all -1
/// ("localtime_s", "gmtime_s", Microsoft Learn), in `st` (D154).
fn convert_s<T: Time>(st: impl Runtime, dst: GuestPtr<Tm>, src: GuestPtr<T>, f: impl FnOnce(i64) -> Option<Tm>) -> i32 {
    if dst.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    if src.is_null() {
        dst.write(Tm::INVALID);
        return invalid::fail_in(st, EINVAL);
    }
    match f(src.read().seconds()) {
        Some(tm) => {
            dst.write(tm);
            0
        }
        None => {
            dst.write(Tm::INVALID);
            errno::set_in(st, EINVAL);
            EINVAL
        }
    }
}

/// The plain conversions: the thread's `tm`, or NULL with `EINVAL` (a NULL
/// or negative time is an invalid parameter; a time past year 3000 is not),
/// in `st` (D154): `st`'s own `tm` of the thread (D888, r1
/// `buffers-gmtime-*`) and its errors.
fn convert_in<T: Time>(st: impl Runtime, src: GuestPtr<T>, f: impl FnOnce(i64) -> Option<Tm>) -> GuestPtr<Tm> {
    let Some(t) = time_at(src) else { return invalid::fail_in(st, GuestPtr::null()) };
    match f(t) {
        Some(tm) => {
            let out = st.tm_buf();
            out.write(tm);
            out
        }
        None => {
            errno::set_in(st, EINVAL);
            GuestPtr::null()
        }
    }
}

/// `_gmtime64` and `_gmtime32`. msvcrt converts a time shortly before 1970 too
/// (native run 52106714478 shows it for -1; that the limit is 12 hours, the
/// widest zone's, is inferred; D1418).
pub fn gmtime_in<R: Runtime, T: Time>(st: R, src: GuestPtr<T>) -> GuestPtr<Tm> {
    if R::LEGACY && !src.is_null() {
        let t = src.read().seconds();
        if (-HALF_DAY..0).contains(&t) {
            let out = st.tm_buf();
            out.write(calendar::breakdown(t));
            return out;
        }
    }
    convert_in(st, src, calendar::gmtime)
}

pub fn gmtime_s_in<T: Time>(st: impl Runtime, dst: GuestPtr<Tm>, src: GuestPtr<T>) -> i32 {
    convert_s(st, dst, src, calendar::gmtime)
}

pub fn localtime_in<T: Time>(st: impl Runtime, src: GuestPtr<T>) -> GuestPtr<Tm> {
    let z = zone_in(st);
    convert_in(st, src, |t| calendar::localtime(t, &z))
}

pub fn localtime_s_in<T: Time>(st: impl Runtime, dst: GuestPtr<Tm>, src: GuestPtr<T>) -> i32 {
    let z = zone_in(st);
    convert_s(st, dst, src, |t| calendar::localtime(t, &z))
}

/// `mktime` and `_mkgmtime`: the time, with the caller's `tm` normalized;
/// -1 with `EINVAL` outside the range (the `tm` is then unchanged), in
/// `st` (D154).
fn make(st: impl Runtime, tm: GuestPtr<Tm>, max: i64, f: impl FnOnce(&Tm) -> Option<(i64, Tm)>) -> i64 {
    if tm.is_null() {
        return invalid::fail_in(st, -1);
    }
    match f(&tm.read()).filter(|&(t, _)| t <= max) {
        Some((t, n)) => {
            tm.write(n);
            t
        }
        None => {
            errno::set_in(st, EINVAL);
            -1
        }
    }
}

pub fn mktime64_in(st: impl Runtime, tm: GuestPtr<Tm>) -> i64 {
    let z = zone_in(st);
    make(st, tm, MAX_TIME64, |t| calendar::mktime(t, &z))
}

pub fn difftime64_in(st: impl Runtime, end: i64, start: i64) -> f64 {
    if end < 0 || start < 0 {
        return invalid::fail_in(st, 0.0);
    }
    (end - start) as f64
}

/// msvcrt's goes past [`MAX_TIME32`] (native run 52106714478 shows one second; that
/// it goes to the type's end is inferred; D1418).
pub fn mktime32_in<R: Runtime>(st: R, tm: GuestPtr<Tm>) -> i32 {
    let z = zone_in(st);
    let max = if R::LEGACY { i64::from(i32::MAX) } else { MAX_TIME32 };
    make(st, tm, max, |t| calendar::mktime(t, &z)) as i32
}

pub fn mkgmtime32_in(st: impl Runtime, tm: GuestPtr<Tm>) -> i32 {
    make(st, tm, MAX_TIME32, calendar::mkgmtime) as i32
}

pub fn difftime32_in(st: impl Runtime, end: i32, start: i32) -> f64 {
    difftime64_in(st, i64::from(end), i64::from(start))
}

/// The local `tm` of the time `t` in `st`'s zone, or `None` past the
/// width's last time (D893: 23:59:59 January 18, 2038, or December 31,
/// 3000, UTC; Learn "ctime, ...").
fn ctime_tm<T: Time>(st: impl Runtime, t: i64) -> Option<Tm> {
    if t > T::LAST {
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
pub fn ctime_s_in<U: Unit, T: Time>(st: impl Runtime, out: GuestPtr<U>, n: usize, src: GuestPtr<T>) -> i32 {
    if out.is_null() || n == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let Some(t) = time_at(src).filter(|_| n >= 26) else {
        out.write(U::NUL);
        return invalid::fail_in(st, EINVAL);
    };
    let Some(mut tm) = ctime_tm::<T>(st, t) else {
        out.write(U::NUL);
        errno::set_in(st, EINVAL);
        return EINVAL;
    };
    asctime_s_in(st, out, n, GuestPtr::of(&mut tm))
}

/// The local time at `src` in the thread's `tm`, for `_ctime32` and the wide
/// forms (D893). A NULL or negative time is an invalid parameter (NULL,
/// `EINVAL`); past the width's range NULL with `EINVAL`, no handler.
fn ctime_tm_buf<T: Time>(st: impl Runtime, src: GuestPtr<T>) -> GuestPtr<Tm> {
    let Some(t) = time_at(src) else { return invalid::fail_in(st, GuestPtr::null()) };
    let Some(tm) = ctime_tm::<T>(st, t) else {
        errno::set_in(st, EINVAL);
        return GuestPtr::null();
    };
    let out = st.tm_buf();
    out.write(tm);
    out
}

/// `_wctime64` and `_wctime32` (D893): `_wasctime(_localtime64(t))`, as
/// `_ctime64` is, so they share the state's thread `tm` and `_wasctime`
/// buffer.
pub fn wctime_in<T: Time>(st: impl Runtime, src: GuestPtr<T>) -> GuestPtr<u16> {
    let tm = ctime_tm_buf(st, src);
    if tm.is_null() { GuestPtr::null() } else { wasctime_in(st, tm) }
}

/// ucrtbase's `_Gettnames` block: 43 narrow string pointers, a word holding 1, 43
/// wide string pointers and a pointer to the wide locale name, then the
/// strings (D897, r3 `timenames-*-gettnames-p-*`).
#[repr(C)]
pub struct TimeNames {
    /// Both runtimes' blocks begin with these.
    narrow: [GuestPtr<u8>; 43],
    /// 1 in every block r3 shows (its meaning is not observed).
    one: usize,
    wide: [GuestPtr<u16>; 43],
    locale: GuestPtr<u16>,
}
const _: () = assert!(size_of::<TimeNames>() == 88 * PTR_BYTES as usize);

/// The wide locale name every block carries, "C" included (r3
/// `timenames-C-gettnames-p-696 1494 w en-US`).
const TNAMES_LOCALE: &[u8] = b"en-US";

/// msvcrt's `_Gettnames` block, then the narrow strings (native run
/// 51923981536, `[tnames]`; the names of the three numbers are inferred).
#[repr(C)]
struct LegacyNames {
    narrow: [GuestPtr<u8>; 43],
    /// The language of the names, 0x409 for "C" too.
    language: u32,
    /// `CAL_GREGORIAN`.
    calendar: u32,
    /// 1 in the run's blocks.
    users: u32,
    /// Into the runtime's own tables, not the block.
    wide: [GuestPtr<u16>; 43],
}
const _: () = assert!(size_of::<LegacyNames>() == if PTR_BYTES == 8 { 0x2c0 } else { 0x164 });

/// The texts msvcrt's wide pointers point to.
static WIDE_C: [u16; calendar::names_units(TimeLocale::C)] = calendar::wide_names(TimeLocale::C);
static WIDE_ENGLISH_US: [u16; calendar::names_units(TimeLocale::EnglishUs)] =
    calendar::wide_names(TimeLocale::EnglishUs);

/// `s` and its NUL at `at`; the address after it.
fn put_name<U: Unit>(at: GuestPtr<U>, s: &[u8]) -> GuestPtr<U> {
    put_ascii(at, s);
    at.add(s.len()).write(U::NUL);
    at.add(s.len() + 1)
}

/// The `_Gettnames` block of `st`'s `LC_TIME` locale, in a block `malloc`
/// gives in `st` (freed with `free`, as the MSVC STL does): the layout r3
/// shows, its size exactly its end (r3 `-gettnames-size 1506` for "C",
/// 1508 for en-US); msvcrt's is [`LegacyNames`]. NULL when it cannot be
/// allocated.
pub fn gettnames_in<R: Runtime>(st: R) -> GuestPtr<TimeNames> {
    let locale = st.time_locale(GuestPtr::null());
    if R::LEGACY {
        return legacy_gettnames(st, locale).cast();
    }
    let names = calendar::time_names(locale);
    let units = calendar::names_units(locale);
    let wide_at = (size_of::<TimeNames>() + units).next_multiple_of(2);
    let start = st.alloc(wide_at + 2 * (units + TNAMES_LOCALE.len() + 1), false);
    let block: GuestPtr<TimeNames> = start.cast();
    if block.is_null() {
        return block;
    }
    let (narrow, wide) = (field!(block, TimeNames.narrow).cast(), field!(block, TimeNames.wide).cast());
    let mut at = start.add(size_of::<TimeNames>());
    let mut wide_text: GuestPtr<u16> = start.add(wide_at).cast();
    for (i, n) in names.iter().enumerate() {
        narrow.add(i).write(at);
        at = put_name(at, n.as_bytes());
        wide.add(i).write(wide_text);
        wide_text = put_name(wide_text, n.as_bytes());
    }
    field!(block, TimeNames.one).write(1);
    field!(block, TimeNames.locale).write(wide_text);
    put_name(wide_text, TNAMES_LOCALE);
    block
}

/// msvcrt's block: the narrow texts in [`calendar::paired`]'s order, the last
/// ending it.
fn legacy_gettnames(st: impl Runtime, locale: TimeLocale) -> GuestPtr<LegacyNames> {
    let names = calendar::time_names(locale);
    let head = size_of::<LegacyNames>();
    let start = st.alloc(head + calendar::names_units(locale), false);
    let block: GuestPtr<LegacyNames> = start.cast();
    if block.is_null() {
        return block;
    }
    let narrow = field!(block, LegacyNames.narrow).cast();
    let mut at = start.add(head);
    for i in (0..names.len()).map(calendar::paired) {
        narrow.add(i).write(at);
        at = put_name(at, names[i].as_bytes());
    }
    field!(block, LegacyNames.language).write(0x409);
    field!(block, LegacyNames.calendar).write(1);
    field!(block, LegacyNames.users).write(1);
    let wide = field!(block, LegacyNames.wide).cast();
    let mut text = match locale {
        TimeLocale::C => ptr::start_of(&WIDE_C),
        TimeLocale::EnglishUs => ptr::start_of(&WIDE_ENGLISH_US),
    };
    for (i, n) in names.iter().enumerate() {
        wide.add(i).write(text);
        text = text.add(n.len() + 1);
    }
    block
}

/// `_Getdays` (`months` false) or `_Getmonths` in `st`'s `LC_TIME` locale:
/// the names text ([`calendar::names_text`]) in a block `malloc` gives in
/// `st`; NULL when it cannot be allocated. Every `LC_TIME`
/// locale of minwine names days and months in English, as "C" and en-US
/// do on Windows (r3 `timenames-C-getdays`, `-en-US-getdays`).
fn names_in<U: Unit>(st: impl Runtime, months: bool) -> GuestPtr<U> {
    let mut text = [0u8; 256];
    let n = calendar::names_text(months, &mut text);
    let block = st.alloc(size_of::<U>() * (n + 1), false).cast();
    if !block.is_null() {
        put_ascii(block, &text[..=n]);
    }
    block
}

pub fn getdays_in<U: Unit>(st: impl Runtime) -> GuestPtr<U> {
    names_in(st, false)
}

pub fn getmonths_in<U: Unit>(st: impl Runtime) -> GuestPtr<U> {
    names_in(st, true)
}

/// The narrow names and pictures of the `_Gettnames` block at `tnames`, which
/// are first in both runtimes' layouts, or `None` for NULL: then the calling
/// state's locale (r3 `timenames-*-strftime-null`, `-block-*`). `_Wcsftime`
/// reads the narrow ones too.
fn block_names(tnames: GuestPtr<TimeNames>) -> Option<calendar::Names<'static>> {
    let name = |at: GuestPtr<u8>| if at.is_null() { &[][..] } else { cstr(at) };
    (!tnames.is_null()).then(|| field!(tnames, TimeNames.narrow).read().map(name))
}

pub fn strftime_names_in(
    st: impl Runtime,
    buf: GuestPtr<u8>,
    size: usize,
    format: GuestPtr<u8>,
    tm: GuestPtr<Tm>,
    tnames: GuestPtr<TimeNames>,
) -> usize {
    ftime_tl(st, buf, size, format, tm, st.time_locale(GuestPtr::null()), block_names(tnames).as_ref())
}

pub fn wcsftime_names_in(
    st: impl Runtime,
    buf: GuestPtr<u16>,
    size: usize,
    format: GuestPtr<u16>,
    tm: GuestPtr<Tm>,
    tnames: GuestPtr<TimeNames>,
) -> usize {
    wcsftime_tl(st, buf, size, format, tm, st.time_locale(GuestPtr::null()), block_names(tnames).as_ref())
}

/// `asctime`'s text into `out`, a failure reported in `st` (D154). The older
/// runtime writes the day with a leading zero, not a blank (Learn, "asctime",
/// Visual Studio 2012 and today).
pub fn asctime_s_in<R: Runtime, U: Unit>(st: R, out: GuestPtr<U>, cap: usize, src: GuestPtr<Tm>) -> i32 {
    if !out.is_null() && cap != 0 {
        out.write(U::NUL);
    }
    if out.is_null() || cap < 26 || src.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    let Some(mut text) = calendar::asctime(&src.read(), R::LEGACY) else {
        return invalid::fail_in(st, EINVAL);
    };
    if R::LEGACY_DATES && text[8] == b' ' {
        text[8] = b'0';
    }
    put_ascii(out, &text);
    0
}

/// `asctime` into `out`, 26 units of the thread's.
fn asctime_buf<U: Unit>(st: impl Runtime, out: GuestPtr<U>, src: GuestPtr<Tm>) -> GuestPtr<U> {
    if asctime_s_in(st, out, 26, src) != 0 { GuestPtr::null() } else { out }
}

pub fn asctime_in(st: impl Runtime, src: GuestPtr<Tm>) -> GuestPtr<u8> {
    asctime_buf(st, st.asctime_buf(), src)
}

pub fn wasctime_in(st: impl Runtime, src: GuestPtr<Tm>) -> GuestPtr<u16> {
    asctime_buf(st, st.wasctime_buf(), src)
}

/// `_mkgmtime64`: no time zone is read.
pub fn mkgmtime64_in(st: impl Runtime, tm: GuestPtr<Tm>) -> i64 {
    make(st, tm, MAX_TIME64, calendar::mkgmtime)
}

/// `_ctime64` (D796), Learn "ctime, ...": `asctime(_localtime64(sourceTime))`,
/// so it shares the thread's `tm` with `gmtime` and `localtime` and its text
/// buffer with `asctime`. A NULL or negative time is an invalid parameter
/// (NULL, `EINVAL`); a time past 23:59:59 December 31, 3000 UTC is NULL with
/// `EINVAL` without the handler, as `_localtime64` reports it.
pub fn ctime64_in(st: impl Runtime, src: GuestPtr<i64>) -> GuestPtr<u8> {
    let tm = localtime_in(st, src);
    if tm.is_null() { GuestPtr::null() } else { asctime_in(st, tm) }
}

/// `_ctime32` (D1030): as [`ctime64_in`] for a `__time32_t`; past 23:59:59
/// January 18, 2038 UTC NULL with `EINVAL`, no handler (Learn "ctime, ...", as
/// `_wctime32`, D893).
pub fn ctime32_in(st: impl Runtime, src: GuestPtr<i32>) -> GuestPtr<u8> {
    let tm = ctime_tm_buf(st, src);
    if tm.is_null() { GuestPtr::null() } else { asctime_in(st, tm) }
}
