//! Cycle times (M11, D1107): `ThreadCycleTime`, `ProcessCycleTime` and the
//! processors' idle and interrupt cycles.
//!
//! Learn describes the counts as CPU clock cycles, says they are not to be
//! converted to time, and that a thread's include user and kernel mode.
//! Linux gives a thread's CPU time in nanoseconds; minwine converts it at
//! the rate of the time-stamp counter, which is what Windows counts with on
//! a processor with an invariant one (inferred), so a count compares with
//! `rdtsc` differences. Without an invariant counter the rate is the
//! processor's nominal clock.

use std::sync::OnceLock;
use std::time::Duration;

use nt_types::NtStatus;
use nt_types::memory::SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION;

use crate::NtLayer;

/// The shortest interval the counter's rate is measured over: reading the
/// two clocks takes well under a microsecond, so the rate is within 0.1%.
const MEASURE_NS: u64 = 2_000_000;

/// `cycles` in `ns` nanoseconds.
#[derive(Clone, Copy, Debug)]
struct Rate {
    cycles: u64,
    ns: u64,
}

/// The time-stamp counter against the monotonic clock since the layer was
/// made. The rate is fixed at the first query, so counts never go back.
#[derive(Debug)]
pub(crate) struct CycleClock {
    tsc: u64,
    ns: u64,
    rate: OnceLock<Rate>,
}

impl CycleClock {
    pub fn new() -> CycleClock {
        CycleClock { tsc: sys::tsc::read_ordered(), ns: sys::timer::monotonic_ns(), rate: OnceLock::new() }
    }

    fn rate(&self, b: &NtLayer) -> Rate {
        *self.rate.get_or_init(|| {
            if !sys::tsc::invariant() {
                // 1 GHz where the host tells no clock rate either.
                let mhz = b.topology().lps.first().map_or(0, |l| l.power.max_mhz);
                return Rate { cycles: if mhz == 0 { 1000 } else { u64::from(mhz) }, ns: 1000 };
            }
            let age = sys::timer::monotonic_ns().saturating_sub(self.ns);
            if age < MEASURE_NS {
                std::thread::sleep(Duration::from_nanos(MEASURE_NS - age));
            }
            let cycles = sys::tsc::read_ordered().saturating_sub(self.tsc);
            Rate { cycles, ns: sys::timer::monotonic_ns().saturating_sub(self.ns).max(1) }
        })
    }

    /// The cycles of `ns` nanoseconds of CPU time.
    pub fn cycles(&self, b: &NtLayer, ns: u64) -> u64 {
        let r = self.rate(b);
        (u128::from(ns) * u128::from(r.cycles) / u128::from(r.ns)) as u64
    }

    /// `THREAD_CYCLE_TIME_INFORMATION` and `PROCESS_CYCLE_TIME_INFORMATION`:
    /// `AccumulatedCycles` and `CurrentCycleCount`, the counter now (phnt's
    /// fields; inferred).
    pub fn information(&self, b: &NtLayer, ns: u64) -> Vec<u8> {
        [self.cycles(b, ns), sys::tsc::read_ordered()].iter().flat_map(|v| v.to_le_bytes()).collect()
    }
}

/// `SystemProcessorIdleCycleTimeInformation` or
/// `SystemProcessorCycleTimeInformation`: a `ULONG64` per processor of the
/// group in `input`, minwine's one group being 0. The host's idle time, or
/// its interrupt and softirq time (Windows' DPCs), of the Linux CPU behind
/// each processor; it moves in clock ticks, usually 10 ms. A host CPU that
/// is not there counts 0.
pub(crate) fn processors(b: &NtLayer, class: u32, input: &[u8]) -> Result<Vec<u8>, NtStatus> {
    if input != 0u16.to_le_bytes() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let host = sys::cputime::processors().map_err(|_| NtStatus::UNSUCCESSFUL)?;
    let of = |i: usize, cpu: Option<u32>| match cpu {
        Some(cpu) => host.iter().find(|p| p.cpu == cpu),
        None => host.get(i),
    };
    let ns = |p: &sys::cputime::Processor| {
        if class == SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION { p.idle_ns } else { p.interrupt_ns }
    };
    let lps = b.topology().lps.iter().enumerate();
    Ok(lps.flat_map(|(i, l)| b.cycles.cycles(b, of(i, l.host).map_or(0, ns)).to_le_bytes()).collect())
}
