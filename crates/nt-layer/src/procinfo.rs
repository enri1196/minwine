//! What a process is told about itself and set to (M11, D1112): the quota
//! limits with the working set sizes, I/O counters, the debug port, the
//! priority boost, the memory priority, power throttling and whether it is
//! critical; and of the system the processors' times and the registry quota.
//!
//! The settings are kept and read back. Documented as hints or as limits
//! the memory manager may ignore, they change nothing here, except that the
//! minimum working set bounds `VirtualLock` (D1111). They belong to the
//! process's object in this process: what one process sets on another, the
//! other does not see (`limit process-settings-other`).

use std::sync::MutexGuard;

use guest_mem::{GuestPtr, to_bytes};
use nt_abi::{NtReply, Output};
use nt_types::abi::Plain;
use nt_types::layout::PAGE_SIZE;
use nt_types::procinfo::*;
use nt_types::sync::process as pr;
use nt_types::{Handle, NtStatus};

use crate::NtLayer;
use crate::process::{Proc, process_of};

/// A process's settings, with Windows' documented defaults.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub boost_disabled: bool,
    pub memory_priority: u32,
    pub throttling: PowerThrottling,
    /// Minimum and maximum working set, in bytes.
    pub working_set: (u64, u64),
    /// `QUOTA_LIMITS_HARDWS_*`: one of each pair.
    pub working_set_flags: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            boost_disabled: false,
            memory_priority: MEMORY_PRIORITY_NORMAL,
            throttling: PowerThrottling { version: POWER_THROTTLING_VERSION, control_mask: 0, state_mask: 0 },
            working_set: (DEFAULT_WORKING_SET_MIN, DEFAULT_WORKING_SET_MAX),
            working_set_flags: HARDWS_MIN_DISABLE | HARDWS_MAX_DISABLE,
        }
    }
}

impl Settings {
    /// The working set part of `SetProcessWorkingSetSizeEx` (its page): both
    /// sizes -1 trim the set, which changes no limit; the minimum is above 0
    /// and at most the maximum; a minimum below 20 pages is 20 pages, a
    /// maximum below 13 pages 13; the enable and disable flag of a pair
    /// exclude each other. The statuses are observed (native run
    /// 51620172278, `ws-*`), as is that `QUOTA_LIMITS_USE_DEFAULT_LIMITS` is
    /// taken; that it changes nothing, and that a pair without a flag keeps
    /// its state, are inferred.
    fn set_quota(&mut self, q: &QuotaLimitsEx, physical: u64) -> Result<(), NtStatus> {
        const VALID: u32 =
            HARDWS_MIN_ENABLE | HARDWS_MIN_DISABLE | HARDWS_MAX_ENABLE | HARDWS_MAX_DISABLE | USE_DEFAULT_LIMITS;
        let both = |pair: u32| q.flags & pair == pair;
        let (min_pair, max_pair) = (HARDWS_MIN_ENABLE | HARDWS_MIN_DISABLE, HARDWS_MAX_ENABLE | HARDWS_MAX_DISABLE);
        if q.flags & !VALID != 0 || both(min_pair) || both(max_pair) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let (min, max) = (q.min_working_set, q.max_working_set);
        if (min, max) == (u64::MAX, u64::MAX) {
            return Ok(());
        }
        if min == 0 || min > max {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let pages = |v: u64| v.checked_next_multiple_of(PAGE_SIZE).unwrap_or(!(PAGE_SIZE - 1));
        let min = pages(min).max(LEAST_WORKING_SET_MIN);
        if min > physical {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        self.working_set = (min, pages(max).max(LEAST_WORKING_SET_MAX).max(min).min(physical));
        for pair in [min_pair, max_pair] {
            if q.flags & pair != 0 {
                self.working_set_flags = self.working_set_flags & !pair | q.flags & pair;
            }
        }
        Ok(())
    }

    fn quota(&self) -> QuotaLimitsEx {
        QuotaLimitsEx {
            paged_pool: u64::MAX,
            non_paged_pool: u64::MAX,
            min_working_set: self.working_set.0,
            max_working_set: self.working_set.1,
            pagefile: u64::MAX,
            time_limit: u64::MAX,
            flags: self.working_set_flags,
            ..QuotaLimitsEx::default()
        }
    }
}

/// The settings behind a process handle.
fn with_settings<R>(b: &mut NtLayer, p: &Proc, f: impl FnOnce(&mut Settings) -> R) -> R {
    match p {
        Proc::Current => f(&mut b.settings),
        Proc::Child(c) => {
            let mut s: MutexGuard<'_, Settings> = c.settings.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut s)
        }
    }
}

/// The classes of `NtQueryInformationProcess` served here (`None`: another
/// module's). The length, the alignment, then the handle; needs
/// `PROCESS_QUERY_LIMITED_INFORMATION`, the debug port
/// `PROCESS_QUERY_INFORMATION`.
pub(crate) fn query(
    b: &mut NtLayer,
    h: Handle,
    class: u32,
    length: u32,
    buffer: u64,
) -> Option<Result<Vec<u8>, NtStatus>> {
    let (fits, align): (&[usize], u64) = match class {
        PROCESS_QUOTA_LIMITS => (&[QUOTA_LIMITS_SIZE, QuotaLimitsEx::SIZE], 8),
        PROCESS_IO_COUNTERS => (&[IoCounters::SIZE], 8),
        PROCESS_DEBUG_PORT => (&[8], 8),
        PROCESS_DEBUG_FLAGS => (&[4], 4),
        PROCESS_PRIORITY_BOOST | PROCESS_BREAK_ON_TERMINATION | PROCESS_PAGE_PRIORITY => (&[4], 4),
        PROCESS_POWER_THROTTLING => (&[PowerThrottling::SIZE], 4),
        _ => return None,
    };
    let mut run = || {
        if !fits.contains(&(length as usize)) {
            return Err(NtStatus::INFO_LENGTH_MISMATCH);
        }
        if !buffer.is_multiple_of(align) {
            return Err(NtStatus::DATATYPE_MISALIGNMENT);
        }
        let debugger = matches!(class, PROCESS_DEBUG_PORT | PROCESS_DEBUG_FLAGS);
        let needed = if debugger { pr::QUERY_INFORMATION } else { pr::QUERY_LIMITED_INFORMATION };
        let p = process_of(b, h, needed)?;
        if debugger {
            let by = debugger_of(b, &p);
            return Ok(if class == PROCESS_DEBUG_PORT {
                // All ones with a debugger (D1326).
                (if by.is_some() { u64::MAX } else { 0 }).to_le_bytes().to_vec()
            } else {
                u32::from(by != Some(true)).to_le_bytes().to_vec()
            });
        }
        if class == PROCESS_IO_COUNTERS {
            // Bytes and calls of the host process: what it read and wrote on
            // the program's behalf and its own. Linux does not count other
            // operations.
            let [read_ops, write_ops, read_bytes, write_bytes] = match &p {
                Proc::Current => sys::process::io_of(std::process::id() as i32).map_err(|_| NtStatus::UNSUCCESSFUL)?,
                Proc::Child(c) => c.io_counters().ok_or(NtStatus::UNSUCCESSFUL)?,
            };
            return Ok(to_bytes(&IoCounters {
                read_operations: read_ops,
                write_operations: write_ops,
                read_bytes,
                write_bytes,
                ..IoCounters::default()
            }));
        }
        Ok(with_settings(b, &p, |s| match class {
            PROCESS_QUOTA_LIMITS => {
                let mut data = to_bytes(&s.quota());
                data.truncate(length as usize);
                data
            }
            PROCESS_PRIORITY_BOOST => u32::from(s.boost_disabled).to_le_bytes().to_vec(),
            PROCESS_PAGE_PRIORITY => s.memory_priority.to_le_bytes().to_vec(),
            PROCESS_POWER_THROTTLING => to_bytes(&s.throttling),
            // No process is critical.
            _ => vec![0; 4],
        }))
    };
    Some(run())
}

/// Whether the process has a debugger, and for itself only.
fn debugger_of(b: &NtLayer, p: &Proc) -> Option<bool> {
    let pid = match p {
        Proc::Current => b.process_id as u32,
        Proc::Child(c) => c.pid,
    };
    b.engine.family().and_then(|f| f.debugged(pid))
}

/// `NtQueryInformationProcess(ProcessDebugObjectHandle)`:
/// `STATUS_PORT_NOT_SET` and NULL without a debugger. With one, a handle to a
/// debug object that is not the debugger's own: that one lives in the
/// debugger, and no call can act on it from here (`STATUS_DEBUGGER_INACTIVE`,
/// inferred, `limit debug-object-of-debuggee`).
pub(crate) fn debug_object(
    b: &mut NtLayer,
    h: Handle,
    length: u32,
    buffer: u64,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    if length != 8 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let p = process_of(b, h, pr::QUERY_INFORMATION)?;
    let (status, handle) = match debugger_of(b, &p) {
        None => (NtStatus::PORT_NOT_SET, Handle::NULL),
        Some(_) => (NtStatus::SUCCESS, crate::debug::closed_object(b)?),
    };
    let mut outputs = vec![Output::new(buffer, handle.0.to_le_bytes().to_vec())];
    outputs.extend(return_length.map(|l| Output::u32(l, 8)));
    Ok(NtReply::Out { status, outputs })
}

/// The classes of `NtSetInformationProcess` served here, their buffers
/// already checked and copied by nt-abi (`None`: another module's).
/// The quota limits need `PROCESS_SET_QUOTA`, the rest
/// `PROCESS_SET_INFORMATION`.
pub(crate) fn set(b: &mut NtLayer, h: Handle, class: u32, data: &[u8]) -> Option<Result<NtReply, NtStatus>> {
    let needed = match class {
        PROCESS_QUOTA_LIMITS => pr::SET_QUOTA,
        PROCESS_PRIORITY_BOOST | PROCESS_PAGE_PRIORITY | PROCESS_POWER_THROTTLING => pr::SET_INFORMATION,
        _ => return None,
    };
    let physical = u64::from(b.system.physical_pages) * PAGE_SIZE;
    let mut run = || {
        let p = process_of(b, h, needed)?;
        let word = || data.first_chunk::<4>().map(|&b| u32::from_le_bytes(b)).ok_or(NtStatus::INFO_LENGTH_MISMATCH);
        with_settings(b, &p, |s| match class {
            PROCESS_QUOTA_LIMITS => {
                // The short form is the long one's head, without flags.
                let mut whole = data.to_vec();
                whole.resize(QuotaLimitsEx::SIZE, 0);
                let q = QuotaLimitsEx::read_from(&whole).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?;
                s.set_quota(&q, physical)
            }
            PROCESS_PRIORITY_BOOST => {
                s.boost_disabled = word()? != 0;
                Ok(())
            }
            PROCESS_PAGE_PRIORITY => match word()? {
                p @ MEMORY_PRIORITY_VERY_LOW..=MEMORY_PRIORITY_NORMAL => {
                    s.memory_priority = p;
                    Ok(())
                }
                _ => Err(NtStatus::INVALID_PARAMETER),
            },
            _ => {
                let t = PowerThrottling::read_from(data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?;
                // The documented version and mechanisms; a state without its
                // control bit is refused (inferred).
                if t.version != POWER_THROTTLING_VERSION
                    || t.control_mask & !POWER_THROTTLING_VALID != 0
                    || t.state_mask & !t.control_mask != 0
                {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                s.throttling = t;
                Ok(())
            }
        })?;
        Ok(NtReply::Status(NtStatus::SUCCESS))
    };
    Some(run())
}

/// The classes of `NtQuerySystemInformation` served here (`None`: another
/// module's): `SystemProcessorPerformanceInformation`, the whole records
/// that fit, at least one, and `SystemRegistryQuotaInformation`.
pub(crate) fn query_system(
    b: &NtLayer,
    class: u32,
    buffer: GuestPtr<u8>,
    length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Option<Result<NtReply, NtStatus>> {
    let mut data = match class {
        SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION => match processor_times(b) {
            Ok(d) => d,
            Err(s) => return Some(Err(s)),
        },
        SYSTEM_REGISTRY_QUOTA_INFORMATION => to_bytes(&RegistryQuota {
            // Windows has no quota below its address space since XP; the
            // value it reports is not observed (inferred).
            allowed: u32::MAX,
            used: u32::try_from(b.registry.used_bytes()).unwrap_or(u32::MAX),
            paged_pool: 0,
        }),
        _ => return None,
    };
    let mut outputs = Vec::new();
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, data.len() as u32));
    }
    let fits = if class == SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION {
        length as usize / ProcessorPerformance::SIZE * ProcessorPerformance::SIZE
    } else if length as usize == data.len() {
        data.len()
    } else {
        0
    };
    if fits == 0 {
        return Some(Ok(NtReply::Out { status: NtStatus::INFO_LENGTH_MISMATCH, outputs }));
    }
    if !buffer.addr().is_multiple_of(4) {
        return Some(Err(NtStatus::DATATYPE_MISALIGNMENT));
    }
    data.truncate(fits);
    outputs.insert(0, Output::new(buffer.addr(), data));
    Some(Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs }))
}

/// One record per processor of the topology, from `/proc/stat`. The kernel
/// time includes the idle time, as Windows'. A processor the host does not
/// name is all idle zeros.
fn processor_times(b: &NtLayer) -> Result<Vec<u8>, NtStatus> {
    let times = sys::process::cpu_times().map_err(|_| NtStatus::UNSUCCESSFUL)?;
    let of = |host: Option<u32>| times.iter().find(|(n, _)| Some(*n) == host).map(|(_, t)| *t);
    Ok(b.topology()
        .lps
        .iter()
        .flat_map(|lp| {
            let r = of(lp.host).map_or_else(ProcessorPerformance::default, |t| ProcessorPerformance {
                idle_time: t.idle as i64,
                kernel_time: (t.kernel + t.idle) as i64,
                user_time: t.user as i64,
                interrupt_time: t.interrupt as i64,
                ..ProcessorPerformance::default()
            });
            to_bytes(&r)
        })
        .collect())
}

impl NtLayer {
    /// This process's minimum working set in bytes: `VirtualLock`'s bound.
    pub fn working_set_minimum(&self) -> u64 {
        self.settings.working_set.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: u64 = PAGE_SIZE;

    #[test]
    fn working_set_sizes_are_checked_raised_and_kept() {
        let phys = 1 << 30;
        let q = |min: u64, max: u64, flags: u32| QuotaLimitsEx {
            min_working_set: min,
            max_working_set: max,
            flags,
            ..QuotaLimitsEx::default()
        };
        let mut s = Settings::default();
        assert_eq!((s.working_set, s.working_set_flags), ((204_800, 1_413_120), 10), "the documented defaults");
        assert_eq!(s.set_quota(&q(100 * P, 200 * P + 1, 0), phys), Ok(()));
        assert_eq!((s.working_set, s.working_set_flags), ((100 * P, 201 * P), 10));
        // Raised to 20 and 13 pages.
        assert_eq!(s.set_quota(&q(1, 1, HARDWS_MIN_ENABLE), phys), Ok(()));
        assert_eq!((s.working_set, s.working_set_flags), ((20 * P, 20 * P), 9));
        // A trim changes no limit.
        assert_eq!(s.set_quota(&q(u64::MAX, u64::MAX, 0), phys), Ok(()));
        assert_eq!(s.working_set, (20 * P, 20 * P));
        for (what, bad) in [
            ("no minimum", q(0, P, 0)),
            ("minimum above maximum", q(2 * P, P, 0)),
            ("unknown flag", q(P, P, 32)),
            ("both minimum flags", q(P, P, 3)),
            ("both maximum flags", q(P, P, 12)),
        ] {
            assert_eq!(s.set_quota(&bad, phys), Err(NtStatus::INVALID_PARAMETER), "{what}");
        }
        assert_eq!(s.set_quota(&q(phys + P, u64::MAX, 0), phys), Err(NtStatus::INSUFFICIENT_RESOURCES));
        assert_eq!(s.set_quota(&q(P, u64::MAX - 1, USE_DEFAULT_LIMITS), phys), Ok(()));
        assert_eq!(s.working_set, (20 * P, phys), "no more than there is");
    }
}
