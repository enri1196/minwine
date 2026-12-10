//! `NtQueryInformationProcess` and `NtQuerySystemInformation`: the basic
//! classes (plan M3: "minimal"), and from M4 `ProcessCookie` and
//! `SystemProcessorInformation`.

use nt_types::abi::{Plain, ProcessBasicInformation, SystemBasicInformation, SystemProcessorInformation};
use nt_types::layout::{ALLOCATION_GRANULARITY, GUEST_END, GUEST_START, PAGE_SIZE};
use nt_types::memory::{
    PROCESS_BASIC_INFORMATION, PROCESS_COOKIE, PROCESSOR_ARCHITECTURE_AMD64, SYSTEM_BASIC_INFORMATION,
    SYSTEM_CPU_SET_INFORMATION, SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION, SYSTEM_PROCESSOR_INFORMATION,
};
use nt_types::{Handle, NtStatus};

use crate::{NtLayer, NtReply, Object, Output};

/// One past the last `PROCESSINFOCLASS`/`SYSTEM_INFORMATION_CLASS` value
/// treated as known: valid classes we do not implement fail with
/// `STATUS_NOT_IMPLEMENTED`, larger values with `STATUS_INVALID_INFO_CLASS`.
/// 10.0.26100's, from native run r1 of `m9_version_probe` (D597):
/// `classes-process-query` answers `STATUS_INVALID_INFO_CLASS` from 118
/// (117 the last valid class), `classes-system-query` for 254 and 255 (253
/// the last valid one; r1 probed 0 to 255).
const MAX_PROCESS_CLASS: u32 = 118;
const MAX_SYSTEM_CLASS: u32 = 254;

/// `KeQueryTimeIncrement`: 15.625 ms in 100 ns units.
const TIMER_RESOLUTION: u32 = 156_250;
/// `KPRIORITY` of a normal-priority process.
pub(crate) const NORMAL_PRIORITY: u32 = 8;

pub(crate) fn affinity_mask(processors: u32) -> u64 {
    if processors >= 64 { u64::MAX } else { (1u64 << processors.max(1)) - 1 }
}

pub(crate) fn query_process(b: &NtLayer, h: Handle, class: u32, length: u32, buffer: u64) -> Result<Vec<u8>, NtStatus> {
    if h != Handle::CURRENT_PROCESS {
        // Only the current process exists: a thread or a file is the wrong
        // type, anything else invalid.
        if h == Handle::CURRENT_THREAD {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        if !matches!(b.handles.get(h)?.object, Object::Process) {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
    }
    match class {
        PROCESS_BASIC_INFORMATION => {}
        PROCESS_COOKIE => {
            if length != 4 {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            if !buffer.is_multiple_of(4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            return Ok(b.cookie.to_le_bytes().to_vec());
        }
        c if c < MAX_PROCESS_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    }
    if length as usize != ProcessBasicInformation::SIZE {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let mut out = vec![0u8; ProcessBasicInformation::SIZE];
    ProcessBasicInformation {
        exit_status: NtStatus::PENDING.to_raw(),
        peb_base_address: b.peb,
        affinity_mask: affinity_mask(b.system.number_of_processors),
        base_priority: NORMAL_PRIORITY as i32,
        unique_process_id: b.process_id,
        // No parent is visible to the guest.
        inherited_from_unique_process_id: 0,
        ..Default::default()
    }
    .write_to(&mut out);
    Ok(out)
}

pub(crate) fn query_system(b: &NtLayer, class: u32, length: u32, buffer: u64) -> Result<Vec<u8>, NtStatus> {
    match class {
        SYSTEM_BASIC_INFORMATION => {}
        SYSTEM_PROCESSOR_INFORMATION => {
            if length as usize != SystemProcessorInformation::SIZE {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            if !buffer.is_multiple_of(4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            let mut out = vec![0u8; SystemProcessorInformation::SIZE];
            SystemProcessorInformation {
                processor_architecture: PROCESSOR_ARCHITECTURE_AMD64,
                // A family 6 processor, as most x86-64 CPUs report; the
                // host's model is not exposed.
                processor_level: 6,
                maximum_processors: b.system.number_of_processors.min(64) as u16,
                ..Default::default()
            }
            .write_to(&mut out);
            return Ok(out);
        }
        c if c < MAX_SYSTEM_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    }
    if length as usize != SystemBasicInformation::SIZE {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let s = &b.system;
    let mut out = vec![0u8; SystemBasicInformation::SIZE];
    SystemBasicInformation {
        timer_resolution: TIMER_RESOLUTION,
        page_size: PAGE_SIZE as u32,
        number_of_physical_pages: s.physical_pages,
        lowest_physical_page_number: 1,
        highest_physical_page_number: s.physical_pages,
        allocation_granularity: ALLOCATION_GRANULARITY as u32,
        minimum_user_mode_address: GUEST_START,
        maximum_user_mode_address: GUEST_END - 1,
        active_processors_affinity_mask: affinity_mask(s.number_of_processors),
        number_of_processors: s.number_of_processors.min(64) as u8,
        ..Default::default()
    }
    .write_to(&mut out);
    Ok(out)
}

/// `NtQuerySystemInformationEx` (D777): the processor records for the
/// `LOGICAL_PROCESSOR_RELATIONSHIP` in `input`, or the CPU sets (the input
/// an optional process handle, which changes nothing: no CPU set is
/// allocated). A short buffer is `STATUS_INFO_LENGTH_MISMATCH` with the
/// length needed; another class is `STATUS_INVALID_INFO_CLASS` (inferred:
/// phnt's class numbers, and the statuses, are not observed).
pub(crate) fn query_system_ex(
    b: &NtLayer,
    class: u32,
    input: &[u8],
    buffer: u64,
    length: u32,
    return_length: Option<guest_mem::GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let data = match class {
        SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION => {
            let relationship: [u8; 4] = input.try_into().map_err(|_| NtStatus::INVALID_PARAMETER)?;
            // An unknown relationship: ERROR_GEN_FAILURE through kernelbase
            // (observed, run 48535403403, D781), STATUS_UNSUCCESSFUL's error.
            b.topology().records(u32::from_le_bytes(relationship)).ok_or(NtStatus::UNSUCCESSFUL)?
        }
        SYSTEM_CPU_SET_INFORMATION => {
            if !matches!(input.len(), 0 | 8) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            b.topology().cpu_sets()
        }
        c if c < MAX_SYSTEM_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    let mut outputs = Vec::new();
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, data.len() as u32));
    }
    if (length as usize) < data.len() {
        return Ok(NtReply::Out { status: NtStatus::INFO_LENGTH_MISMATCH, outputs });
    }
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    if !data.is_empty() {
        outputs.insert(0, Output::new(buffer, data));
    }
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// `POWER_INFORMATION_LEVEL` `ProcessorInformation`.
pub const PROCESSOR_INFORMATION: u32 = 11;

/// `MinwinePowerInformation` (D778), powrprof's `CallNtPowerInformation`:
/// `ProcessorInformation`, a
/// `PROCESSOR_POWER_INFORMATION` per processor (the topology's, D777);
/// a buffer short of them all is `STATUS_BUFFER_TOO_SMALL` (observed,
/// native run 48516471360). Other levels are `STATUS_NOT_SUPPORTED`: a
/// limit of minwine's (D770).
pub(crate) fn power(b: &NtLayer, level: u32, output: u64, length: u32) -> Result<NtReply, NtStatus> {
    if level != PROCESSOR_INFORMATION {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let data = b.topology().power_information();
    if (length as usize) < data.len() {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    if output == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::new(output, data)] })
}
