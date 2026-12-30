//! The process's scheduling information classes (M11, D1107):
//! `ProcessDefaultCpuSetsInformation`, `ProcessAffinityUpdateMode`,
//! `ProcessGroupInformation` and `ProcessCycleTime`.
//!
//! The default CPU sets are recorded and reported back, as the affinity is
//! (D75), and place no thread. minwine has one processor group, so the
//! affinity update mode, which on Windows spreads a process over groups, has
//! nothing to change either.
//!
//! Learn gives the functions and their access rights; the classes' numbers
//! and layouts are phnt's and the statuses are inferred.

use nt_types::memory::{
    PROCESS_AFFINITY_UPDATE_MODE, PROCESS_CYCLE_TIME, PROCESS_DEFAULT_CPU_SETS, PROCESS_GROUP_INFORMATION,
};
use nt_types::sync::process as pr;
use nt_types::{Handle, NtStatus};

use crate::NtLayer;
use crate::classes::{Data, Place};
use crate::info::affinity_mask;
use crate::process::{Proc, process_of};

/// `PROCESS_AFFINITY_ENABLE_AUTO_UPDATE`, the only flag.
const ENABLE_AUTO_UPDATE: u32 = 1;

/// What the process set about its processors.
#[derive(Debug, Default)]
pub(crate) struct ProcessCpuSets {
    /// The default CPU sets, a bit per processor; 0 for none.
    default: u64,
    /// The affinity update mode set last; `None` (off) until then.
    auto_update: Option<bool>,
}

/// `NtQueryInformationProcess` of the four classes above. Another process
/// answers its group and its cycle time (from its CPU time in clock ticks);
/// its CPU sets and update mode are not known here: `STATUS_NOT_SUPPORTED`.
/// This process's cycles include the runtime's own threads'.
pub(crate) fn query_process(b: &NtLayer, p: &Proc, class: u32, place: Place) -> Result<Data, NtStatus> {
    let length = place.length;
    Ok(match (class, p) {
        // The groups are an array: a longer buffer is fine, a shorter one
        // gets the length needed, which is always told, and an odd length
        // is no array.
        (PROCESS_GROUP_INFORMATION, _) => match length {
            _ if place.return_length.is_none() => return Err(NtStatus::INVALID_PARAMETER),
            0 => Data::refused(NtStatus::BUFFER_TOO_SMALL, Some(2)),
            n if n % 2 != 0 => return Err(NtStatus::INVALID_PARAMETER),
            _ => vec![0; 2].into(),
        },
        (PROCESS_CYCLE_TIME, Proc::Current) => b.cycles.information(b, sys::cputime::process_ns()).into(),
        (PROCESS_CYCLE_TIME, Proc::Child(c)) => {
            let [_, _, kernel, user] = c.times();
            b.cycles.information(b, (kernel + user).saturating_mul(100)).into()
        }
        (_, Proc::Child(_)) => return Err(NtStatus::NOT_SUPPORTED),
        (PROCESS_DEFAULT_CPU_SETS, Proc::Current) => set_mask(b.cpu_sets.default, length),
        (_, Proc::Current) => u32::from(b.cpu_sets.auto_update == Some(true)).into(),
    })
}

/// A mask of CPU sets, 64 a `ULONG64`, for a buffer of any number of them,
/// none too: what is needed is one.
pub(crate) fn set_mask(sets: u64, length: u32) -> Data {
    let mut data = sets.to_le_bytes().to_vec();
    data.resize(length as usize, 0);
    Data::from(data).telling(Some(8))
}

/// `NtSetInformationProcess` of the default CPU sets or the affinity update
/// mode (`None`: another class); nt-abi checked and copied `data`.
///
/// - The sets need `PROCESS_SET_LIMITED_INFORMATION` (Learn), which
///   `PROCESS_SET_INFORMATION` implies (inferred, as for a thread); 0 clears
///   them, a processor there is not is `STATUS_INVALID_PARAMETER`.
/// - The mode needs `PROCESS_SET_INFORMATION` and the current process
///   (Learn: the handle must be `GetCurrentProcess`'). Learn: once a process
///   has turned the update off, it cannot be turned on again; that this is
///   `STATUS_ACCESS_DENIED` is inferred.
pub(crate) fn set_process(b: &mut NtLayer, h: Handle, class: u32, data: &[u8]) -> Option<Result<NtStatus, NtStatus>> {
    let value = data.iter().rev().fold(0u64, |v, &x| v << 8 | u64::from(x));
    let current = |p| match p {
        Proc::Current => Ok(()),
        Proc::Child(_) => Err(NtStatus::NOT_SUPPORTED),
    };
    Some(match class {
        PROCESS_DEFAULT_CPU_SETS => (|| {
            let p = match process_of(b, h, pr::SET_LIMITED_INFORMATION) {
                Err(NtStatus::ACCESS_DENIED) => process_of(b, h, pr::SET_INFORMATION),
                r => r,
            };
            current(p?)?;
            if value & !affinity_mask(b.system.number_of_processors) != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            b.cpu_sets.default = value;
            Ok(NtStatus::SUCCESS)
        })(),
        PROCESS_AFFINITY_UPDATE_MODE => (|| {
            current(process_of(b, h, pr::SET_INFORMATION)?)?;
            let on = match value as u32 {
                0 => false,
                ENABLE_AUTO_UPDATE => true,
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            if on && b.cpu_sets.auto_update == Some(false) {
                return Err(NtStatus::ACCESS_DENIED);
            }
            b.cpu_sets.auto_update = Some(on);
            Ok(NtStatus::SUCCESS)
        })(),
        _ => return None,
    })
}
