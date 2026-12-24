//! Time (D53): the clocks of `KUSER_SHARED_DATA`, the precise system
//! time and the performance counter, calendar conversions, and the time
//! zone, which is always UTC ("Coordinated Universal Time", as Windows
//! names it; the host's zone is never exposed).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, read_u64, write_u16, write_u32, write_u64};
use nt_types::abi::{DynamicTimeZoneInformation, KSystemTime, KuserSharedData, SystemTime, TimeZoneInformation};
use rtl::time::{self as rt, TimeFields};

use crate::base::{FALSE, TRUE, err, fail};
use crate::imports;
use nt_types::Ptr;

/// A `KSYSTEM_TIME` of `KUSER_SHARED_DATA`: `High1Time`, `LowPart`,
/// `High2Time`, until the two highs agree.
fn ksystem_time(t: GuestPtr<KSystemTime>) -> u64 {
    loop {
        let h1 = ptr::read_u32_volatile(field!(t, KSystemTime.high1_time).addr());
        let lo = ptr::read_u32_volatile(field!(t, KSystemTime.low_part).addr());
        let h2 = ptr::read_u32_volatile(field!(t, KSystemTime.high2_time).addr());
        if h1 == h2 {
            return (h1 as u64) << 32 | lo as u64;
        }
    }
}

/// `void GetSystemTimeAsFileTime(LPFILETIME lpSystemTimeAsFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimeAsFileTime(ft: Ptr) {
    let ft = nt_types::wide(ft);
    write_u64(ft, ksystem_time(field!(ptr::kuser_shared_data(), KuserSharedData.system_time)));
}

/// `void GetSystemTimePreciseAsFileTime(LPFILETIME lpSystemTimeAsFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimePreciseAsFileTime(ft: Ptr) {
    let ft = nt_types::wide(ft);
    write_u64(ft, imports::RtlGetSystemTimePrecise());
}

/// Write `f` as the `SYSTEMTIME` at `st`: all 16 bytes.
fn write_systemtime(st: u64, f: &TimeFields) {
    GuestPtr::<SystemTime>::new(st).write(SystemTime::from_fields(f));
}

fn read_systemtime(st: u64) -> TimeFields {
    GuestPtr::<SystemTime>::new(st).read().fields()
}

/// `void GetSystemTime(LPSYSTEMTIME lpSystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTime(st: Ptr) {
    let st = nt_types::wide(st);
    let t = ksystem_time(field!(ptr::kuser_shared_data(), KuserSharedData.system_time)) as i64;
    write_systemtime(st, &rt::to_fields(t).unwrap_or_default());
}

/// `void GetLocalTime(LPSYSTEMTIME lpSystemTime)`: UTC.
#[unsafe(no_mangle)]
pub extern "system" fn GetLocalTime(st: Ptr) {
    let st = nt_types::wide(st);
    GetSystemTime(nt_types::narrow(st))
}

/// `BOOL SetSystemTime(const SYSTEMTIME *lpSystemTime)`: not the guest's to set.
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemTime(_st: Ptr) -> u32 {
    let _st = nt_types::wide(_st);
    fail(err::PRIVILEGE_NOT_HELD)
}

/// `BOOL SetLocalTime(const SYSTEMTIME *lpSystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn SetLocalTime(_st: Ptr) -> u32 {
    let _st = nt_types::wide(_st);
    fail(err::PRIVILEGE_NOT_HELD)
}

/// `DWORD GetTickCount(void)`: milliseconds since process start (D53).
#[unsafe(no_mangle)]
pub extern "system" fn GetTickCount() -> u32 {
    imports::NtGetTickCount()
}

/// `ULONGLONG GetTickCount64(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTickCount64() -> u64 {
    let ticks = ksystem_time(field!(ptr::kuser_shared_data(), KuserSharedData.tick_count)) as u128;
    let mul = field!(ptr::kuser_shared_data(), KuserSharedData.tick_count_multiplier).read() as u128;
    ((ticks * mul) >> 24) as u64
}

/// `BOOL QueryPerformanceCounter(LARGE_INTEGER *lpPerformanceCount)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryPerformanceCounter(counter: Ptr) -> u32 {
    let counter = nt_types::wide(counter);
    // As on Windows, ntdll's user-mode counter (D109). A null or misaligned
    // pointer keeps NtQueryPerformanceCounter's status as the last error.
    if counter == 0 || !counter.is_multiple_of(4) {
        return crate::base::bool_of(imports::NtQueryPerformanceCounter(counter, 0));
    }
    imports::RtlQueryPerformanceCounter(counter);
    TRUE
}

/// `BOOL QueryPerformanceFrequency(LARGE_INTEGER *lpFrequency)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryPerformanceFrequency(frequency: Ptr) -> u32 {
    let frequency = nt_types::wide(frequency);
    write_u64(frequency, field!(ptr::kuser_shared_data(), KuserSharedData.qpc_frequency).read());
    TRUE
}

/// `BOOL QueryUnbiasedInterruptTime(PULONGLONG UnbiasedTime)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryUnbiasedInterruptTime(t: Ptr) -> u32 {
    let t = nt_types::wide(t);
    if t == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    write_u64(t, ksystem_time(field!(ptr::kuser_shared_data(), KuserSharedData.interrupt_time)));
    TRUE
}

/// `BOOL GetSystemTimeAdjustment(PDWORD lpTimeAdjustment, PDWORD lpTimeIncrement,
/// PBOOL lpTimeAdjustmentDisabled)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimeAdjustment(adj: Ptr, incr: Ptr, disabled: Ptr) -> u32 {
    let adj = nt_types::wide(adj);
    let incr = nt_types::wide(incr);
    let disabled = nt_types::wide(disabled);
    write_u32(adj, KuserSharedData::TIME_INCREMENT as u32);
    write_u32(incr, KuserSharedData::TIME_INCREMENT as u32);
    write_u32(disabled, TRUE);
    TRUE
}

/// `BOOL FileTimeToSystemTime(const FILETIME *lpFileTime, LPSYSTEMTIME lpSystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn FileTimeToSystemTime(ft: Ptr, st: Ptr) -> u32 {
    let ft = nt_types::wide(ft);
    let st = nt_types::wide(st);
    match rt::to_fields(read_u64(ft) as i64) {
        Some(f) => {
            write_systemtime(st, &f);
            TRUE
        }
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL SystemTimeToFileTime(const SYSTEMTIME *lpSystemTime, LPFILETIME lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn SystemTimeToFileTime(st: Ptr, ft: Ptr) -> u32 {
    let st = nt_types::wide(st);
    let ft = nt_types::wide(ft);
    match rt::from_fields(&read_systemtime(st)) {
        Some(t) => {
            write_u64(ft, t as u64);
            TRUE
        }
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL FileTimeToLocalFileTime(const FILETIME *lpFileTime, LPFILETIME lpLocalFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn FileTimeToLocalFileTime(ft: Ptr, local: Ptr) -> u32 {
    let ft = nt_types::wide(ft);
    let local = nt_types::wide(local);
    write_u64(local, read_u64(ft));
    TRUE
}

/// `BOOL LocalFileTimeToFileTime(const FILETIME *lpLocalFileTime, LPFILETIME lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn LocalFileTimeToFileTime(local: Ptr, ft: Ptr) -> u32 {
    let local = nt_types::wide(local);
    let ft = nt_types::wide(ft);
    write_u64(ft, read_u64(local));
    TRUE
}

/// `BOOL LocalFileTimeToLocalSystemTime(const TIME_ZONE_INFORMATION *timeZoneInformation,
/// const FILETIME *localFileTime, SYSTEMTIME *localSystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn LocalFileTimeToLocalSystemTime(_tz: Ptr, ft: Ptr, st: Ptr) -> u32 {
    let _tz = nt_types::wide(_tz);
    let ft = nt_types::wide(ft);
    let st = nt_types::wide(st);
    FileTimeToSystemTime(nt_types::narrow(ft), nt_types::narrow(st))
}

/// `BOOL LocalSystemTimeToLocalFileTime(const TIME_ZONE_INFORMATION *timeZoneInformation,
/// const SYSTEMTIME *localSystemTime, FILETIME *localFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn LocalSystemTimeToLocalFileTime(_tz: Ptr, st: Ptr, ft: Ptr) -> u32 {
    let _tz = nt_types::wide(_tz);
    let st = nt_types::wide(st);
    let ft = nt_types::wide(ft);
    SystemTimeToFileTime(nt_types::narrow(st), nt_types::narrow(ft))
}

/// `LONG CompareFileTime(const FILETIME *lpFileTime1, const FILETIME *lpFileTime2)`
#[unsafe(no_mangle)]
pub extern "system" fn CompareFileTime(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    match read_u64(a).cmp(&read_u64(b)) {
        core::cmp::Ordering::Less => -1,
        core::cmp::Ordering::Equal => 0,
        core::cmp::Ordering::Greater => 1,
    }
}

/// `BOOL DosDateTimeToFileTime(WORD wFatDate, WORD wFatTime, LPFILETIME lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn DosDateTimeToFileTime(date: u16, time: u16, ft: Ptr) -> u32 {
    let ft = nt_types::wide(ft);
    let f = TimeFields {
        year: 1980 + (date >> 9),
        month: (date >> 5) & 0xF,
        day: date & 0x1F,
        hour: time >> 11,
        minute: (time >> 5) & 0x3F,
        second: 2 * (time & 0x1F),
        milliseconds: 0,
        weekday: 0,
    };
    match rt::from_fields(&f) {
        Some(t) => {
            write_u64(ft, t as u64);
            TRUE
        }
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `BOOL FileTimeToDosDateTime(const FILETIME *lpFileTime, LPWORD lpFatDate, LPWORD lpFatTime)`:
/// 1980 to 2107 only.
#[unsafe(no_mangle)]
pub extern "system" fn FileTimeToDosDateTime(ft: Ptr, date: Ptr, time: Ptr) -> u32 {
    let ft = nt_types::wide(ft);
    let date = nt_types::wide(date);
    let time = nt_types::wide(time);
    let Some(f) = rt::to_fields(read_u64(ft) as i64) else { return fail(err::INVALID_PARAMETER) };
    if !(1980..=2107).contains(&f.year) {
        return fail(err::INVALID_PARAMETER);
    }
    write_u16(date, (f.year - 1980) << 9 | f.month << 5 | f.day);
    write_u16(time, f.hour << 11 | f.minute << 5 | (f.second / 2));
    TRUE
}

/// "Coordinated Universal Time", the standard and daylight name of UTC,
/// zero after it.
fn utc_name() -> [u16; 32] {
    let mut name = [0; 32];
    for (d, c) in name.iter_mut().zip("Coordinated Universal Time".encode_utf16()) {
        *d = c;
    }
    name
}

/// `TIME_ZONE_INFORMATION` for UTC: bias 0, no daylight time.
fn utc() -> TimeZoneInformation {
    TimeZoneInformation { standard_name: utc_name(), daylight_name: utc_name(), ..Default::default() }
}

/// UTC's `TIME_ZONE_INFORMATION` at `tz`: all 172 bytes.
fn fill_tz(tz: u64) {
    GuestPtr::<TimeZoneInformation>::new(tz).write(utc());
}

/// `TIME_ZONE_ID_UNKNOWN`: no daylight saving time.
const TIME_ZONE_ID_UNKNOWN: u32 = 0;

/// `DWORD GetTimeZoneInformation(LPTIME_ZONE_INFORMATION lpTimeZoneInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeZoneInformation(tz: Ptr) -> u32 {
    let tz = nt_types::wide(tz);
    fill_tz(tz);
    TIME_ZONE_ID_UNKNOWN
}

/// `DWORD GetDynamicTimeZoneInformation(PDYNAMIC_TIME_ZONE_INFORMATION pTimeZoneInformation)`:
/// key `UTC`.
#[unsafe(no_mangle)]
pub extern "system" fn GetDynamicTimeZoneInformation(dtz: Ptr) -> u32 {
    let dtz = nt_types::wide(dtz);
    // All 432 bytes: UTC, the key name, the flag and the hole after it
    // zero.
    let mut key = [0u16; 128];
    for (d, c) in key.iter_mut().zip("UTC".encode_utf16()) {
        *d = c;
    }
    GuestPtr::<DynamicTimeZoneInformation>::new(dtz).write(DynamicTimeZoneInformation {
        time_zone: utc(),
        time_zone_key_name: key,
        dynamic_daylight_time_disabled: 0,
        _pad0: [0; 3],
    });
    TIME_ZONE_ID_UNKNOWN
}

/// `BOOL GetTimeZoneInformationForYear(USHORT wYear, PDYNAMIC_TIME_ZONE_INFORMATION pdtzi,
/// LPTIME_ZONE_INFORMATION ptzi)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeZoneInformationForYear(_year: u16, _dtz: Ptr, tz: Ptr) -> u32 {
    let _dtz = nt_types::wide(_dtz);
    let tz = nt_types::wide(tz);
    fill_tz(tz);
    TRUE
}

/// `BOOL SetTimeZoneInformation(const TIME_ZONE_INFORMATION *lpTimeZoneInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn SetTimeZoneInformation(_tz: Ptr) -> u32 {
    let _tz = nt_types::wide(_tz);
    fail(err::PRIVILEGE_NOT_HELD)
}

/// `BOOL SetDynamicTimeZoneInformation(const DYNAMIC_TIME_ZONE_INFORMATION *lpTimeZoneInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDynamicTimeZoneInformation(_tz: Ptr) -> u32 {
    let _tz = nt_types::wide(_tz);
    fail(err::PRIVILEGE_NOT_HELD)
}

/// Shift a `SYSTEMTIME` by `minutes`.
fn shift(src: u64, dst: u64, minutes: i64) -> u32 {
    let Some(t) = rt::from_fields(&read_systemtime(src)) else { return fail(err::INVALID_PARAMETER) };
    match rt::to_fields(t + minutes * 60 * rt::TICKS_PER_SECOND) {
        Some(f) => {
            write_systemtime(dst, &f);
            TRUE
        }
        None => fail(err::INVALID_PARAMETER),
    }
}

/// The bias of a `TIME_ZONE_INFORMATION` (NULL: the current zone, UTC):
/// `Bias + StandardBias`. Daylight saving rules are not applied.
fn bias(tz: u64) -> i64 {
    let tz = GuestPtr::<TimeZoneInformation>::new(tz);
    if tz.is_null() {
        0
    } else {
        field!(tz, TimeZoneInformation.bias).read() as i64 + field!(tz, TimeZoneInformation.standard_bias).read() as i64
    }
}

/// `BOOL SystemTimeToTzSpecificLocalTime(const TIME_ZONE_INFORMATION *lpTimeZoneInformation,
/// const SYSTEMTIME *lpUniversalTime, LPSYSTEMTIME lpLocalTime)`
#[unsafe(no_mangle)]
pub extern "system" fn SystemTimeToTzSpecificLocalTime(tz: Ptr, utc: Ptr, local: Ptr) -> u32 {
    let tz = nt_types::wide(tz);
    let utc = nt_types::wide(utc);
    let local = nt_types::wide(local);
    shift(utc, local, -bias(tz))
}

/// `BOOL SystemTimeToTzSpecificLocalTimeEx(const DYNAMIC_TIME_ZONE_INFORMATION *, ...)`
#[unsafe(no_mangle)]
pub extern "system" fn SystemTimeToTzSpecificLocalTimeEx(tz: Ptr, utc: Ptr, local: Ptr) -> u32 {
    let tz = nt_types::wide(tz);
    let utc = nt_types::wide(utc);
    let local = nt_types::wide(local);
    shift(utc, local, -bias(tz))
}

/// `BOOL TzSpecificLocalTimeToSystemTime(const TIME_ZONE_INFORMATION *lpTimeZoneInformation,
/// const SYSTEMTIME *lpLocalTime, LPSYSTEMTIME lpUniversalTime)`
#[unsafe(no_mangle)]
pub extern "system" fn TzSpecificLocalTimeToSystemTime(tz: Ptr, local: Ptr, utc: Ptr) -> u32 {
    let tz = nt_types::wide(tz);
    let local = nt_types::wide(local);
    let utc = nt_types::wide(utc);
    shift(local, utc, bias(tz))
}

/// `BOOL TzSpecificLocalTimeToSystemTimeEx(...)`
#[unsafe(no_mangle)]
pub extern "system" fn TzSpecificLocalTimeToSystemTimeEx(tz: Ptr, local: Ptr, utc: Ptr) -> u32 {
    let tz = nt_types::wide(tz);
    let local = nt_types::wide(local);
    let utc = nt_types::wide(utc);
    shift(local, utc, bias(tz))
}

/// `BOOLEAN IsTimeZoneRedirectionEnabled(void)`
#[unsafe(no_mangle)]
pub extern "system" fn IsTimeZoneRedirectionEnabled() -> u8 {
    FALSE as u8
}
