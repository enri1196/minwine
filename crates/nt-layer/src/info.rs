//! `NtQueryInformationProcess` and `NtQuerySystemInformation`: the basic
//! classes (plan M3: "minimal"), and from M4 `ProcessCookie` and
//! `SystemProcessorInformation`.

use nt_types::abi::{Plain, SystemProcessorInformation};
use nt_types::layout::{
    ALLOCATION_GRANULARITY, GUEST_END, GUEST_START, PAGE_SIZE, process_basic_information as pbi,
    system_basic_information as sbi,
};
use nt_types::memory::{
    PROCESS_BASIC_INFORMATION, PROCESS_COOKIE, PROCESSOR_ARCHITECTURE_AMD64, SYSTEM_BASIC_INFORMATION,
    SYSTEM_PROCESSOR_INFORMATION,
};
use nt_types::{Handle, NtStatus};

use crate::{NtLayer, Object};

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

fn put(b: &mut [u8], off: usize, v: &[u8]) {
    b[off..off + v.len()].copy_from_slice(v);
}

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
    if length as usize != pbi::SIZE {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let mut out = vec![0u8; pbi::SIZE];
    put(&mut out, pbi::EXIT_STATUS, &NtStatus::PENDING.to_raw().to_le_bytes());
    put(&mut out, pbi::PEB_BASE_ADDRESS, &b.peb.to_le_bytes());
    put(&mut out, pbi::AFFINITY_MASK, &affinity_mask(b.system.number_of_processors).to_le_bytes());
    put(&mut out, pbi::BASE_PRIORITY, &NORMAL_PRIORITY.to_le_bytes());
    put(&mut out, pbi::UNIQUE_PROCESS_ID, &b.process_id.to_le_bytes());
    // No parent is visible to the guest.
    put(&mut out, pbi::INHERITED_FROM_UNIQUE_PROCESS_ID, &0u64.to_le_bytes());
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
    if length as usize != sbi::SIZE {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let s = &b.system;
    let mut out = vec![0u8; sbi::SIZE];
    put(&mut out, sbi::TIMER_RESOLUTION, &TIMER_RESOLUTION.to_le_bytes());
    put(&mut out, sbi::PAGE_SIZE, &(PAGE_SIZE as u32).to_le_bytes());
    put(&mut out, sbi::NUMBER_OF_PHYSICAL_PAGES, &s.physical_pages.to_le_bytes());
    put(&mut out, sbi::LOWEST_PHYSICAL_PAGE_NUMBER, &1u32.to_le_bytes());
    put(&mut out, sbi::HIGHEST_PHYSICAL_PAGE_NUMBER, &s.physical_pages.to_le_bytes());
    put(&mut out, sbi::ALLOCATION_GRANULARITY, &(ALLOCATION_GRANULARITY as u32).to_le_bytes());
    put(&mut out, sbi::MINIMUM_USER_MODE_ADDRESS, &GUEST_START.to_le_bytes());
    put(&mut out, sbi::MAXIMUM_USER_MODE_ADDRESS, &(GUEST_END - 1).to_le_bytes());
    put(&mut out, sbi::ACTIVE_PROCESSORS_AFFINITY_MASK, &affinity_mask(s.number_of_processors).to_le_bytes());
    out[sbi::NUMBER_OF_PROCESSORS] = s.number_of_processors.min(64) as u8;
    Ok(out)
}
