//! What `NtQuerySystemInformation` and `NtQuerySystemInformationEx` answer
//! (M11, D1645), class by class, once [`crate::classes`] has checked the
//! call. Each value is the one minwine gives elsewhere for the same thing, or
//! the host's: the memory as `GlobalMemoryStatusEx` has it, the processors as
//! the topology (D777), the start of the clocks as the system's (`clock.rs`),
//! UTC as the time zone. No debugger is in the kernel.
//!
//! The classes' numbers and layouts are phnt's (inferred); how long each
//! answer is, is native run 52788880156's.

use guest_mem::to_bytes;
use nt_types::abi::{DynamicTimeZoneInformation, GroupAffinity, SystemProcessorInformation, TimeZoneInformation};
use nt_types::layout::PAGE_SIZE;
use nt_types::memory::*;
use nt_types::procinfo::*;
use nt_types::{Handle, NtStatus};

use crate::NtLayer;
use crate::classes::{Data, Place};

/// `KeQueryTimeIncrement`: 15.625 ms in 100 ns units.
pub(crate) const TIMER_RESOLUTION: u32 = 156_250;
/// `KeGetRecommendedSharedDataAlignment` on x64.
const SHARED_DATA_ALIGNMENT: u32 = 64;
/// `MmSystemRangeStart`: the first address of the kernel's half (inferred: it
/// is the architecture's, and says nothing about where anything is).
const SYSTEM_RANGE_START: u64 = 0xFFFF_8000_0000_0000;

/// The class `class` for a buffer that its row takes.
pub(crate) fn query(b: &NtLayer, class: u32, place: Place) -> Result<Data, NtStatus> {
    let length = place.length;
    let pages = u64::from(b.system.physical_pages);
    Ok(match class {
        // SystemNativeBasicInformation is the same for a 64-bit system.
        SYSTEM_BASIC_INFORMATION | 114 => to_bytes(&crate::info::basic(b)).into(),
        SYSTEM_PROCESSOR_INFORMATION => to_bytes(&crate::info::processor(b)).into(),
        // SystemEmulationProcessorInformation: the processor 32-bit code
        // has (inferred).
        63 => to_bytes(&SystemProcessorInformation {
            processor_architecture: PROCESSOR_ARCHITECTURE_INTEL,
            ..crate::info::processor(b)
        })
        .into(),
        // SystemTimeOfDayInformation, as much of it as is asked for.
        3 => {
            let mut bytes = to_bytes(&SystemTimeOfDay {
                boot_time: b.create_time,
                current_time: crate::threads::nt_now(),
                ..SystemTimeOfDay::default()
            });
            bytes.truncate(length as usize);
            bytes.into()
        }
        SYSTEM_PROCESS_INFORMATION => {
            Data::whole(crate::info::processes(b, place.buffer), length, NtStatus::INFO_LENGTH_MISMATCH)
        }
        SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION => {
            Data::records(crate::procinfo::processor_times(b)?, length, size_of::<ProcessorPerformance>())
        }
        // SystemFlagsInformation and SystemFlags2Information: no global flag
        // is set, as the PEB's NtGlobalFlag.
        9 | 207 => 0.into(),
        // SystemTimeAdjustmentInformation: the clock runs at its own rate.
        28 if length as usize == size_of::<TimeAdjustment>() => {
            to_bytes(&TimeAdjustment { adjustment: TIMER_RESOLUTION, increment: TIMER_RESOLUTION, disabled: 1 }).into()
        }
        // Its precise form counts in the performance counter's units, which
        // are 100 ns too.
        28 => words([u64::from(TIMER_RESOLUTION), u64::from(TIMER_RESOLUTION), 1]),
        // SystemKernelDebuggerInformation: not enabled, not present.
        35 => vec![0, 1].into(),
        // SystemKernelDebuggerInformationEx: allowed, enabled, present;
        // SystemKernelDebuggerFlags.
        149 => vec![0; 3].into(),
        163 => vec![0].into(),
        SYSTEM_REGISTRY_QUOTA_INFORMATION => crate::procinfo::registry_quota(b).into(),
        // SystemCurrentTimeZoneInformation, SystemDynamicTimeZoneInformation.
        44 => to_bytes(&utc()).into(),
        102 => to_bytes(&DynamicTimeZoneInformation {
            time_zone: utc(),
            time_zone_key_name: named("UTC"),
            dynamic_daylight_time_disabled: 0,
            _pad0: [0; 3],
        })
        .into(),
        // SystemRangeStartInformation.
        50 => SYSTEM_RANGE_START.to_le_bytes().to_vec().into(),
        // Windows succeeds and writes nothing for a normal user: among them
        // SystemVerifierInformation. It still wants a buffer.
        51 | 118 | 128 | 244 if place.buffer == 0 && length != 0 => return Err(NtStatus::ACCESS_VIOLATION),
        51 | 118 | 128 | 244 => Data::nothing(),
        // SystemNumaProcessorMap, SystemNumaAvailableMemory.
        55 | 60 => numa(b, class == 55, length).into(),
        // SystemRecommendedSharedDataAlignment.
        58 => SHARED_DATA_ALIGNMENT.into(),
        // SystemLogicalProcessorInformation.
        73 => Data::whole(b.topology().legacy(), length, NtStatus::INFO_LENGTH_MISMATCH),
        SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION | SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION => {
            cycles(b, class, length)?
        }
        // SystemProcessorBrandString.
        105 => {
            let mut brand = sys::cpu::brand().to_vec();
            brand.push(0);
            brand.into()
        }
        // SystemBasicPerformanceInformation, SystemMemoryUsageInformation,
        // SystemPhysicalMemoryInformation: all memory is available and
        // nothing is committed, as GlobalMemoryStatusEx says.
        123 => {
            to_bytes(&BasicPerformance { available: pages, commit_limit: pages, ..BasicPerformance::default() }).into()
        }
        182 => {
            let all = pages * PAGE_SIZE;
            to_bytes(&MemoryUsage {
                total_physical: all,
                available: all,
                resident_available: all,
                commit_limit: all,
                ..MemoryUsage::default()
            })
            .into()
        }
        184 => {
            let basic = crate::info::basic(b);
            let at = |page: u32| u64::from(page) * PAGE_SIZE;
            words([pages * PAGE_SIZE, at(basic.lowest_physical_page_number), at(basic.highest_physical_page_number)])
        }
        // SystemHandleCountInformation: processes, threads, handles, as the
        // process list counts them.
        253 => {
            let bytes: Vec<u8> = crate::info::counts(b).iter().flat_map(|n| n.to_le_bytes()).collect();
            bytes.into()
        }
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    })
}

/// The class `class` of the `Ex` call: the processors of a relationship or of
/// a group, the CPU sets, or the architectures programs may be of.
pub(crate) fn query_ex(b: &NtLayer, class: u32, input: &[u8], place: Place) -> Result<Data, NtStatus> {
    // A USHORT, the group; there is one.
    let group = || match input.first_chunk() {
        Some([0, 0]) => Ok(()),
        _ => Err(NtStatus::INVALID_PARAMETER),
    };
    let short = NtStatus::INFO_LENGTH_MISMATCH;
    match class {
        SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION => {
            let relationship = input.first_chunk().map(|r| u32::from_le_bytes(*r)).unwrap_or_default();
            // An unknown relationship: ERROR_GEN_FAILURE through kernelbase
            // (observed, run 48535403403, D781), STATUS_UNSUCCESSFUL's error.
            let records = b.topology().records(relationship).ok_or(NtStatus::UNSUCCESSFUL)?;
            Ok(Data::whole(records, place.length, short))
        }
        // The process changes nothing: no CPU set is allocated to one.
        SYSTEM_CPU_SET_INFORMATION => {
            process_given(b, input)?;
            Ok(Data::whole(b.topology().cpu_sets(), place.length, NtStatus::BUFFER_TOO_SMALL))
        }
        SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION => group().and_then(|()| query(b, class, place)),
        // SystemLogicalProcessorInformation.
        73 => group().and_then(|()| query(b, class, place)),
        SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION | SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION => {
            group().and_then(|()| cycles(b, class, place.length))
        }
        // SystemSupportedProcessorArchitectures and its second form.
        181 | 230 => Ok(architectures(process_given(b, input)?)),
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    }
}

/// Whether the process whose handle is in `input` is a 32-bit one; `None`
/// for NULL.
fn process_given(b: &NtLayer, input: &[u8]) -> Result<Option<bool>, NtStatus> {
    use crate::process::{Proc, process_of};
    let h = Handle(input.first_chunk().map(|h| u64::from_le_bytes(*h)).unwrap_or_default());
    if h == Handle::NULL {
        return Ok(None);
    }
    Ok(Some(match process_of(b, h, nt_types::sync::process::QUERY_LIMITED_INFORMATION)? {
        Proc::Current => b.wow64_peb != 0,
        Proc::Child(c) => b.engine.family().is_some_and(|f| f.wow64_peb_of_pid(c.pid) != 0),
    }))
}

/// `SYSTEM_SUPPORTED_PROCESSOR_ARCHITECTURES_INFORMATION`: the machine, then
/// whether the kernel is of it, programs may be, the system is and the
/// process is (phnt's bits; inferred, but that there are three, the last
/// zero, is the run's length).
fn architectures(process_is_wow64: Option<bool>) -> Data {
    const AMD64: u32 = 0x8664;
    const I386: u32 = 0x014C;
    const KERNEL: u32 = 1 << 16;
    const USER: u32 = 1 << 17;
    const NATIVE: u32 = 1 << 18;
    const PROCESS: u32 = 1 << 19;
    let of = |wow64: bool| if process_is_wow64 == Some(wow64) { PROCESS } else { 0 };
    let list = [AMD64 | KERNEL | USER | NATIVE | of(false), I386 | USER | of(true), 0];
    let bytes: Vec<u8> = list.iter().flat_map(|a| a.to_le_bytes()).collect();
    bytes.into()
}

/// The processors' idle or interrupt cycles, 8 bytes each.
fn cycles(b: &NtLayer, class: u32, length: u32) -> Result<Data, NtStatus> {
    let short = if length < 8 { NtStatus::BUFFER_TOO_SMALL } else { NtStatus::INFO_LENGTH_MISMATCH };
    Ok(Data::whole(crate::cycles::processors(b, class)?, length, short))
}

/// `SYSTEM_NUMA_INFORMATION`: the highest node, then for the nodes that fit
/// their processors or their memory: an equal share each, as
/// `GetNumaAvailableMemoryNodeEx` says.
fn numa(b: &NtLayer, processors: bool, length: u32) -> Vec<u8> {
    const HEAD: usize = 8;
    let topology = b.topology();
    let highest = topology.lps.iter().map(|l| l.node).max().unwrap_or(0);
    let share = u64::from(b.system.physical_pages) * PAGE_SIZE / u64::from(highest + 1);
    let node = |n: u32| match processors {
        true => to_bytes(&GroupAffinity { mask: topology.mask(|l| l.node == n), ..GroupAffinity::default() }),
        false => share.to_le_bytes().to_vec(),
    };
    let room = (length as usize).saturating_sub(HEAD) / node(0).len();
    let mut out = highest.to_le_bytes().to_vec();
    if room > 0 {
        out.resize(HEAD, 0);
        out.extend((0..=highest).take(room).flat_map(node));
    }
    out
}

fn words(values: [u64; 3]) -> Data {
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    bytes.into()
}

/// `text`, zero after it.
fn named<const N: usize>(text: &str) -> [u16; N] {
    let mut name = [0; N];
    for (d, c) in name.iter_mut().zip(text.encode_utf16()) {
        *d = c;
    }
    name
}

/// UTC, as ntdll's `RtlQueryTimeZoneInformation` gives it.
fn utc() -> TimeZoneInformation {
    let name = named("Coordinated Universal Time");
    TimeZoneInformation { standard_name: name, daylight_name: name, ..Default::default() }
}
