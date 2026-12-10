//! The processors' layout (M10, D777): `GetLogicalProcessorInformationEx`
//! and `GetSystemCpuSetInformation` over `NtQuerySystemInformationEx`
//! (nt-layer `topology.rs` builds the records), and the thread calls that
//! name processors: `SetThreadSelectedCpuSets` and `SetThreadInformation`.
//!
//! minwine applies no thread placement (`SetThreadAffinityMask` is recorded,
//! not applied) and no power or memory priority: these calls check their
//! arguments and change nothing. Observed (native run 48535403403, D781):
//! an unknown relationship is `ERROR_GEN_FAILURE`; a CPU set id that is not
//! one is `ERROR_CPU_SET_INVALID`; a bad throttling version and a wrong
//! `SetThreadInformation` size are `ERROR_INVALID_PARAMETER`. Inferred: a
//! NULL length pointer and an unknown class are `ERROR_INVALID_PARAMETER`.

use guest_common::ptr::{GuestPtr, addr_of, read_u32, write_u32};
use nt_types::NtStatus;
use nt_types::abi::{NumaNodeRelationship, SystemCpuSetInformation};
use nt_types::memory::{SYSTEM_CPU_SET_INFORMATION, SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION};

use crate::base::{FALSE, TRUE, err, fail, nt_error};
use crate::imports;

/// `ERROR_CPU_SET_INVALID`.
const ERROR_CPU_SET_INVALID: u32 = 813;
/// `THREAD_INFORMATION_CLASS`.
const THREAD_MEMORY_PRIORITY: u32 = 0;
const THREAD_POWER_THROTTLING: u32 = 3;
/// `MEMORY_PRIORITY_VERY_LOW` to `MEMORY_PRIORITY_NORMAL`.
const MEMORY_PRIORITIES: core::ops::RangeInclusive<u32> = 1..=5;
/// `THREAD_POWER_THROTTLING_CURRENT_VERSION`.
const POWER_THROTTLING_VERSION: u32 = 1;
/// `THREAD_POWER_THROTTLING_EXECUTION_SPEED`, the only state (Learn).
const POWER_THROTTLING_VALID: u32 = 0x1;
/// The most CPU sets: one per processor, at most 64.
const MAX_SETS: usize = 64;

/// One `NtQuerySystemInformationEx` into a caller's buffer with an in/out
/// length: TRUE, or FALSE with `ERROR_INSUFFICIENT_BUFFER` and the length
/// needed (Learn), or the status's error.
fn query(class: u32, input: u64, input_length: u32, buffer: u64, returned: u64, in_out: bool) -> u32 {
    if returned == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let length = if in_out { read_u32(returned) } else { 0 };
    query_into(class, input, input_length, buffer, length, returned)
}

fn query_into(class: u32, input: u64, input_length: u32, buffer: u64, length: u32, returned: u64) -> u32 {
    let mut needed = 0u32;
    let s = imports::NtQuerySystemInformationEx(class, input, input_length, buffer, length, addr_of(&mut needed));
    if s == NtStatus::INFO_LENGTH_MISMATCH.to_raw() {
        write_u32(returned, needed);
        return fail(err::INSUFFICIENT_BUFFER);
    }
    if s != 0 {
        nt_error(s);
        return FALSE;
    }
    write_u32(returned, needed);
    TRUE
}

/// `BOOL GetLogicalProcessorInformationEx(LOGICAL_PROCESSOR_RELATIONSHIP
/// RelationshipType, PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX Buffer, PDWORD
/// ReturnedLength)`: `ReturnedLength` is the buffer's size on input, the
/// bytes written (or needed) on output.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalProcessorInformationEx(relationship: u32, buffer: u64, returned: u64) -> u32 {
    let mut r = relationship;
    query(SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION, addr_of(&mut r), 4, buffer, returned, true)
}

/// `RelationNumaNode`.
const RELATION_NUMA_NODE: u32 = 1;

/// `BOOL GetNumaHighestNodeNumber(PULONG HighestNodeNumber)` (D790): the
/// highest `NodeNumber` of the NUMA node records
/// `GetLogicalProcessorInformationEx` gives (D777: the host's nodes, each
/// record 48 bytes with one group), so the two calls agree. That Windows
/// reads it from the system's NUMA map rather than these records is
/// inferred; so is `ERROR_INVALID_PARAMETER` for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaHighestNodeNumber(highest: u64) -> u32 {
    if highest == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut nodes = [NumaNodeRelationship::default(); 64];
    let mut length = size_of_val(&nodes) as u32;
    let mut r = RELATION_NUMA_NODE;
    let ok = query_into(
        SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION,
        addr_of(&mut r),
        4,
        addr_of(&mut nodes),
        length,
        addr_of(&mut length),
    );
    if ok == FALSE {
        return FALSE;
    }
    let n = (length as usize / size_of::<NumaNodeRelationship>()).min(nodes.len());
    write_u32(highest, nodes[..n].iter().map(|r| r.node_number).max().unwrap_or(0));
    TRUE
}

/// `BOOL GetSystemCpuSetInformation(PSYSTEM_CPU_SET_INFORMATION Information,
/// ULONG BufferLength, PULONG ReturnedLength, HANDLE Process, ULONG Flags)`:
/// a CPU set per processor; `Flags` is reserved, 0 (Learn). No set is
/// allocated to any process, so `Process` changes no flag.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemCpuSetInformation(
    info: u64,
    length: u32,
    returned: u64,
    process: u64,
    flags: u32,
) -> u32 {
    if flags != 0 || returned == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    if process != 0 && process != u64::MAX && crate::create::GetProcessId(process) == 0 {
        return FALSE;
    }
    let mut p = process;
    let (input, input_length) = if process != 0 { (addr_of(&mut p), 8) } else { (0, 0) };
    query_into(SYSTEM_CPU_SET_INFORMATION, input, input_length, info, length, returned)
}

/// The CPU set ids there are.
fn set_ids(out: &mut [u32; MAX_SETS]) -> usize {
    let mut sets = [SystemCpuSetInformation::default(); MAX_SETS];
    let mut needed = 0u32;
    let size = core::mem::size_of_val(&sets) as u32;
    let s = imports::NtQuerySystemInformationEx(
        SYSTEM_CPU_SET_INFORMATION,
        0,
        0,
        addr_of(&mut sets),
        size,
        addr_of(&mut needed),
    );
    if s != 0 {
        return 0;
    }
    let n = (needed as usize / size_of::<SystemCpuSetInformation>()).min(MAX_SETS);
    for (o, s) in out.iter_mut().zip(&sets[..n]) {
        *o = s.id;
    }
    n
}

/// `BOOL SetThreadSelectedCpuSets(HANDLE Thread, const ULONG *CpuSetIds,
/// ULONG CpuSetIdCount)`: each id one of `GetSystemCpuSetInformation`'s;
/// none clears the selection. Accepted, not applied.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadSelectedCpuSets(thread: u64, ids: u64, count: u32) -> u32 {
    if crate::thread::basic(thread).is_err() {
        return FALSE;
    }
    if count != 0 && ids == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut known = [0u32; MAX_SETS];
    let n = set_ids(&mut known);
    let ids = GuestPtr::<u32>::new(ids);
    for i in 0..count as usize {
        if !known[..n].contains(&ids.add(i).read()) {
            return fail(ERROR_CPU_SET_INVALID);
        }
    }
    TRUE
}

/// `BOOL SetThreadInformation(HANDLE hThread, THREAD_INFORMATION_CLASS
/// ThreadInformationClass, LPVOID ThreadInformation, DWORD
/// ThreadInformationSize)`: `ThreadMemoryPriority` and
/// `ThreadPowerThrottling` checked and accepted; minwine has neither memory
/// priorities nor EcoQoS, so nothing changes.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadInformation(thread: u64, class: u32, info: u64, size: u32) -> u32 {
    if crate::thread::basic(thread).is_err() {
        return FALSE;
    }
    let words = GuestPtr::<u32>::new(info);
    let ok = match class {
        THREAD_MEMORY_PRIORITY => size == 4 && info != 0 && MEMORY_PRIORITIES.contains(&words.read()),
        THREAD_POWER_THROTTLING => {
            size == 12 && info != 0 && {
                let (version, control, state) = (words.read(), words.add(1).read(), words.add(2).read());
                version == POWER_THROTTLING_VERSION && control & !POWER_THROTTLING_VALID == 0 && state & !control == 0
            }
        }
        _ => false,
    };
    if ok { TRUE } else { fail(err::INVALID_PARAMETER) }
}
