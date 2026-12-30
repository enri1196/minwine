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

use guest_mem::to_bytes;
use nt_abi::NtReply;
use nt_types::abi::{GroupAffinity, Plain, ProcessBasicInformation, UnicodeString};
use nt_types::layout::PAGE_SIZE;
use nt_types::procinfo::*;
use nt_types::sync::process as pr;
use nt_types::{Handle, NtStatus};

use crate::NtLayer;
use crate::classes::{Data, Place};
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

/// `NtQueryInformationProcess` of the process behind a handle, for a length
/// that the class takes and with the rights it needs ([`crate::classes`],
/// D1645). Another process answers what this one can know of it, else
/// `STATUS_NOT_SUPPORTED`.
pub(crate) fn query(b: &mut NtLayer, p: &Proc, class: u32, place: Place) -> Result<Data, NtStatus> {
    use nt_types::memory::*;
    let length = place.length;
    // The classes of any process.
    match class {
        PROCESS_BASIC_INFORMATION => return basic(b, p, length),
        PROCESS_DEBUG_OBJECT_HANDLE => return debug_object(b, p),
        PROCESS_IMAGE_FILE_NAME | PROCESS_IMAGE_FILE_NAME_WIN32 => {
            return crate::process::image_name(b, p, class == PROCESS_IMAGE_FILE_NAME, place);
        }
        PROCESS_TIMES => return Ok(to_bytes(&crate::process::times(b, p)).into()),
        PROCESS_WOW64_INFORMATION => {
            let peb32 = match p {
                Proc::Current => b.wow64_peb,
                Proc::Child(c) => b.engine.family().map_or(0, |f| f.wow64_peb_of_pid(c.pid)),
            };
            return Ok(u64::from(peb32).to_le_bytes().to_vec().into());
        }
        // All ones with a debugger (D1326).
        PROCESS_DEBUG_PORT => {
            let port = if debugger_of(b, p).is_some() { u64::MAX } else { 0 };
            return Ok(port.to_le_bytes().to_vec().into());
        }
        PROCESS_DEBUG_FLAGS => return Ok(u32::from(debugger_of(b, p) != Some(true)).into()),
        PROCESS_IO_COUNTERS => return Ok(to_bytes(&io_counters(p)?).into()),
        // ProcessSessionInformation.
        24 => return Ok(nt_types::sync::SESSION_ID.into()),
        // ProcessIoPriority and ProcessEffectiveIoPriority: normal, which
        // nothing changes.
        33 | 110 => return Ok(IO_PRIORITY_NORMAL.into()),
        // No process is critical.
        PROCESS_BREAK_ON_TERMINATION => return Ok(0.into()),
        // ProcessEffectivePagePriority is what was set.
        PROCESS_PAGE_PRIORITY | 111 => return Ok(with_settings(b, p, |s| s.memory_priority.into())),
        PROCESS_QUOTA_LIMITS => {
            let mut data = to_bytes(&with_settings(b, p, |s| s.quota()));
            data.truncate(length as usize);
            return Ok(data.into());
        }
        PROCESS_PRIORITY_BOOST => return Ok(with_settings(b, p, |s| u32::from(s.boost_disabled).into())),
        PROCESS_POWER_THROTTLING => return Ok(with_settings(b, p, |s| to_bytes(&s.throttling).into())),
        PROCESS_CYCLE_TIME | PROCESS_AFFINITY_UPDATE_MODE | PROCESS_GROUP_INFORMATION | PROCESS_DEFAULT_CPU_SETS => {
            return crate::cpu_sets::query_process(b, p, class, place);
        }
        _ if matches!(p, Proc::Child(_)) => return Err(NtStatus::NOT_SUPPORTED),
        _ => {}
    }
    let affinity = crate::info::affinity_mask(b.system.number_of_processors);
    Ok(match class {
        // The count, and with it its high watermark, which minwine does not
        // keep: the count again (D832). `ReturnLength` is the count's.
        PROCESS_HANDLE_COUNT => {
            let n = (b.handles.len() as u32).to_le_bytes();
            let mut data = [n, n].concat();
            data.truncate(length as usize);
            Data::from(data).telling(Some(4))
        }
        PROCESS_COOKIE => b.cookie.into(),
        // ProcessAffinityMask, or its GROUP_AFFINITY form: group 0.
        21 => {
            let mut data = to_bytes(&GroupAffinity { mask: affinity, ..GroupAffinity::default() });
            data.truncate(length as usize);
            data.into()
        }
        // ProcessLUIDDeviceMapsEnabled, as on every Windows since XP.
        28 => 1.into(),
        // ProcessImageInformation.
        37 => to_bytes(&b.image_information.ok_or(NtStatus::NOT_IMPLEMENTED)?).into(),
        // ProcessCommandLineInformation: how it was started.
        60 => string(&b.command_line, place),
        // ProcessProtectionInformation: not a protected process, a byte.
        61 => vec![0].into(),
        // ProcessAllowedCpuSetsInformation: none is allocated.
        67 => crate::cpu_sets::set_mask(0, length),
        // Nothing sets these: ProcessWx86Information,
        // ProcessMemoryAllocationMode, ProcessSubsystemInformation (Win32).
        19 | 46 | 75 => 0.into(),
        // ProcessInPrivate, ProcessHighGraphicsPriorityInformation,
        // ProcessRaiseUMExceptionOnInvalidHandleClose; their lengths are not
        // told.
        70 | 74 => Data::from(vec![0]).telling(None),
        71 => Data::from(0).telling(None),
        // ProcessChildProcessInformation: children are allowed.
        73 => vec![0; 3].into(),
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    })
}

/// `IoPriorityNormal`.
pub(crate) const IO_PRIORITY_NORMAL: u32 = 2;

/// `PROCESS_BASIC_INFORMATION`, or its extended form.
fn basic(b: &NtLayer, p: &Proc, length: u32) -> Result<Data, NtStatus> {
    let (basic, wow64) = match p {
        Proc::Current => (crate::info::process(b), b.wow64_peb != 0),
        Proc::Child(c) => {
            (crate::process::basic(b, c)?, b.engine.family().is_some_and(|f| f.wow64_peb_of_pid(c.pid) != 0))
        }
    };
    if length as usize == ProcessBasicInformation::SIZE {
        return Ok(to_bytes(&basic).into());
    }
    Ok(to_bytes(&ProcessExtendedBasicInformation {
        size: ProcessExtendedBasicInformation::SIZE as u64,
        basic,
        flags: if wow64 { EXTENDED_IS_WOW64 } else { 0 },
        ..Default::default()
    })
    .into())
}

/// Bytes and calls of the host process: what it read and wrote on the
/// program's behalf and its own. Linux does not count other operations.
fn io_counters(p: &Proc) -> Result<IoCounters, NtStatus> {
    let [read_operations, write_operations, read_bytes, write_bytes] = match p {
        Proc::Current => sys::process::io_of(std::process::id() as i32).map_err(|_| NtStatus::UNSUCCESSFUL)?,
        Proc::Child(c) => c.io_counters().ok_or(NtStatus::UNSUCCESSFUL)?,
    };
    Ok(IoCounters { read_operations, write_operations, read_bytes, write_bytes, ..IoCounters::default() })
}

/// A `UNICODE_STRING` with its text and a NUL after it, or how long that is.
pub(crate) fn string(units: &[u16], place: Place) -> Data {
    let at = place.buffer + UnicodeString::SIZE as u64;
    let mut out = to_bytes(&crate::objects::self_relative(units.len(), at, 2, false));
    out.extend(crate::objects::utf16_le(units));
    out.extend([0, 0]);
    Data::whole(out, place.length, NtStatus::INFO_LENGTH_MISMATCH)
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
fn debug_object(b: &mut NtLayer, p: &Proc) -> Result<Data, NtStatus> {
    let (status, handle) = match debugger_of(b, p) {
        None => (NtStatus::PORT_NOT_SET, Handle::NULL),
        Some(_) => (NtStatus::SUCCESS, crate::debug::closed_object(b)?),
    };
    Ok(Data { status, ..handle.0.to_le_bytes().to_vec().into() })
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

/// `SystemRegistryQuotaInformation`.
pub(crate) fn registry_quota(b: &NtLayer) -> Vec<u8> {
    to_bytes(&RegistryQuota {
        // Windows has no quota below its address space since XP; the
        // value it reports is not observed (inferred).
        allowed: u32::MAX,
        used: u32::try_from(b.registry.used_bytes()).unwrap_or(u32::MAX),
        paged_pool: 0,
    })
}

/// One record per processor of the topology, from `/proc/stat`. The kernel
/// time includes the idle time, as Windows'. A processor the host does not
/// name is all idle zeros.
pub(crate) fn processor_times(b: &NtLayer) -> Result<Vec<u8>, NtStatus> {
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
