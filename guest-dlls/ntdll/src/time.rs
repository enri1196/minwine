//! Time (M4, D53): calendar fields over `rtl::time`, the performance
//! counter and the tick count. Local time is UTC: the time zone is never
//! the host's.

use nt_types::layout::{KUSER_SHARED_DATA, kuser_shared_data as kusd};
use rtl::time::{self, TimeFields};

use crate::ptr::{addr_of, read_u16, read_u32, read_u64, write_u16, write_u32, write_u64};
use crate::stubs;

/// `TIME_FIELDS { CSHORT Year, Month, Day, Hour, Minute, Second,
/// Milliseconds, Weekday; }`.
fn read_fields(p: u64) -> TimeFields {
    let f = |i: u64| read_u16(p + 2 * i);
    TimeFields {
        year: f(0),
        month: f(1),
        day: f(2),
        hour: f(3),
        minute: f(4),
        second: f(5),
        milliseconds: f(6),
        weekday: f(7),
    }
}

fn write_fields(p: u64, t: &TimeFields) {
    for (i, v) in [t.year, t.month, t.day, t.hour, t.minute, t.second, t.milliseconds, t.weekday].iter().enumerate() {
        write_u16(p + 2 * i as u64, *v);
    }
}

/// `VOID RtlTimeToTimeFields(PLARGE_INTEGER Time, PTIME_FIELDS TimeFields)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToTimeFields(t: u64, fields: u64) {
    let v = read_u64(t) as i64;
    write_fields(fields, &time::to_fields(v.max(0)).unwrap_or_default());
}

/// `BOOLEAN RtlTimeFieldsToTime(PTIME_FIELDS TimeFields, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeFieldsToTime(fields: u64, t: u64) -> u8 {
    match time::from_fields(&read_fields(fields)) {
        Some(v) => {
            write_u64(t, v as u64);
            1
        }
        None => 0,
    }
}

/// `NTSTATUS RtlSystemTimeToLocalTime(PLARGE_INTEGER SystemTime, PLARGE_INTEGER LocalTime)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSystemTimeToLocalTime(system: u64, local: u64) -> u32 {
    write_u64(local, read_u64(system));
    0
}

/// `NTSTATUS RtlLocalTimeToSystemTime(PLARGE_INTEGER LocalTime, PLARGE_INTEGER SystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocalTimeToSystemTime(local: u64, system: u64) -> u32 {
    write_u64(system, read_u64(local));
    0
}

fn to_seconds(t: u64, out: u64, epoch: i64) -> u8 {
    let secs = read_u64(t) as i64 / time::TICKS_PER_SECOND - epoch;
    match u32::try_from(secs) {
        Ok(s) => {
            write_u32(out, s);
            1
        }
        Err(_) => 0,
    }
}

/// `BOOLEAN RtlTimeToSecondsSince1970(PLARGE_INTEGER Time, PULONG ElapsedSeconds)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToSecondsSince1970(t: u64, out: u64) -> u8 {
    to_seconds(t, out, time::SECONDS_1601_TO_1970)
}

/// `BOOLEAN RtlTimeToSecondsSince1980(PLARGE_INTEGER Time, PULONG ElapsedSeconds)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToSecondsSince1980(t: u64, out: u64) -> u8 {
    to_seconds(t, out, time::SECONDS_1601_TO_1980)
}

/// `VOID RtlSecondsSince1970ToTime(ULONG ElapsedSeconds, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSecondsSince1970ToTime(secs: u32, t: u64) {
    write_u64(t, ((secs as i64 + time::SECONDS_1601_TO_1970) * time::TICKS_PER_SECOND) as u64);
}

/// `VOID RtlSecondsSince1980ToTime(ULONG ElapsedSeconds, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSecondsSince1980ToTime(secs: u32, t: u64) {
    write_u64(t, ((secs as i64 + time::SECONDS_1601_TO_1980) * time::TICKS_PER_SECOND) as u64);
}

/// `BOOLEAN RtlQueryPerformanceCounter(PLARGE_INTEGER PerformanceCounter)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryPerformanceCounter(counter: u64) -> u8 {
    (stubs::NtQueryPerformanceCounter(counter, 0) == 0) as u8
}

/// `BOOLEAN RtlQueryPerformanceFrequency(PLARGE_INTEGER PerformanceFrequency)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryPerformanceFrequency(frequency: u64) -> u8 {
    write_u64(frequency, read_u64(KUSER_SHARED_DATA + kusd::QPC_FREQUENCY as u64));
    1
}

/// A `KSYSTEM_TIME` of `KUSER_SHARED_DATA`, read as Windows does: until
/// `High1Time` and `High2Time` agree.
pub(crate) fn ksystem_time(off: usize) -> u64 {
    let at = KUSER_SHARED_DATA + off as u64;
    loop {
        let high1 = crate::ptr::read_u32_volatile(at + kusd::KSYSTEM_TIME_HIGH1 as u64);
        let low = crate::ptr::read_u32_volatile(at + kusd::KSYSTEM_TIME_LOW as u64);
        let high2 = crate::ptr::read_u32_volatile(at + kusd::KSYSTEM_TIME_HIGH2 as u64);
        if high1 == high2 {
            return (high1 as u64) << 32 | low as u64;
        }
    }
}

/// `ULONG NtGetTickCount(VOID)`: milliseconds since process start (D53),
/// `TickCount * TickCountMultiplier >> 24`.
#[unsafe(no_mangle)]
pub extern "system" fn NtGetTickCount() -> u32 {
    let ticks = ksystem_time(kusd::TICK_COUNT);
    let mul = read_u32(KUSER_SHARED_DATA + kusd::TICK_COUNT_MULTIPLIER as u64) as u128;
    ((ticks as u128 * mul) >> 24) as u32
}

/// `LONGLONG RtlGetSystemTimePrecise(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSystemTimePrecise() -> u64 {
    let mut t = 0u64;
    stubs::NtQuerySystemTime(addr_of(&mut t));
    t
}

/// `ULONGLONG RtlGetInterruptTimePrecise(PULONGLONG PerformanceCounter)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetInterruptTimePrecise(counter: u64) -> u64 {
    let mut c = 0u64;
    stubs::NtQueryPerformanceCounter(addr_of(&mut c), 0);
    if counter != 0 {
        write_u64(counter, c);
    }
    // Both count 100 ns units from process start.
    c
}
