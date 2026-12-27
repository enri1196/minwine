//! msvcrt's time (D177, D178, D1329): `crt_text::clock` and `crt_text::time`,
//! which ucrtbase uses too, over msvcrt's own zone, `TZ` and buffers.
//!
//! `_timezone`, `_daylight`, `_dstbias` and `_tzname` are data a program reads
//! and writes. They hold Pacific time, Learn's default, until `_tzset` runs;
//! `localtime`, `mktime` and their kin run it once if the program did not.
//!
//! The names without a width (`time`, `ctime`, `mktime`, ...) have a 64-bit
//! `time_t` in the 64-bit DLL and a 32-bit one in the 32-bit DLL: programs of
//! before Visual Studio 2005 know no other, and the headers of mingw-w64 make
//! the same difference.

use core::sync::atomic::AtomicI32;

use crt::abi::{Timeb32, Timeb64};
use crt::calendar::Tm;
use crt_text::clock::*;
use crt_text::time::*;
use guest_common::atomic::Atomic;
use guest_common::ptr::GuestPtr;

use crate::text::Vc;

/// `long _timezone`: seconds from local standard time to UTC.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _timezone: AtomicI32 = AtomicI32::new(28_800);
/// `int _daylight`: whether the zone has daylight time.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _daylight: AtomicI32 = AtomicI32::new(1);
/// `long _dstbias`: seconds daylight time adds to `_timezone`.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _dstbias: AtomicI32 = AtomicI32::new(-3600);
/// `char *_tzname[2]`: the names of standard and daylight time.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _tzname: [Atomic<GuestPtr<u8>>; 2] = [const { Atomic::zero() }; 2];

static ZONE: ZoneData = ZoneData::new();

/// The variables of msvcrt's zone.
pub fn slots() -> ZoneSlots {
    ZoneSlots {
        timezone: &_timezone,
        daylight: &_daylight,
        dstbias: &_dstbias,
        tzname: &_tzname,
        data: &ZONE,
        lock: crate::lock::entry(crate::lock::TIME_LOCK),
    }
}

/// Called from `DLL_PROCESS_ATTACH`: `_tzname`'s first names.
pub fn init() {
    tzname_in(Vc);
}

text! {
    _tzset => tzset_in();
    _gmtime64 => gmtime_in(src: GuestPtr<i64>) -> GuestPtr<Tm>;
    _gmtime32 => gmtime_in(src: GuestPtr<i32>) -> GuestPtr<Tm>;
    _localtime64 => localtime_in(src: GuestPtr<i64>) -> GuestPtr<Tm>;
    _localtime32 => localtime_in(src: GuestPtr<i32>) -> GuestPtr<Tm>;
    _mktime64 => mktime64_in(tm: GuestPtr<Tm>) -> i64;
    _mktime32 => mktime32_in(tm: GuestPtr<Tm>) -> i32;
    _mkgmtime64 => mkgmtime64_in(tm: GuestPtr<Tm>) -> i64;
    _difftime32 => difftime32_in(end: i32, start: i32) -> f64;
    _ctime64 => ctime64_in(src: GuestPtr<i64>) -> GuestPtr<u8>;
    _ctime32 => ctime32_in(src: GuestPtr<i32>) -> GuestPtr<u8>;
    _wctime64 => wctime_in(src: GuestPtr<i64>) -> GuestPtr<u16>;
    _wctime32 => wctime_in(src: GuestPtr<i32>) -> GuestPtr<u16>;
    asctime => asctime_in(tm: GuestPtr<Tm>) -> GuestPtr<u8>;
    _wasctime => wasctime_in(tm: GuestPtr<Tm>) -> GuestPtr<u16>;
    _ftime64 => ftime64_in(out: GuestPtr<Timeb64>);
    _ftime32 => ftime32_in(out: GuestPtr<Timeb32>);
    _ftime64_s => ftime64_s_in(out: GuestPtr<Timeb64>) -> i32;
    _ftime32_s => ftime32_s_in(out: GuestPtr<Timeb32>) -> i32;
    _getsystime => getsystime_in(tm: GuestPtr<Tm>) -> u32;
    _setsystime => setsystime_in(tm: GuestPtr<Tm>, ms: u32) -> u32;
    strftime => strftime_in(buf: GuestPtr<u8>, size: usize, format: GuestPtr<u8>, tm: GuestPtr<Tm>) -> usize;
    _wstrdate => strdate_in(out: GuestPtr<u16>) -> GuestPtr<u16>;
    _wstrtime => strtime_in(out: GuestPtr<u16>) -> GuestPtr<u16>;
    _Getdays => getdays_in() -> GuestPtr<u8>;
    _Getmonths => getmonths_in() -> GuestPtr<u8>;
    _W_Getdays => getdays_in() -> GuestPtr<u16>;
    _W_Getmonths => getmonths_in() -> GuestPtr<u16>;
    _Gettnames => gettnames_in() -> GuestPtr<TimeNames>;
    _W_Gettnames => gettnames_in() -> GuestPtr<TimeNames>;
    _Strftime => strftime_names_in(buf: GuestPtr<u8>, size: usize, format: GuestPtr<u8>, tm: GuestPtr<Tm>, names: GuestPtr<TimeNames>) -> usize;
    _Wcsftime => wcsftime_names_in(buf: GuestPtr<u16>, size: usize, format: GuestPtr<u16>, tm: GuestPtr<Tm>, names: GuestPtr<TimeNames>) -> usize;
}

/// `__time64_t _time64(__time64_t *destTime)`
#[unsafe(no_mangle)]
pub extern "C" fn _time64(out: GuestPtr<i64>) -> i64 {
    time64_to(out)
}

/// `__time32_t _time32(__time32_t *destTime)`
#[unsafe(no_mangle)]
pub extern "C" fn _time32(out: GuestPtr<i32>) -> i32 {
    time32_to(out)
}

/// The names without a width, over the functions of `time_t`'s.
macro_rules! unsuffixed {
    ($($name:ident => $f:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)*) => {$(
        #[doc = concat!("`", stringify!($name), "`, `", stringify!($f), "` in this width.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t),*) $(-> $r)? {
            $f($($a),*)
        }
    )*};
}

#[cfg(not(target_arch = "x86"))]
unsuffixed! {
    time => _time64(out: GuestPtr<i64>) -> i64;
    ctime => _ctime64(src: GuestPtr<i64>) -> GuestPtr<u8>;
    _wctime => _wctime64(src: GuestPtr<i64>) -> GuestPtr<u16>;
    gmtime => _gmtime64(src: GuestPtr<i64>) -> GuestPtr<Tm>;
    localtime => _localtime64(src: GuestPtr<i64>) -> GuestPtr<Tm>;
    mktime => _mktime64(tm: GuestPtr<Tm>) -> i64;
    _mkgmtime => _mkgmtime64(tm: GuestPtr<Tm>) -> i64;
    _ftime => _ftime64(out: GuestPtr<Timeb64>);
    difftime => _difftime64(end: i64, start: i64) -> f64;
}

#[cfg(not(target_arch = "x86"))]
fn _difftime64(end: i64, start: i64) -> f64 {
    difftime64_in(Vc, end, start)
}

#[cfg(target_arch = "x86")]
unsuffixed! {
    time => _time32(out: GuestPtr<i32>) -> i32;
    ctime => _ctime32(src: GuestPtr<i32>) -> GuestPtr<u8>;
    _wctime => _wctime32(src: GuestPtr<i32>) -> GuestPtr<u16>;
    gmtime => _gmtime32(src: GuestPtr<i32>) -> GuestPtr<Tm>;
    localtime => _localtime32(src: GuestPtr<i32>) -> GuestPtr<Tm>;
    mktime => _mktime32(tm: GuestPtr<Tm>) -> i32;
    _mkgmtime => _mkgmtime32(tm: GuestPtr<Tm>) -> i32;
    _ftime => _ftime32(out: GuestPtr<Timeb32>);
    difftime => _difftime32(end: i32, start: i32) -> f64;
}

#[cfg(target_arch = "x86")]
fn _mkgmtime32(tm: GuestPtr<Tm>) -> i32 {
    mkgmtime32_in(Vc, tm)
}
