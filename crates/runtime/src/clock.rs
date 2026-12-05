//! Time (plan M4, D53): the process's time base, the `NtQuerySystemTime`
//! and `NtQueryPerformanceCounter` values, and the live clock fields of
//! `KUSER_SHARED_DATA`.
//!
//! - **System time** is the host's `CLOCK_REALTIME` as a `FILETIME` (100 ns
//!   units since 1601). The time zone is always UTC: the host's is never
//!   exposed.
//! - **Interrupt time, tick count and the performance counter** count from
//!   process start (`CLOCK_MONOTONIC`), not from host boot, so they say
//!   nothing about the host's uptime. The performance counter runs at
//!   10 MHz, as on Windows 10.
//! - **On an invariant TSC** that is also the kernel's clocksource, the
//!   time base calibrates the TSC against `CLOCK_MONOTONIC` over the
//!   process's first [`CALIBRATION`], then counts from the TSC alone
//!   (D109): `NtQueryPerformanceCounter`, the interrupt time and the tick
//!   count are one fixed linear function of the TSC from then on, which
//!   the page publishes so that the guest reads the counter without a gate
//!   call.
//! - **`KUSER_SHARED_DATA`** is a memfd page (`sys::mm::SharedPage`),
//!   read-only in the guest. A host thread updates `InterruptTime`,
//!   `SystemTime` and `TickCount` every clock tick (15.625 ms, the
//!   `TimeIncrement` `SystemBasicInformation` reports), with the
//!   `KSYSTEM_TIME` protocol: `High2Time`, then `LowPart`, then
//!   `High1Time`.

use std::mem::offset_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nt_types::abi::{KSystemTime, KuserSharedData as Kusd, KuserSharedDataPage, MinwineQpc};
use sys::mm::SharedPage;

/// 100 ns intervals between 1601-01-01 and 1970-01-01.
pub const UNIX_EPOCH_AS_FILETIME: u64 = 116_444_736_000_000_000;

/// How long the TSC is calibrated against `CLOCK_MONOTONIC` before the
/// counter moves to it (D109). Each end of the interval is known to about
/// 10 ns, so the rate is within about 10 ppm.
pub const CALIBRATION: Duration = Duration::from_millis(2);

/// The process's time base.
#[derive(Clone, Debug)]
pub struct TimeBase {
    start: Instant,
    /// Absent when the host's TSC is not usable as a clock.
    tsc: Option<Arc<TscClock>>,
}

/// The counter on the TSC (D109): `(tsc * scale >> 64) + offset`, fixed
/// once calibrated, as Windows fixes its TSC frequency at boot.
#[derive(Debug)]
struct TscClock {
    /// The TSC when `TimeBase::start` was taken: where calibration begins.
    origin: u64,
    /// `Some((scale, offset))` once calibrated; `None` if calibration
    /// failed, and the counter stays on `CLOCK_MONOTONIC`.
    map: OnceLock<Option<(u64, i64)>>,
    /// Held across each `CLOCK_MONOTONIC` read until `map` is set, and
    /// across setting it: no value read before is later than its first.
    switch: Mutex<()>,
}

/// A TSC value and the `CLOCK_MONOTONIC` instant it corresponds to: the
/// midpoint of the tightest of a few `rdtsc`, `clock_gettime`, `rdtsc`
/// brackets.
fn tsc_pair() -> (u64, Instant) {
    let mut best = (u64::MAX, 0, Instant::now());
    for _ in 0..4 {
        let a = sys::tsc::read_ordered();
        let now = Instant::now();
        let b = sys::tsc::read_ordered();
        if b.wrapping_sub(a) < best.0 {
            best = (b.wrapping_sub(a), a / 2 + b / 2 + (a & b & 1), now);
        }
    }
    (best.1, best.2)
}

impl Default for TimeBase {
    fn default() -> Self {
        Self::with_tsc(sys::tsc::invariant() && sys::tsc::is_clocksource())
    }
}

impl TimeBase {
    pub fn new() -> Self {
        Self::default()
    }

    fn with_tsc(usable: bool) -> Self {
        if !usable {
            return TimeBase { start: Instant::now(), tsc: None };
        }
        let (origin, start) = tsc_pair();
        let tsc = TscClock { origin, map: OnceLock::new(), switch: Mutex::new(()) };
        TimeBase { start, tsc: Some(Arc::new(tsc)) }
    }

    /// 100 ns intervals since `start` by `CLOCK_MONOTONIC`.
    fn monotonic(&self, now: Instant) -> u64 {
        (now.saturating_duration_since(self.start).as_nanos() / 100) as u64
    }

    /// How long until the TSC can be calibrated; `None` once it is, or if
    /// it is not used.
    pub fn calibration_due(&self) -> Option<Duration> {
        match self.tsc.as_ref()?.map.get() {
            Some(_) => None,
            None => Some(CALIBRATION.saturating_sub(self.start.elapsed())),
        }
    }

    /// Calibrate the TSC once [`CALIBRATION`] has passed, and return the
    /// `(scale, offset)` to publish. The mapping's value at the second
    /// point is the `CLOCK_MONOTONIC` count read there, under `switch`, so
    /// the counter never goes back across the switch.
    fn calibrate(&self) -> Option<(u64, i64)> {
        let tsc = self.tsc.as_ref()?;
        if tsc.map.get().is_some() || self.start.elapsed() < CALIBRATION {
            return None;
        }
        let _switch = tsc.switch.lock().unwrap_or_else(|e| e.into_inner());
        let (now_tsc, now) = tsc_pair();
        let nanos = now.saturating_duration_since(self.start).as_nanos();
        // 100 ns units per cycle, as a 0.64 fixed-point fraction: below 1
        // for any TSC faster than 10 MHz.
        let scale = match now_tsc.checked_sub(tsc.origin) {
            Some(cycles) if cycles > 0 => u64::try_from((nanos << 64) / (cycles as u128 * 100)).ok(),
            _ => None,
        };
        let map = scale.map(|scale| {
            let at = ((now_tsc as u128 * scale as u128) >> 64) as u64;
            (scale, (self.monotonic(now) as i64).wrapping_sub(at as i64))
        });
        let _ = tsc.map.set(map);
        map
    }

    /// The current system time as a `FILETIME`.
    pub fn system_time(&self) -> u64 {
        let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        UNIX_EPOCH_AS_FILETIME + d.as_secs() * 10_000_000 + d.subsec_nanos() as u64 / 100
    }

    /// 100 ns intervals since process start: interrupt time, and the
    /// performance counter at [`Kusd::QPC_FREQUENCY`].
    pub fn interrupt_time(&self) -> u64 {
        let Some(tsc) = &self.tsc else {
            return self.monotonic(Instant::now());
        };
        if let Some(&map) = tsc.map.get() {
            return self.mapped(map);
        }
        let _switch = tsc.switch.lock().unwrap_or_else(|e| e.into_inner());
        self.mapped(tsc.map.get().copied().flatten())
    }

    /// The performance counter's value (the interrupt time) at
    /// `CLOCK_MONOTONIC` time `ns` (`sys::timer::monotonic_ns`'s clock): the
    /// counter now, moved by the distance from now, both read together
    /// (D475: the audio service's callback and query times).
    pub fn qpc_at_monotonic_ns(&self, ns: u64) -> u64 {
        let now_ns = sys::timer::monotonic_ns();
        let qpc = self.interrupt_time();
        match now_ns.checked_sub(ns) {
            Some(ago) => qpc.saturating_sub(ago / 100),
            None => qpc.saturating_add((ns - now_ns) / 100),
        }
    }

    /// The counter by the TSC mapping, or by `CLOCK_MONOTONIC` without one.
    fn mapped(&self, map: Option<(u64, i64)>) -> u64 {
        match map {
            Some((scale, offset)) => MinwineQpc::counter(sys::tsc::read_ordered(), scale, offset),
            None => self.monotonic(Instant::now()),
        }
    }
}

/// The page offset of `MinwineQpc`'s field at `field` (its `offset_of!`).
const fn qpc(field: usize) -> usize {
    offset_of!(KuserSharedDataPage, minwine_qpc) + field
}

/// Publish the TSC mapping to the guest: scale and offset, then a non-zero
/// sequence (D109, D697), each a separate store in this order.
fn publish_tsc_map(page: &SharedPage, (scale, offset): (u64, i64)) {
    let _ = page.store_u64(qpc(offset_of!(MinwineQpc, scale)), scale);
    let _ = page.store_u64(qpc(offset_of!(MinwineQpc, offset)), offset as u64);
    let _ = page.store_u32(qpc(offset_of!(MinwineQpc, sequence)), 1);
}

/// Write the `KSYSTEM_TIME` at page offset `off` in the writer's order:
/// `High2Time`, `LowPart`, `High1Time`, each a separate store.
fn store_ksystem_time(page: &SharedPage, off: usize, v: u64) {
    let (low, high) = (v as u32, (v >> 32) as u32);
    let _ = page.store_u32(off + offset_of!(KSystemTime, high2_time), high);
    let _ = page.store_u32(off + offset_of!(KSystemTime, low_part), low);
    let _ = page.store_u32(off + offset_of!(KSystemTime, high1_time), high);
}

/// Update the clock fields once.
pub fn tick(page: &SharedPage, time: &TimeBase) {
    if let Some(map) = time.calibrate() {
        publish_tsc_map(page, map);
    }
    let interrupt = time.interrupt_time();
    store_ksystem_time(page, offset_of!(Kusd, interrupt_time), interrupt);
    store_ksystem_time(page, offset_of!(Kusd, system_time), time.system_time());
    let ticks = interrupt / Kusd::TIME_INCREMENT;
    store_ksystem_time(page, offset_of!(Kusd, tick_count), ticks);
    let _ = page.store_u32(offset_of!(Kusd, tick_count_low_deprecated), ticks as u32);
}

/// The fields that do not change: on top of
/// `loader::process::kuser_shared_data`'s version fields, the tick
/// multiplier, the performance counter frequency, the processor count and
/// features, the physical memory and the pointer-encoding cookie.
pub fn static_fields(page: &SharedPage, processors: u32, physical_pages: u32, cookie: u32) -> std::io::Result<()> {
    page.store_u32(offset_of!(Kusd, tick_count_multiplier), Kusd::TICK_COUNT_MULTIPLIER)?;
    page.store_u64(offset_of!(Kusd, qpc_frequency), Kusd::QPC_FREQUENCY)?;
    page.store_u32(offset_of!(Kusd, active_processor_count), processors)?;
    page.store_u32(offset_of!(Kusd, number_of_physical_pages), physical_pages)?;
    page.store_u32(offset_of!(Kusd, cookie), cookie)?;
    // The time zone is UTC: bias 0, TIME_ZONE_ID_UNKNOWN (0); both are zero
    // already.
    page.write(offset_of!(Kusd, processor_features), &processor_features())
}

/// `PF_*` processor features (`IsProcessorFeaturePresent`), from the
/// host's CPU. Reporting a feature the host lacks would make programs
/// pick code that faults.
pub fn processor_features() -> [u8; Kusd::PROCESSOR_FEATURES_COUNT] {
    use std::arch::is_x86_feature_detected as has;
    let mut f = [0u8; Kusd::PROCESSOR_FEATURES_COUNT];
    let mut set = |i: usize, v: bool| f[i] = v as u8;
    set(2, true); // PF_COMPARE_EXCHANGE_DOUBLE
    set(3, has!("mmx")); // PF_MMX_INSTRUCTIONS_AVAILABLE
    set(6, has!("sse")); // PF_XMMI_INSTRUCTIONS_AVAILABLE
    set(8, true); // PF_RDTSC_INSTRUCTION_AVAILABLE
    set(9, true); // PF_PAE_ENABLED
    set(10, has!("sse2")); // PF_XMMI64_INSTRUCTIONS_AVAILABLE
    set(11, has!("sse2")); // PF_SSE_DAZ_MODE_AVAILABLE
    set(12, true); // PF_NX_ENABLED
    set(13, has!("sse3")); // PF_SSE3_INSTRUCTIONS_AVAILABLE
    set(14, has!("cmpxchg16b")); // PF_COMPARE_EXCHANGE128
    set(17, has!("xsave")); // PF_XSAVE_ENABLED
    // PF_RDWRFSGSBASE_AVAILABLE (22) stays off: GS holds the TEB.
    set(23, true); // PF_FASTFAIL_AVAILABLE
    set(28, has!("rdrand")); // PF_RDRAND_INSTRUCTION_AVAILABLE
    // PF_RDTSCP_INSTRUCTION_AVAILABLE (32) stays off: std cannot detect it.
    set(36, has!("ssse3")); // PF_SSSE3_INSTRUCTIONS_AVAILABLE
    set(37, has!("sse4.1")); // PF_SSE4_1_INSTRUCTIONS_AVAILABLE
    set(38, has!("sse4.2")); // PF_SSE4_2_INSTRUCTIONS_AVAILABLE
    set(39, has!("avx")); // PF_AVX_INSTRUCTIONS_AVAILABLE
    set(40, has!("avx2")); // PF_AVX2_INSTRUCTIONS_AVAILABLE
    set(41, has!("avx512f")); // PF_AVX512F_INSTRUCTIONS_AVAILABLE
    f
}

/// The thread that keeps `KUSER_SHARED_DATA`'s clocks current. Stops and
/// joins on drop.
#[derive(Debug)]
pub struct Clock {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    page: Arc<SharedPage>,
}

/// GetTickCount's milliseconds (D53, D427): the page's `TickCount` times its
/// multiplier, as ntdll's NtGetTickCount computes them.
pub fn page_tick_ms(page: &SharedPage) -> u64 {
    let at = offset_of!(Kusd, tick_count);
    let ticks = loop {
        let h1 = page.load_u32(at + offset_of!(KSystemTime, high1_time)).unwrap_or(0);
        let low = page.load_u32(at + offset_of!(KSystemTime, low_part)).unwrap_or(0);
        let h2 = page.load_u32(at + offset_of!(KSystemTime, high2_time)).unwrap_or(0);
        if h1 == h2 {
            break (h1 as u64) << 32 | low as u64;
        }
    };
    let mul = page.load_u32(offset_of!(Kusd, tick_count_multiplier)).unwrap_or(Kusd::TICK_COUNT_MULTIPLIER);
    ((u128::from(ticks) * u128::from(mul)) >> 24) as u64
}

/// The runtime's message clock (D427): GetTickCount's milliseconds once the
/// page is live, the interrupt time in milliseconds before (unit tests).
#[derive(Clone, Debug, Default)]
pub struct TickMs(Arc<OnceLock<Arc<SharedPage>>>);

impl TickMs {
    pub fn set(&self, page: Arc<SharedPage>) {
        let _ = self.0.set(page);
    }
    pub fn now(&self, time: &TimeBase) -> u64 {
        match self.0.get() {
            Some(p) => page_tick_ms(p),
            None => time.interrupt_time() / 10_000,
        }
    }
}

impl Clock {
    /// The clock tick.
    pub const TICK: Duration = Duration::from_nanos(Kusd::TIME_INCREMENT * 100);

    /// Fill the clock fields once, then keep them current.
    pub fn start(page: Arc<SharedPage>, time: TimeBase) -> std::io::Result<Clock> {
        tick(&page, &time);
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let kept = page.clone();
        let thread = std::thread::Builder::new().name("minwine-clock".into()).spawn(move || {
            while !s.load(Ordering::Acquire) {
                // The first ticks wait for calibration instead.
                std::thread::park_timeout(time.calibration_due().map_or(Self::TICK, |d| d.min(Self::TICK)));
                tick(&page, &time);
            }
        })?;
        Ok(Clock { stop, thread: Some(thread), page: kept })
    }

    /// The page the clock keeps current.
    pub fn page(&self) -> Arc<SharedPage> {
        self.page.clone()
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_ksystem_time(page: &SharedPage, off: usize) -> u64 {
        loop {
            let h1 = page.load_u32(off + offset_of!(KSystemTime, high1_time)).unwrap();
            let low = page.load_u32(off + offset_of!(KSystemTime, low_part)).unwrap();
            let h2 = page.load_u32(off + offset_of!(KSystemTime, high2_time)).unwrap();
            if h1 == h2 {
                return (h1 as u64) << 32 | low as u64;
            }
        }
    }

    #[test]
    fn system_time_is_a_filetime() {
        let t = TimeBase::new();
        // 2026-01-01 is 13410259200 s after 1601.
        assert!(t.system_time() > 134_102_592_000_000_000);
        let a = t.interrupt_time();
        std::thread::sleep(Duration::from_millis(2));
        assert!(t.interrupt_time() >= a + 20_000, "100 ns units");
    }

    /// D475: a monotonic time as the performance counter's value then.
    #[test]
    fn monotonic_times_become_counter_values() {
        for t in [TimeBase::with_tsc(false), TimeBase::new()] {
            // The counter starts at the time base's start.
            std::thread::sleep(Duration::from_millis(20));
            let before = t.interrupt_time();
            let ns = sys::timer::monotonic_ns();
            let after = t.interrupt_time();
            let q = t.qpc_at_monotonic_ns(ns);
            // Within the two reads, give or take the TSC mapping's error and
            // a preemption between a call's two reads.
            assert!(q + 5_000 >= before && q <= after + 5_000, "{before} <= {q} <= {after}");
            // 10 ms earlier is 100000 counts earlier.
            let earlier = t.qpc_at_monotonic_ns(ns - 10_000_000);
            assert!(q.abs_diff(earlier + 100_000) < 5_000, "{q} vs {earlier}");
            assert_eq!(t.qpc_at_monotonic_ns(0), 0, "before process start saturates");
        }
    }

    #[test]
    fn the_tsc_formula() {
        // Scale 1/470 (a 4.7 GHz TSC to 10 MHz), offset back to zero.
        let scale = ((1u128 << 64) / 470) as u64;
        assert_eq!(MinwineQpc::counter(4_700_000_000, scale, 0), 9_999_999);
        assert_eq!(MinwineQpc::counter(4_700_000_000, scale, -9_999_000), 999);
        assert_eq!(MinwineQpc::counter(0, scale, 5), 5);
        assert_eq!(MinwineQpc::counter(u64::MAX, u64::MAX, 0), u64::MAX - 1);
    }

    #[test]
    fn without_the_tsc_the_counter_is_monotonic_time() {
        let t = TimeBase::with_tsc(false);
        assert_eq!(t.calibration_due(), None);
        assert_eq!(t.calibrate(), None);
        let a = t.interrupt_time();
        std::thread::sleep(Duration::from_millis(3));
        assert!(t.interrupt_time() >= a + 30_000);
    }

    #[test]
    fn the_tsc_takes_over_without_going_back() {
        let t = TimeBase::new();
        if t.tsc.is_none() {
            return; // The host's TSC is not usable: nothing to check.
        }
        assert_eq!(t.calibrate(), None, "too early");
        let mut last = t.interrupt_time();
        while t.calibration_due() != Some(Duration::ZERO) {
            let now = t.interrupt_time();
            assert!(now >= last);
            last = now;
        }
        let (scale, _) = t.calibrate().expect("calibrated");
        assert_eq!(t.calibration_due(), None);
        assert_eq!(t.calibrate(), None, "only once");
        // The counter goes on from the monotonic count, at its rate.
        let first = t.interrupt_time();
        assert!(first >= last);
        let (from, ticks0) = (Instant::now(), first);
        let mut prev = first;
        while from.elapsed() < Duration::from_millis(50) {
            let now = t.interrupt_time();
            assert!(now >= prev);
            prev = now;
        }
        let counted = t.interrupt_time() - ticks0;
        let elapsed = (from.elapsed().as_nanos() / 100) as u64;
        // Within 0.1% plus the reads around it: the check is the switch,
        // not the calibration's ppm.
        assert!(counted.abs_diff(elapsed) < elapsed / 1000 + 100, "{counted} vs {elapsed}");
        assert!(scale > 0);
    }

    /// D427: the message clock is GetTickCount's once the page is live:
    /// never ahead of the interrupt time, at most a tick (and the clock
    /// thread's lateness) behind; before, the interrupt time stands in.
    #[test]
    fn the_message_clock_is_get_tick_counts() {
        let t = TimeBase::new();
        let ticks = TickMs::default();
        let a = ticks.now(&t);
        assert!(a <= t.interrupt_time() / 10_000 && t.interrupt_time() / 10_000 - a < 5, "no page: interrupt ms");
        let page = Arc::new(SharedPage::new().unwrap());
        static_fields(&page, 1, 1, 1).unwrap();
        let clock = Clock::start(page, t.clone()).unwrap();
        ticks.set(clock.page());
        for _ in 0..20 {
            let ms = ticks.now(&t);
            let exact = t.interrupt_time() / 10_000;
            assert!(ms <= exact, "{ms} ahead of {exact}");
            assert!(exact - ms < 40, "{ms} too far behind {exact}");
            // 15.625 ms ticks: 0, 15, 31, 46, 62...: ms is n ticks' floor.
            let n = (ms * 16).div_ceil(250);
            assert_eq!(n * 250 / 16, ms, "a whole tick: {ms}");
            std::thread::sleep(Duration::from_millis(7));
        }
        drop(clock);
    }

    #[test]
    fn the_page_publishes_the_mapping_the_runtime_uses() {
        let page = Arc::new(SharedPage::new().unwrap());
        let t = TimeBase::new();
        let clock = Clock::start(page.clone(), t.clone()).unwrap();
        let seq = || page.load_u32(qpc(offset_of!(MinwineQpc, sequence))).unwrap();
        assert_eq!(seq(), 0, "not before calibration");
        std::thread::sleep(CALIBRATION + Clock::TICK);
        if t.tsc.is_none() {
            assert_eq!(seq(), 0, "never without a usable TSC");
            return;
        }
        assert_eq!(seq(), 1);
        let load_u64 = |off: usize| {
            let at = qpc(off);
            (page.load_u32(at + 4).unwrap() as u64) << 32 | page.load_u32(at).unwrap() as u64
        };
        let (scale, offset) =
            (load_u64(offset_of!(MinwineQpc, scale)), load_u64(offset_of!(MinwineQpc, offset)) as i64);
        for _ in 0..1000 {
            let before = t.interrupt_time();
            let guest = MinwineQpc::counter(sys::tsc::read_ordered(), scale, offset);
            let after = t.interrupt_time();
            assert!(before <= guest && guest <= after, "{before} {guest} {after}");
        }
        // The page's interrupt time comes from the same counter.
        let ticked = read_ksystem_time(&page, offset_of!(Kusd, interrupt_time));
        assert!(ticked <= t.interrupt_time());
        drop(clock);
    }

    #[test]
    fn the_clock_keeps_the_page_current() {
        let page = Arc::new(SharedPage::new().unwrap());
        static_fields(&page, 4, 1000, 0x1234).unwrap();
        assert_eq!(page.load_u32(offset_of!(Kusd, tick_count_multiplier)).unwrap(), Kusd::TICK_COUNT_MULTIPLIER);
        assert_eq!(page.load_u32(offset_of!(Kusd, active_processor_count)).unwrap(), 4);
        let t = TimeBase::new();
        let clock = Clock::start(page.clone(), t).unwrap();
        let first = read_ksystem_time(&page, offset_of!(Kusd, system_time));
        assert!(first > 134_102_592_000_000_000);
        std::thread::sleep(Clock::TICK * 3);
        let later = read_ksystem_time(&page, offset_of!(Kusd, interrupt_time));
        assert!(later >= 2 * Kusd::TIME_INCREMENT, "interrupt time moved: {later}");
        let ticks = read_ksystem_time(&page, offset_of!(Kusd, tick_count));
        assert!(ticks >= 2, "{ticks}");
        drop(clock);
        let stopped = read_ksystem_time(&page, offset_of!(Kusd, interrupt_time));
        std::thread::sleep(Clock::TICK * 2);
        assert_eq!(read_ksystem_time(&page, offset_of!(Kusd, interrupt_time)), stopped, "stopped on drop");
    }
}
