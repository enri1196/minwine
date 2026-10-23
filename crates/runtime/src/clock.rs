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
//! - **`KUSER_SHARED_DATA`** is a memfd page (`sys::mm::SharedPage`),
//!   read-only in the guest. A host thread updates `InterruptTime`,
//!   `SystemTime` and `TickCount` every clock tick (15.625 ms, the
//!   `TimeIncrement` `SystemBasicInformation` reports), with the
//!   `KSYSTEM_TIME` protocol: `High2Time`, then `LowPart`, then
//!   `High1Time`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nt_types::layout::kuser_shared_data as kusd;
use sys::mm::SharedPage;

/// 100 ns intervals between 1601-01-01 and 1970-01-01.
pub const UNIX_EPOCH_AS_FILETIME: u64 = 116_444_736_000_000_000;

/// The process's time base.
#[derive(Clone, Copy, Debug)]
pub struct TimeBase {
    start: Instant,
}

impl Default for TimeBase {
    fn default() -> Self {
        TimeBase { start: Instant::now() }
    }
}

impl TimeBase {
    pub fn new() -> Self {
        Self::default()
    }

    /// The current system time as a `FILETIME`.
    pub fn system_time(&self) -> u64 {
        let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        UNIX_EPOCH_AS_FILETIME + d.as_secs() * 10_000_000 + d.subsec_nanos() as u64 / 100
    }

    /// 100 ns intervals since process start: interrupt time, and the
    /// performance counter at [`kusd::QPC_FREQUENCY_VALUE`].
    pub fn interrupt_time(&self) -> u64 {
        (self.start.elapsed().as_nanos() / 100) as u64
    }
}

/// Write a `KSYSTEM_TIME` at `off` in the writer's order.
fn store_ksystem_time(page: &SharedPage, off: usize, v: u64) {
    let (low, high) = (v as u32, (v >> 32) as u32);
    let _ = page.store_u32(off + kusd::KSYSTEM_TIME_HIGH2, high);
    let _ = page.store_u32(off + kusd::KSYSTEM_TIME_LOW, low);
    let _ = page.store_u32(off + kusd::KSYSTEM_TIME_HIGH1, high);
}

/// Update the clock fields once.
pub fn tick(page: &SharedPage, time: &TimeBase) {
    let interrupt = time.interrupt_time();
    store_ksystem_time(page, kusd::INTERRUPT_TIME, interrupt);
    store_ksystem_time(page, kusd::SYSTEM_TIME, time.system_time());
    let ticks = interrupt / kusd::TIME_INCREMENT;
    store_ksystem_time(page, kusd::TICK_COUNT, ticks);
    let _ = page.store_u32(kusd::TICK_COUNT_LOW_DEPRECATED, ticks as u32);
}

/// The fields that do not change: on top of
/// `loader::process::kuser_shared_data`'s version fields, the tick
/// multiplier, the performance counter frequency, the processor count and
/// features, the physical memory and the pointer-encoding cookie.
pub fn static_fields(page: &SharedPage, processors: u32, physical_pages: u32, cookie: u32) -> std::io::Result<()> {
    page.store_u32(kusd::TICK_COUNT_MULTIPLIER, kusd::TICK_COUNT_MULTIPLIER_VALUE)?;
    page.store_u64(kusd::QPC_FREQUENCY, kusd::QPC_FREQUENCY_VALUE)?;
    page.store_u32(kusd::ACTIVE_PROCESSOR_COUNT, processors)?;
    page.store_u32(kusd::NUMBER_OF_PHYSICAL_PAGES, physical_pages)?;
    page.store_u32(kusd::COOKIE, cookie)?;
    // The time zone is UTC: bias 0, TIME_ZONE_ID_UNKNOWN (0); both are zero
    // already.
    page.write(kusd::PROCESSOR_FEATURES, &processor_features())
}

/// `PF_*` processor features (`IsProcessorFeaturePresent`), from the
/// host's CPU. Reporting a feature the host lacks would make programs
/// pick code that faults.
pub fn processor_features() -> [u8; kusd::PROCESSOR_FEATURES_COUNT] {
    use std::arch::is_x86_feature_detected as has;
    let mut f = [0u8; kusd::PROCESSOR_FEATURES_COUNT];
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
}

impl Clock {
    /// The clock tick.
    pub const TICK: Duration = Duration::from_nanos(kusd::TIME_INCREMENT * 100);

    /// Fill the clock fields once, then keep them current.
    pub fn start(page: Arc<SharedPage>, time: TimeBase) -> std::io::Result<Clock> {
        tick(&page, &time);
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let thread = std::thread::Builder::new().name("minwine-clock".into()).spawn(move || {
            while !s.load(Ordering::Acquire) {
                std::thread::park_timeout(Self::TICK);
                tick(&page, &time);
            }
        })?;
        Ok(Clock { stop, thread: Some(thread) })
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
            let h1 = page.load_u32(off + kusd::KSYSTEM_TIME_HIGH1).unwrap();
            let low = page.load_u32(off + kusd::KSYSTEM_TIME_LOW).unwrap();
            let h2 = page.load_u32(off + kusd::KSYSTEM_TIME_HIGH2).unwrap();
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

    #[test]
    fn the_clock_keeps_the_page_current() {
        let page = Arc::new(SharedPage::new().unwrap());
        static_fields(&page, 4, 1000, 0x1234).unwrap();
        assert_eq!(page.load_u32(kusd::TICK_COUNT_MULTIPLIER).unwrap(), kusd::TICK_COUNT_MULTIPLIER_VALUE);
        assert_eq!(page.load_u32(kusd::ACTIVE_PROCESSOR_COUNT).unwrap(), 4);
        let t = TimeBase::new();
        let clock = Clock::start(page.clone(), t).unwrap();
        let first = read_ksystem_time(&page, kusd::SYSTEM_TIME);
        assert!(first > 134_102_592_000_000_000);
        std::thread::sleep(Clock::TICK * 3);
        let later = read_ksystem_time(&page, kusd::INTERRUPT_TIME);
        assert!(later >= 2 * kusd::TIME_INCREMENT, "interrupt time moved: {later}");
        let ticks = read_ksystem_time(&page, kusd::TICK_COUNT);
        assert!(ticks >= 2, "{ticks}");
        drop(clock);
        let stopped = read_ksystem_time(&page, kusd::INTERRUPT_TIME);
        std::thread::sleep(Clock::TICK * 2);
        assert_eq!(read_ksystem_time(&page, kusd::INTERRUPT_TIME), stopped, "stopped on drop");
    }
}
