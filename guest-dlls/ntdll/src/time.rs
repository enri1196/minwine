//! Time (M4, D53): calendar fields over `rtl::time`, the performance
//! counter and the tick count. Local time is UTC: the time zone is never
//! the host's.

use guest_common::field;
use nt_types::abi::{
    DynamicTimeZoneInformation, KSystemTime, KuserSharedData, MinwineQpc, TimeFields, TimeZoneInformation,
};
use nt_types::{NtStatus, wide};
use rtl::time;

use crate::ptr::{self, GuestPtr, addr_of, read_u64, write_u32, write_u64};
use crate::stubs;
use nt_types::Ptr;

/// `VOID RtlTimeToTimeFields(PLARGE_INTEGER Time, PTIME_FIELDS TimeFields)`:
/// all eight fields, written whole (the struct has no padding).
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToTimeFields(t: Ptr, fields: Ptr) {
    let t = nt_types::wide(t);
    let fields = GuestPtr::<TimeFields>::new(nt_types::wide(fields));
    let v = read_u64(t) as i64;
    fields.write(time::to_fields(v.max(0)).unwrap_or_default());
}

/// `BOOLEAN RtlTimeFieldsToTime(PTIME_FIELDS TimeFields, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeFieldsToTime(fields: Ptr, t: Ptr) -> u8 {
    let fields = GuestPtr::<TimeFields>::new(nt_types::wide(fields));
    let t = nt_types::wide(t);
    match time::from_fields(&fields.read()) {
        Some(v) => {
            write_u64(t, v as u64);
            1
        }
        None => 0,
    }
}

/// `NTSTATUS RtlSystemTimeToLocalTime(PLARGE_INTEGER SystemTime, PLARGE_INTEGER LocalTime)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSystemTimeToLocalTime(system: Ptr, local: Ptr) -> u32 {
    let system = nt_types::wide(system);
    let local = nt_types::wide(local);
    write_u64(local, read_u64(system));
    0
}

/// `NTSTATUS RtlLocalTimeToSystemTime(PLARGE_INTEGER LocalTime, PLARGE_INTEGER SystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLocalTimeToSystemTime(local: Ptr, system: Ptr) -> u32 {
    let local = nt_types::wide(local);
    let system = nt_types::wide(system);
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
pub extern "system" fn RtlTimeToSecondsSince1970(t: Ptr, out: Ptr) -> u8 {
    let t = nt_types::wide(t);
    let out = nt_types::wide(out);
    to_seconds(t, out, time::SECONDS_1601_TO_1970)
}

/// `BOOLEAN RtlTimeToSecondsSince1980(PLARGE_INTEGER Time, PULONG ElapsedSeconds)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToSecondsSince1980(t: Ptr, out: Ptr) -> u8 {
    let t = nt_types::wide(t);
    let out = nt_types::wide(out);
    to_seconds(t, out, time::SECONDS_1601_TO_1980)
}

/// `VOID RtlSecondsSince1970ToTime(ULONG ElapsedSeconds, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSecondsSince1970ToTime(secs: u32, t: Ptr) {
    let t = nt_types::wide(t);
    write_u64(t, ((secs as i64 + time::SECONDS_1601_TO_1970) * time::TICKS_PER_SECOND) as u64);
}

/// `VOID RtlSecondsSince1980ToTime(ULONG ElapsedSeconds, PLARGE_INTEGER Time)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSecondsSince1980ToTime(secs: u32, t: Ptr) {
    let t = nt_types::wide(t);
    write_u64(t, ((secs as i64 + time::SECONDS_1601_TO_1980) * time::TICKS_PER_SECOND) as u64);
}

/// The performance counter from the TSC, by the mapping the runtime
/// publishes in `KUSER_SHARED_DATA` (D109), read as Hyper-V's reference TSC
/// page is: `None` while there is none (sequence 0), and again if the
/// sequence changed during the read.
#[inline]
fn tsc_counter() -> Option<u64> {
    let q = ptr::minwine_qpc();
    let sequence_at = field!(q, MinwineQpc.sequence).addr();
    loop {
        let sequence = ptr::read_u32_volatile(sequence_at);
        if sequence == 0 {
            return None;
        }
        let scale = ptr::read_u64_atomic(field!(q, MinwineQpc.scale).addr());
        let offset = ptr::read_u64_atomic(field!(q, MinwineQpc.offset).addr()) as i64;
        let tsc = ptr::rdtsc_ordered();
        if ptr::read_u32_volatile(sequence_at) == sequence {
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
    let mut c = 0u64;
    stubs::NtQueryPerformanceCounter(nt_types::narrow(addr_of(&mut c)), 0);
    c
}

/// `BOOLEAN RtlQueryPerformanceCounter(PLARGE_INTEGER PerformanceCounter)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryPerformanceCounter(counter: Ptr) -> u8 {
    let counter = nt_types::wide(counter);
    // A null or misaligned pointer gets NtQueryPerformanceCounter's answer,
    // as before D109.
    if counter == 0 || !counter.is_multiple_of(4) {
        return (stubs::NtQueryPerformanceCounter(nt_types::narrow(counter), 0) == 0) as u8;
    }
    write_u64(counter, performance_counter());
    1
}

/// `BOOLEAN RtlQueryPerformanceFrequency(PLARGE_INTEGER PerformanceFrequency)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryPerformanceFrequency(frequency: Ptr) -> u8 {
    let frequency = nt_types::wide(frequency);
    write_u64(frequency, field!(ptr::kuser_shared_data(), KuserSharedData.qpc_frequency).read());
    1
}

/// A `KSYSTEM_TIME` of `KUSER_SHARED_DATA`, read as Windows does:
/// `High1Time`, `LowPart`, `High2Time`, until the two highs agree.
pub(crate) fn ksystem_time(t: GuestPtr<KSystemTime>) -> u64 {
    loop {
        let high1 = ptr::read_u32_volatile(field!(t, KSystemTime.high1_time).addr());
        let low = ptr::read_u32_volatile(field!(t, KSystemTime.low_part).addr());
        let high2 = ptr::read_u32_volatile(field!(t, KSystemTime.high2_time).addr());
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
    let mut t = 0u64;
    stubs::NtQuerySystemTime(nt_types::narrow(addr_of(&mut t)));
    t
}

/// `ULONGLONG RtlGetInterruptTimePrecise(PULONGLONG PerformanceCounter)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetInterruptTimePrecise(counter: Ptr) -> u64 {
    let counter = nt_types::wide(counter);
    let c = performance_counter();
    if counter != 0 {
        write_u64(counter, c);
    }
    // Both count 100 ns units from process start.
    c
}

/// `BOOLEAN RtlQueryUnbiasedInterruptTime(PLARGE_INTEGER InterruptTime)`:
/// minwine's interrupt time never has a bias. NULL is FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryUnbiasedInterruptTime(t: Ptr) -> u8 {
    if t != 0 {
        write_u64(wide(t), ksystem_time(field!(ptr::kuser_shared_data(), KuserSharedData.interrupt_time)));
    }
    (t != 0).into()
}

/// `ULONGLONG RtlGetSystemTimeAndBias(PLARGE_INTEGER TimeZoneBias,
/// PLARGE_INTEGER TimeZoneBiasEffectiveStart, PLARGE_INTEGER
/// TimeZoneBiasEffectiveEnd)`: what `KUSER_SHARED_DATA` has.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSystemTimeAndBias(bias: Ptr, start: Ptr, end: Ptr) -> u64 {
    let kusd = ptr::kuser_shared_data();
    write_u64(wide(bias), ksystem_time(field!(kusd, KuserSharedData.time_zone_bias)));
    if start != 0 {
        write_u64(wide(start), field!(kusd, KuserSharedData.time_zone_bias_effective_start).read());
    }
    if end != 0 {
        write_u64(wide(end), field!(kusd, KuserSharedData.time_zone_bias_effective_end).read());
    }
    ksystem_time(field!(kusd, KuserSharedData.system_time))
}

/// `NTSTATUS RtlGetMultiTimePrecise(PRTL_MULTI_TIME_PRECISE TimesOut, ULONG
/// RequestedMask, PULONG ProvidedMask)`: the performance counter (1) and the
/// precise system time (4; that this is phnt's `SharedUserTime` is inferred).
/// No hypervisor's time (2) is known, and other bits are ignored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetMultiTimePrecise(times: Ptr, wanted: u32, provided: Ptr) -> u32 {
    const COUNTER: u32 = 1;
    const SHARED: u32 = 4;
    let times = GuestPtr::<u64>::new(wide(times));
    if wanted & COUNTER != 0 {
        times.write(performance_counter());
    }
    if wanted & SHARED != 0 {
        times.add(2).write(RtlGetSystemTimePrecise());
    }
    write_u32(wide(provided), wanted & (COUNTER | SHARED));
    0
}

/// `VOID RtlTimeToElapsedTimeFields(PLARGE_INTEGER Time, PTIME_FIELDS TimeFields)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTimeToElapsedTimeFields(t: Ptr, fields: Ptr) {
    let fields = GuestPtr::<TimeFields>::new(wide(fields));
    fields.write(time::elapsed(read_u64(wide(t)) as i64, &fields.read()));
}

/// `BOOLEAN RtlCutoverTimeToSystemTime(PTIME_FIELDS CutoverTime, PLARGE_INTEGER
/// SystemTime, PLARGE_INTEGER CurrentSystemTime, BOOLEAN ThisYear)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCutoverTimeToSystemTime(cutover: Ptr, out: Ptr, now: Ptr, this_year: u8) -> u8 {
    let cutover = GuestPtr::<TimeFields>::new(wide(cutover)).read();
    let Some(t) = time::cutover(&cutover, read_u64(wide(now)) as i64, this_year != 0) else { return 0 };
    write_u64(wide(out), t as u64);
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
pub extern "system" fn RtlQueryTimeZoneInformation(tz: Ptr) -> u32 {
    GuestPtr::<TimeZoneInformation>::new(wide(tz)).write(utc());
    0
}

/// `NTSTATUS RtlQueryDynamicTimeZoneInformation(PRTL_DYNAMIC_TIME_ZONE_INFORMATION
/// DynamicTimeZoneInformation)`: UTC with the key `UTC`; the flag and the hole
/// after it zero.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryDynamicTimeZoneInformation(tz: Ptr) -> u32 {
    GuestPtr::<DynamicTimeZoneInformation>::new(wide(tz)).write(DynamicTimeZoneInformation {
        time_zone: utc(),
        time_zone_key_name: named("UTC"),
        dynamic_daylight_time_disabled: 0,
        _pad0: [0; 3],
    });
    0
}

/// `NTSTATUS RtlSetTimeZoneInformation(PRTL_TIME_ZONE_INFORMATION
/// TimeZoneInformation)`: the caller has no `SeTimeZonePrivilege`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetTimeZoneInformation(_tz: Ptr) -> u32 {
    NtStatus::PRIVILEGE_NOT_HELD.to_raw()
}

/// `NTSTATUS RtlSetDynamicTimeZoneInformation(PDYNAMIC_TIME_ZONE_INFORMATION
/// DynamicTimeZoneInformation)`, likewise.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetDynamicTimeZoneInformation(_tz: Ptr) -> u32 {
    NtStatus::PRIVILEGE_NOT_HELD.to_raw()
}
