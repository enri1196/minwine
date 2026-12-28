//! Time (D53): the clocks of `KUSER_SHARED_DATA`, the precise system
//! time and the performance counter, calendar conversions, and the time
//! zone, which is always UTC ("Coordinated Universal Time", as Windows
//! names it; the host's zone is never exposed).

use guest_common::field;
use nt_types::abi::{
    DynamicTimeZoneInformation, FileTime, KSystemTime, KuserSharedData, SystemTime, TimeZoneInformation,
};
use rtl::time::{self as rt, TimeFields};

use crate::answer::{PRIVILEGE_NOT_HELD, R, Win32, boolean, check};
use crate::nt::imports as ntdll;
use crate::ptr::{self, GuestPtr};

type Zone = GuestPtr<TimeZoneInformation>;
type DynamicZone = GuestPtr<DynamicTimeZoneInformation>;

/// A `KSYSTEM_TIME` of `KUSER_SHARED_DATA`: `High1Time`, `LowPart`,
/// `High2Time`, until the two highs agree.
fn ksystem_time(t: GuestPtr<KSystemTime>) -> u64 {
    loop {
        let high = field!(t, KSystemTime.high1_time).cast::<u32>().load();
        let low = field!(t, KSystemTime.low_part).cast::<u32>().load();
        if high == field!(t, KSystemTime.high2_time).cast::<u32>().load() {
            return u64::from(high) << 32 | u64::from(low);
        }
    }
}

fn system_time() -> i64 {
    ksystem_time(field!(ptr::kuser_shared_data(), KuserSharedData.system_time)) as i64
}

/// The ticks of a `FILETIME`, in one read and one write.
fn ticks(at: GuestPtr<FileTime>) -> i64 {
    at.cast::<i64>().read()
}

fn put(at: GuestPtr<FileTime>, ticks: i64) {
    at.cast::<i64>().write(ticks);
}

/// The calendar's fields of `ticks`; `ERROR_INVALID_PARAMETER` where it has none.
fn fields(ticks: i64) -> R<TimeFields> {
    rt::to_fields(ticks).ok_or(Win32::INVALID_PARAMETER)
}

fn of_fields(fields: &TimeFields) -> R<i64> {
    rt::from_fields(fields).ok_or(Win32::INVALID_PARAMETER)
}

/// `void GetSystemTimeAsFileTime(LPFILETIME lpSystemTimeAsFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimeAsFileTime(out: GuestPtr<FileTime>) {
    put(out, system_time());
}

/// `void GetSystemTimePreciseAsFileTime(LPFILETIME lpSystemTimeAsFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimePreciseAsFileTime(out: GuestPtr<FileTime>) {
    put(out, ntdll::RtlGetSystemTimePrecise() as i64);
}

/// `void GetSystemTime(LPSYSTEMTIME lpSystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTime(out: GuestPtr<SystemTime>) {
    out.write(SystemTime::from_fields(&rt::to_fields(system_time()).unwrap_or_default()));
}

/// `void GetLocalTime(LPSYSTEMTIME lpSystemTime)`: UTC.
#[unsafe(no_mangle)]
pub extern "system" fn GetLocalTime(out: GuestPtr<SystemTime>) {
    GetSystemTime(out)
}

/// `BOOL SetSystemTime(const SYSTEMTIME *lpSystemTime)`: not the guest's to set.
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemTime(_time: GuestPtr<SystemTime>) -> u32 {
    boolean(Err(PRIVILEGE_NOT_HELD))
}

/// `BOOL SetLocalTime(const SYSTEMTIME *lpSystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn SetLocalTime(_time: GuestPtr<SystemTime>) -> u32 {
    boolean(Err(PRIVILEGE_NOT_HELD))
}

/// `DWORD GetTickCount(void)`: milliseconds since process start (D53).
#[unsafe(no_mangle)]
pub extern "system" fn GetTickCount() -> u32 {
    ntdll::NtGetTickCount()
}

/// `ULONGLONG GetTickCount64(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTickCount64() -> u64 {
    let ticks = ksystem_time(field!(ptr::kuser_shared_data(), KuserSharedData.tick_count));
    let multiplier = field!(ptr::kuser_shared_data(), KuserSharedData.tick_count_multiplier).read();
    ((u128::from(ticks) * u128::from(multiplier)) >> 24) as u64
}

/// `BOOL QueryPerformanceCounter(LARGE_INTEGER *lpPerformanceCount)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryPerformanceCounter(counter: GuestPtr<u64>) -> u32 {
    // As on Windows, ntdll's user-mode counter (D109). A null or misaligned
    // pointer keeps NtQueryPerformanceCounter's status as the last error.
    if counter.is_null() || !counter.addr().is_multiple_of(4) {
        return boolean(check(ntdll::NtQueryPerformanceCounter(counter, GuestPtr::null())));
    }
    ntdll::RtlQueryPerformanceCounter(counter);
    1
}

/// `BOOL QueryPerformanceFrequency(LARGE_INTEGER *lpFrequency)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryPerformanceFrequency(frequency: GuestPtr<u64>) -> u32 {
    frequency.write(field!(ptr::kuser_shared_data(), KuserSharedData.qpc_frequency).read());
    1
}

/// `BOOL QueryUnbiasedInterruptTime(PULONGLONG UnbiasedTime)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryUnbiasedInterruptTime(time: GuestPtr<u64>) -> u32 {
    let told = ntdll::RtlQueryUnbiasedInterruptTime(time) != 0;
    boolean(if told { Ok(()) } else { Err(Win32::INVALID_PARAMETER) })
}

/// `BOOL GetSystemTimeAdjustment(PDWORD lpTimeAdjustment, PDWORD lpTimeIncrement,
/// PBOOL lpTimeAdjustmentDisabled)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimeAdjustment(
    adjustment: GuestPtr<u32>,
    increment: GuestPtr<u32>,
    disabled: GuestPtr<u32>,
) -> u32 {
    adjustment.write(KuserSharedData::TIME_INCREMENT as u32);
    increment.write(KuserSharedData::TIME_INCREMENT as u32);
    disabled.write(1);
    1
}

/// `BOOL FileTimeToSystemTime(const FILETIME *lpFileTime, LPSYSTEMTIME lpSystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn FileTimeToSystemTime(time: GuestPtr<FileTime>, out: GuestPtr<SystemTime>) -> u32 {
    boolean(fields(ticks(time)).map(|fields| out.write(SystemTime::from_fields(&fields))))
}

/// `BOOL SystemTimeToFileTime(const SYSTEMTIME *lpSystemTime, LPFILETIME lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn SystemTimeToFileTime(time: GuestPtr<SystemTime>, out: GuestPtr<FileTime>) -> u32 {
    boolean(of_fields(&time.read().fields()).map(|ticks| put(out, ticks)))
}

/// `BOOL FileTimeToLocalFileTime(const FILETIME *lpFileTime, LPFILETIME lpLocalFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn FileTimeToLocalFileTime(time: GuestPtr<FileTime>, local: GuestPtr<FileTime>) -> u32 {
    put(local, ticks(time));
    1
}

/// `BOOL LocalFileTimeToFileTime(const FILETIME *lpLocalFileTime, LPFILETIME lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn LocalFileTimeToFileTime(local: GuestPtr<FileTime>, time: GuestPtr<FileTime>) -> u32 {
    put(time, ticks(local));
    1
}

/// `BOOL LocalFileTimeToLocalSystemTime(const TIME_ZONE_INFORMATION *timeZoneInformation,
/// const FILETIME *localFileTime, SYSTEMTIME *localSystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn LocalFileTimeToLocalSystemTime(
    _zone: Zone,
    time: GuestPtr<FileTime>,
    out: GuestPtr<SystemTime>,
) -> u32 {
    FileTimeToSystemTime(time, out)
}

/// `BOOL LocalSystemTimeToLocalFileTime(const TIME_ZONE_INFORMATION *timeZoneInformation,
/// const SYSTEMTIME *localSystemTime, FILETIME *localFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn LocalSystemTimeToLocalFileTime(
    _zone: Zone,
    time: GuestPtr<SystemTime>,
    out: GuestPtr<FileTime>,
) -> u32 {
    SystemTimeToFileTime(time, out)
}

/// `LONG CompareFileTime(const FILETIME *lpFileTime1, const FILETIME *lpFileTime2)`
#[unsafe(no_mangle)]
pub extern "system" fn CompareFileTime(a: GuestPtr<FileTime>, b: GuestPtr<FileTime>) -> i32 {
    // As unsigned numbers.
    (ticks(a) as u64).cmp(&(ticks(b) as u64)) as i32
}

/// `BOOL DosDateTimeToFileTime(WORD wFatDate, WORD wFatTime, LPFILETIME lpFileTime)`
#[unsafe(no_mangle)]
pub extern "system" fn DosDateTimeToFileTime(date: u16, time: u16, out: GuestPtr<FileTime>) -> u32 {
    let fields = TimeFields {
        year: 1980 + (date >> 9),
        month: (date >> 5) & 0xF,
        day: date & 0x1F,
        hour: time >> 11,
        minute: (time >> 5) & 0x3F,
        second: 2 * (time & 0x1F),
        milliseconds: 0,
        weekday: 0,
    };
    boolean(of_fields(&fields).map(|ticks| put(out, ticks)))
}

/// `BOOL FileTimeToDosDateTime(const FILETIME *lpFileTime, LPWORD lpFatDate, LPWORD lpFatTime)`:
/// 1980 to 2107 only.
#[unsafe(no_mangle)]
pub extern "system" fn FileTimeToDosDateTime(
    file_time: GuestPtr<FileTime>,
    date: GuestPtr<u16>,
    time: GuestPtr<u16>,
) -> u32 {
    let there = fields(ticks(file_time))
        .and_then(|f| if (1980..=2107).contains(&f.year) { Ok(f) } else { Err(Win32::INVALID_PARAMETER) });
    boolean(there.map(|f| {
        date.write((f.year - 1980) << 9 | f.month << 5 | f.day);
        time.write(f.hour << 11 | f.minute << 5 | (f.second / 2));
    }))
}

/// `TIME_ZONE_ID_UNKNOWN`: no daylight saving time.
const TIME_ZONE_ID_UNKNOWN: u32 = 0;

/// `DWORD GetTimeZoneInformation(LPTIME_ZONE_INFORMATION lpTimeZoneInformation)`:
/// ntdll's, which is always UTC.
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeZoneInformation(zone: Zone) -> u32 {
    ntdll::RtlQueryTimeZoneInformation(zone);
    TIME_ZONE_ID_UNKNOWN
}

/// `DWORD GetDynamicTimeZoneInformation(PDYNAMIC_TIME_ZONE_INFORMATION pTimeZoneInformation)`:
/// key `UTC`.
#[unsafe(no_mangle)]
pub extern "system" fn GetDynamicTimeZoneInformation(zone: DynamicZone) -> u32 {
    ntdll::RtlQueryDynamicTimeZoneInformation(zone);
    TIME_ZONE_ID_UNKNOWN
}

/// `BOOL GetTimeZoneInformationForYear(USHORT wYear, PDYNAMIC_TIME_ZONE_INFORMATION pdtzi,
/// LPTIME_ZONE_INFORMATION ptzi)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeZoneInformationForYear(_year: u16, _from: DynamicZone, zone: Zone) -> u32 {
    boolean(check(ntdll::RtlQueryTimeZoneInformation(zone)))
}

/// `BOOL SetTimeZoneInformation(const TIME_ZONE_INFORMATION *lpTimeZoneInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn SetTimeZoneInformation(zone: Zone) -> u32 {
    boolean(check(ntdll::RtlSetTimeZoneInformation(zone)))
}

/// `BOOL SetDynamicTimeZoneInformation(const DYNAMIC_TIME_ZONE_INFORMATION *lpTimeZoneInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn SetDynamicTimeZoneInformation(zone: DynamicZone) -> u32 {
    boolean(check(ntdll::RtlSetDynamicTimeZoneInformation(zone)))
}

/// The bias of a zone (NULL: the current one, UTC): `Bias + StandardBias`, in
/// minutes. Daylight saving rules are not applied.
fn bias(zone: Zone) -> i64 {
    if zone.is_null() {
        return 0;
    }
    let (bias, standard) = (field!(zone, TimeZoneInformation.bias), field!(zone, TimeZoneInformation.standard_bias));
    i64::from(bias.read()) + i64::from(standard.read())
}

/// Write at `to` the time at `from`, `minutes` later.
fn shift(from: GuestPtr<SystemTime>, to: GuestPtr<SystemTime>, minutes: i64) -> u32 {
    let shifted = || {
        let by = minutes * 60 * rt::TICKS_PER_SECOND;
        let ticks = of_fields(&from.read().fields())?.checked_add(by).ok_or(Win32::INVALID_PARAMETER)?;
        to.write(SystemTime::from_fields(&fields(ticks)?));
        Ok(())
    };
    boolean(shifted())
}

/// `BOOL SystemTimeToTzSpecificLocalTime(const TIME_ZONE_INFORMATION *lpTimeZoneInformation,
/// const SYSTEMTIME *lpUniversalTime, LPSYSTEMTIME lpLocalTime)`
#[unsafe(no_mangle)]
pub extern "system" fn SystemTimeToTzSpecificLocalTime(
    zone: Zone,
    utc: GuestPtr<SystemTime>,
    local: GuestPtr<SystemTime>,
) -> u32 {
    shift(utc, local, -bias(zone))
}

/// `BOOL SystemTimeToTzSpecificLocalTimeEx(const DYNAMIC_TIME_ZONE_INFORMATION *, ...)`
#[unsafe(no_mangle)]
pub extern "system" fn SystemTimeToTzSpecificLocalTimeEx(
    zone: DynamicZone,
    utc: GuestPtr<SystemTime>,
    local: GuestPtr<SystemTime>,
) -> u32 {
    shift(utc, local, -bias(zone.cast()))
}

/// `BOOL TzSpecificLocalTimeToSystemTime(const TIME_ZONE_INFORMATION *lpTimeZoneInformation,
/// const SYSTEMTIME *lpLocalTime, LPSYSTEMTIME lpUniversalTime)`
#[unsafe(no_mangle)]
pub extern "system" fn TzSpecificLocalTimeToSystemTime(
    zone: Zone,
    local: GuestPtr<SystemTime>,
    utc: GuestPtr<SystemTime>,
) -> u32 {
    shift(local, utc, bias(zone))
}

/// `BOOL TzSpecificLocalTimeToSystemTimeEx(...)`
#[unsafe(no_mangle)]
pub extern "system" fn TzSpecificLocalTimeToSystemTimeEx(
    zone: DynamicZone,
    local: GuestPtr<SystemTime>,
    utc: GuestPtr<SystemTime>,
) -> u32 {
    shift(local, utc, bias(zone.cast()))
}

/// `BOOLEAN IsTimeZoneRedirectionEnabled(void)`
#[unsafe(no_mangle)]
pub extern "system" fn IsTimeZoneRedirectionEnabled() -> u8 {
    0
}
