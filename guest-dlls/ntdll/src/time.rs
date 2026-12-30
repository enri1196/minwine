//! Time (M4, D53): calendar fields over `rtl::time`, the performance
//! counter and the tick count. Local time is UTC: the time zone is never
//! the host's.

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{
    DynamicTimeZoneInformation, KSystemTime, KuserSharedData, MinwineQpc, TimeFields, TimeZoneInformation,
};
use rtl::time;

use crate::ptr::{self, GuestPtr};
use crate::stubs;

/// `VOID RtlTimeToTimeFields(PLARGE_INTEGER Time, PTIME_FIELDS TimeFields)`:
/// all eight fields, written whole (the struct has no padding).
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToTimeFields(t: GuestPtr<i64>, fields: GuestPtr<TimeFields>) {
    fields.write(time::to_fields(t.read().max(0)).unwrap_or_default());
}

/// `BOOLEAN RtlTimeFieldsToTime(PTIME_FIELDS TimeFields, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeFieldsToTime(fields: GuestPtr<TimeFields>, t: GuestPtr<i64>) -> u8 {
    match time::from_fields(&fields.read()) {
        Some(v) => {
            t.write(v);
            1
        }
        None => 0,
    }
}

/// `NTSTATUS RtlSystemTimeToLocalTime(PLARGE_INTEGER SystemTime, PLARGE_INTEGER LocalTime)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSystemTimeToLocalTime(system: GuestPtr<i64>, local: GuestPtr<i64>) -> NtStatus {
    local.write(system.read());
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlLocalTimeToSystemTime(PLARGE_INTEGER LocalTime, PLARGE_INTEGER SystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocalTimeToSystemTime(local: GuestPtr<i64>, system: GuestPtr<i64>) -> NtStatus {
    system.write(local.read());
    NtStatus::SUCCESS
}

fn to_seconds(t: GuestPtr<i64>, out: GuestPtr<u32>, epoch: i64) -> u8 {
    let secs = t.read() / time::TICKS_PER_SECOND - epoch;
    match u32::try_from(secs) {
        Ok(s) => {
            out.write(s);
            1
        }
        Err(_) => 0,
    }
}

/// `BOOLEAN RtlTimeToSecondsSince1970(PLARGE_INTEGER Time, PULONG ElapsedSeconds)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToSecondsSince1970(t: GuestPtr<i64>, out: GuestPtr<u32>) -> u8 {
    to_seconds(t, out, time::SECONDS_1601_TO_1970)
}

/// `BOOLEAN RtlTimeToSecondsSince1980(PLARGE_INTEGER Time, PULONG ElapsedSeconds)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToSecondsSince1980(t: GuestPtr<i64>, out: GuestPtr<u32>) -> u8 {
    to_seconds(t, out, time::SECONDS_1601_TO_1980)
}

/// `VOID RtlSecondsSince1970ToTime(ULONG ElapsedSeconds, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSecondsSince1970ToTime(secs: u32, t: GuestPtr<i64>) {
    t.write((i64::from(secs) + time::SECONDS_1601_TO_1970) * time::TICKS_PER_SECOND);
}

/// `VOID RtlSecondsSince1980ToTime(ULONG ElapsedSeconds, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSecondsSince1980ToTime(secs: u32, t: GuestPtr<i64>) {
    t.write((i64::from(secs) + time::SECONDS_1601_TO_1980) * time::TICKS_PER_SECOND);
}

/// The performance counter from the TSC, by the mapping the runtime
/// publishes in `KUSER_SHARED_DATA` (D109), read as Hyper-V's reference TSC
/// page is: `None` while there is none (sequence 0), and again if the
/// sequence changed during the read.
#[inline]
fn tsc_counter() -> Option<u64> {
    let q = ptr::minwine_qpc();
    let sequence_at = field!(q, MinwineQpc.sequence);
    loop {
        let sequence = sequence_at.load();
        if sequence == 0 {
            return None;
        }
        let scale = field!(q, MinwineQpc.scale).load();
        let offset = field!(q, MinwineQpc.offset).cast::<u64>().load() as i64;
        let tsc = ptr::rdtsc_ordered();
        if sequence_at.load() == sequence {
            return Some(MinwineQpc::counter(tsc, scale, offset));
        }
    }
}

/// The performance counter: from the TSC without a gate call when the
/// runtime publishes the mapping, else `NtQueryPerformanceCounter`. Both
/// give the same value (D109).
pub(crate) fn performance_counter() -> u64 {
    if let Some(c) = tsc_counter() {
        return c;
    }
    let mut c = 0i64;
    stubs::NtQueryPerformanceCounter(GuestPtr::of(&mut c), GuestPtr::null());
    c as u64
}

/// `BOOLEAN RtlQueryPerformanceCounter(PLARGE_INTEGER PerformanceCounter)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryPerformanceCounter(counter: GuestPtr<u64>) -> u8 {
    // A null or misaligned pointer gets NtQueryPerformanceCounter's answer,
    // as before D109.
    if counter.is_null() || !counter.addr().is_multiple_of(4) {
        return (stubs::NtQueryPerformanceCounter(counter.cast(), GuestPtr::null()) == NtStatus::SUCCESS) as u8;
    }
    counter.write(performance_counter());
    1
}

/// `BOOLEAN RtlQueryPerformanceFrequency(PLARGE_INTEGER PerformanceFrequency)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryPerformanceFrequency(frequency: GuestPtr<u64>) -> u8 {
    frequency.write(field!(ptr::kuser_shared_data(), KuserSharedData.qpc_frequency).read());
    1
}

/// A `KSYSTEM_TIME` of `KUSER_SHARED_DATA`, read as Windows does:
/// `High1Time`, `LowPart`, `High2Time`, until the two highs agree.
pub(crate) fn ksystem_time(t: GuestPtr<KSystemTime>) -> u64 {
    loop {
        let high1 = field!(t, KSystemTime.high1_time).load();
        let low = field!(t, KSystemTime.low_part).load();
        let high2 = field!(t, KSystemTime.high2_time).load();
        if high1 == high2 {
            return (high1 as u64) << 32 | low as u64;
        }
    }
}

/// `ULONG NtGetTickCount(VOID)`: milliseconds since process start (D53),
/// `TickCount * TickCountMultiplier >> 24`.
#[unsafe(no_mangle)]
pub extern "system" fn NtGetTickCount() -> u32 {
    let kusd = ptr::kuser_shared_data();
    let ticks = ksystem_time(field!(kusd, KuserSharedData.tick_count));
    let mul = field!(kusd, KuserSharedData.tick_count_multiplier).read() as u128;
    ((ticks as u128 * mul) >> 24) as u32
}

/// `LONGLONG RtlGetSystemTimePrecise(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSystemTimePrecise() -> u64 {
    let mut t = 0i64;
    stubs::NtQuerySystemTime(GuestPtr::of(&mut t));
    t as u64
}

/// `ULONGLONG RtlGetInterruptTimePrecise(PULONGLONG PerformanceCounter)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetInterruptTimePrecise(counter: GuestPtr<u64>) -> u64 {
    let c = performance_counter();
    if !counter.is_null() {
        counter.write(c);
    }
    // Both count 100 ns units from process start.
    c
}

/// `BOOLEAN RtlQueryUnbiasedInterruptTime(PLARGE_INTEGER InterruptTime)`:
/// minwine's interrupt time never has a bias. NULL is FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryUnbiasedInterruptTime(t: GuestPtr<u64>) -> u8 {
    if !t.is_null() {
        t.write(ksystem_time(field!(ptr::kuser_shared_data(), KuserSharedData.interrupt_time)));
    }
    (!t.is_null()).into()
}

/// `ULONGLONG RtlGetSystemTimeAndBias(PLARGE_INTEGER TimeZoneBias,
/// PLARGE_INTEGER TimeZoneBiasEffectiveStart, PLARGE_INTEGER
/// TimeZoneBiasEffectiveEnd)`: what `KUSER_SHARED_DATA` has.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSystemTimeAndBias(bias: GuestPtr<u64>, start: GuestPtr<u64>, end: GuestPtr<u64>) -> u64 {
    let kusd = ptr::kuser_shared_data();
    bias.write(ksystem_time(field!(kusd, KuserSharedData.time_zone_bias)));
    if !start.is_null() {
        start.write(field!(kusd, KuserSharedData.time_zone_bias_effective_start).read());
    }
    if !end.is_null() {
        end.write(field!(kusd, KuserSharedData.time_zone_bias_effective_end).read());
    }
    ksystem_time(field!(kusd, KuserSharedData.system_time))
}

/// `NTSTATUS RtlGetMultiTimePrecise(PRTL_MULTI_TIME_PRECISE TimesOut, ULONG
/// RequestedMask, PULONG ProvidedMask)`: the performance counter (1) and the
/// precise system time (4; that this is phnt's `SharedUserTime` is inferred).
/// No hypervisor's time (2) is known, and other bits are ignored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetMultiTimePrecise(times: GuestPtr<u64>, wanted: u32, provided: GuestPtr<u32>) -> NtStatus {
    const COUNTER: u32 = 1;
    const SHARED: u32 = 4;
    if wanted & COUNTER != 0 {
        times.write(performance_counter());
    }
    if wanted & SHARED != 0 {
        times.add(2).write(RtlGetSystemTimePrecise());
    }
    provided.write(wanted & (COUNTER | SHARED));
    NtStatus::SUCCESS
}

/// `VOID RtlTimeToElapsedTimeFields(PLARGE_INTEGER Time, PTIME_FIELDS TimeFields)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToElapsedTimeFields(t: GuestPtr<i64>, fields: GuestPtr<TimeFields>) {
    fields.write(time::elapsed(t.read(), &fields.read()));
}

/// `BOOLEAN RtlCutoverTimeToSystemTime(PTIME_FIELDS CutoverTime, PLARGE_INTEGER
/// SystemTime, PLARGE_INTEGER CurrentSystemTime, BOOLEAN ThisYear)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCutoverTimeToSystemTime(
    cutover: GuestPtr<TimeFields>,
    out: GuestPtr<i64>,
    now: GuestPtr<i64>,
    this_year: u8,
) -> u8 {
    let Some(t) = time::cutover(&cutover.read(), now.read(), this_year != 0) else { return 0 };
    out.write(t);
    1
}

// ------------------------------------------------------------ the time zone

/// `text`, zero after it.
fn named<const N: usize>(text: &str) -> [u16; N] {
    let mut name = [0; N];
    for (d, c) in name.iter_mut().zip(text.encode_utf16()) {
        *d = c;
    }
    name
}

/// `TIME_ZONE_INFORMATION` for UTC: bias 0, no daylight time, and Windows'
/// name for both.
fn utc() -> TimeZoneInformation {
    let name = named("Coordinated Universal Time");
    TimeZoneInformation { standard_name: name, daylight_name: name, ..Default::default() }
}

/// `NTSTATUS RtlQueryTimeZoneInformation(PRTL_TIME_ZONE_INFORMATION
/// TimeZoneInformation)`: all 172 bytes.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryTimeZoneInformation(tz: GuestPtr<TimeZoneInformation>) -> NtStatus {
    tz.write(utc());
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlQueryDynamicTimeZoneInformation(PRTL_DYNAMIC_TIME_ZONE_INFORMATION
/// DynamicTimeZoneInformation)`: UTC with the key `UTC`; the flag and the hole
/// after it zero.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryDynamicTimeZoneInformation(tz: GuestPtr<DynamicTimeZoneInformation>) -> NtStatus {
    tz.write(DynamicTimeZoneInformation {
        time_zone: utc(),
        time_zone_key_name: named("UTC"),
        dynamic_daylight_time_disabled: 0,
        _pad0: [0; 3],
    });
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlSetTimeZoneInformation(PRTL_TIME_ZONE_INFORMATION
/// TimeZoneInformation)`: the caller has no `SeTimeZonePrivilege`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetTimeZoneInformation(_tz: GuestPtr<TimeZoneInformation>) -> NtStatus {
    NtStatus::PRIVILEGE_NOT_HELD
}

/// `NTSTATUS RtlSetDynamicTimeZoneInformation(PDYNAMIC_TIME_ZONE_INFORMATION
/// DynamicTimeZoneInformation)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetDynamicTimeZoneInformation(_tz: GuestPtr<DynamicTimeZoneInformation>) -> NtStatus {
    NtStatus::PRIVILEGE_NOT_HELD
}
