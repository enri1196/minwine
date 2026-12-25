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

use crt::calendar::Zone;
use crt_text::clock::{self, ZoneData, ZoneSlots, *};
use crt_text::time::*;
use guest_common::sync::AtomicPointer;
use nt_types::Ptr;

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
pub static _tzname: [AtomicPointer; 2] = [const { AtomicPointer::new(0) }; 2];

static ZONE: ZoneData = ZoneData::new();

/// The variables of msvcrt's zone.
pub fn slots() -> ZoneSlots {
    ZoneSlots { timezone: &_timezone, daylight: &_daylight, dstbias: &_dstbias, tzname: &_tzname, data: &ZONE }
}

/// Called from `DLL_PROCESS_ATTACH`: `_tzname`'s first names.
pub fn init() {
    tzname_in(Vc);
}

/// The zone, after `_tzset` if nobody ran it.
pub fn zone() -> Zone {
    zone_in(Vc)
}

/// The address of the name of standard time (0) or daylight time (1).
pub fn name_addr(i: usize) -> u64 {
    clock::name_addr(Vc, i)
}

text! {
    _tzset => tzset_in();
    _gmtime64 => gmtime64_in(src: Ptr) -> u64;
    _gmtime32 => gmtime32_in(src: Ptr) -> u64;
    _localtime64 => localtime64_in(src: Ptr) -> u64;
    _localtime32 => localtime32_in(src: Ptr) -> u64;
    _mktime64 => mktime64_in(tm: Ptr) -> i64;
    _mktime32 => mktime32_in(tm: Ptr) -> i32;
    _mkgmtime64 => mkgmtime64_in(tm: Ptr) -> i64;
    _difftime32 => difftime32_in(end: i32, start: i32) -> f64;
    _ctime64 => ctime64_in(src: Ptr) -> u64;
    _ctime32 => ctime32_in(src: Ptr) -> u64;
    _wctime64 => wctime64_in(src: Ptr) -> u64;
    _wctime32 => wctime32_in(src: Ptr) -> u64;
    asctime => asctime_in(tm: Ptr) -> u64;
    _wasctime => wasctime_in(tm: Ptr) -> u64;
    _ftime64 => ftime64_in(out: Ptr);
    _ftime32 => ftime32_in(out: Ptr);
    _ftime64_s => ftime64_s_in(out: Ptr) -> i32;
    _ftime32_s => ftime32_s_in(out: Ptr) -> i32;
    _getsystime => getsystime_in(tm: Ptr) -> u32;
    _setsystime => setsystime_in(tm: Ptr, ms: u32) -> u32;
    strftime => strftime_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr) -> u64;
    _wstrdate => wstrdate_in(out: Ptr) -> u64;
    _wstrtime => wstrtime_in(out: Ptr) -> u64;
    _Getdays => getdays_in() -> u64;
    _Getmonths => getmonths_in() -> u64;
    _W_Getdays => w_getdays_in() -> u64;
    _W_Getmonths => w_getmonths_in() -> u64;
    _Gettnames => gettnames_in() -> u64;
    _W_Gettnames => gettnames_in() -> u64;
    _Strftime => strftime_names_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr, names: Ptr) -> u64;
    _Wcsftime => wcsftime_names_in(buf: Ptr, size: Ptr, format: Ptr, tm: Ptr, names: Ptr) -> u64;
}

/// `__time64_t _time64(__time64_t *destTime)`
#[unsafe(no_mangle)]
pub extern "C" fn _time64(out: Ptr) -> i64 {
    time64_to(nt_types::wide(out))
}

/// `__time32_t _time32(__time32_t *destTime)`
#[unsafe(no_mangle)]
pub extern "C" fn _time32(out: Ptr) -> i32 {
    time32_to(nt_types::wide(out))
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
    time => _time64(out: Ptr) -> i64;
    ctime => _ctime64(src: Ptr) -> u64;
    _wctime => _wctime64(src: Ptr) -> u64;
    gmtime => _gmtime64(src: Ptr) -> u64;
    localtime => _localtime64(src: Ptr) -> u64;
    mktime => _mktime64(tm: Ptr) -> i64;
    _mkgmtime => _mkgmtime64(tm: Ptr) -> i64;
    _ftime => _ftime64(out: Ptr);
    difftime => _difftime64(end: i64, start: i64) -> f64;
}

#[cfg(not(target_arch = "x86"))]
fn _difftime64(end: i64, start: i64) -> f64 {
    difftime64_in(Vc, end, start)
}

#[cfg(target_arch = "x86")]
unsuffixed! {
    time => _time32(out: Ptr) -> i32;
    ctime => _ctime32(src: Ptr) -> u64;
    _wctime => _wctime32(src: Ptr) -> u64;
    gmtime => _gmtime32(src: Ptr) -> u64;
    localtime => _localtime32(src: Ptr) -> u64;
    mktime => _mktime32(tm: Ptr) -> i32;
    _mkgmtime => _mkgmtime32(tm: Ptr) -> i32;
    _ftime => _ftime32(out: Ptr);
    difftime => _difftime32(end: i32, start: i32) -> f64;
}

#[cfg(target_arch = "x86")]
fn _mkgmtime32(tm: Ptr) -> i32 {
    mkgmtime32_in(Vc, nt_types::wide(tm))
}
