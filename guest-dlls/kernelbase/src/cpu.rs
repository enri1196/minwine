//! The processors' layout (M10, D777): `GetLogicalProcessorInformationEx`
//! and `GetSystemCpuSetInformation` over `NtQuerySystemInformationEx`
//! (nt-layer `topology.rs` builds the records), and `SetThreadInformation`
//! and `GetThreadInformation`. The CPU sets a thread or the process selects
//! are in `cpu_sets.rs`.
//!
//! minwine applies no power or memory priority: the memory priority is
//! recorded and reported back (D1107), the throttling state only checked.
//! Observed (native run 48535403403, D781): an unknown relationship is
//! `ERROR_GEN_FAILURE`; a bad throttling version and a wrong
//! `SetThreadInformation` size are `ERROR_INVALID_PARAMETER`. Inferred: a
//! NULL length pointer and an unknown class are `ERROR_INVALID_PARAMETER`.

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, read_u32, write_u32};
use nt_types::NtStatus;
use nt_types::abi::{
    CacheRelationship, GroupAffinity, LogicalProcessorCacheInformation, LogicalProcessorCoreInformation,
    LogicalProcessorNumaInformation, NumaNodeRelationship, ProcessorRelationship, SystemLogicalProcessorInformation,
};
use nt_types::memory::{SYSTEM_CPU_SET_INFORMATION, SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION};
use nt_types::sync::thread as th;

use crate::base::{FALSE, TRUE, bool_of, err, fail, nt_error};
use crate::imports;
use crate::imports::HeapBlock;
use nt_types::{Ptr, SPtr};

/// `THREAD_INFORMATION_CLASS`.
const THREAD_MEMORY_PRIORITY: u32 = 0;
const THREAD_ABSOLUTE_CPU_PRIORITY: u32 = 1;
const THREAD_DYNAMIC_CODE_POLICY: u32 = 2;
const THREAD_POWER_THROTTLING: u32 = 3;
/// `THREAD_POWER_THROTTLING_CURRENT_VERSION`.
const POWER_THROTTLING_VERSION: u32 = 1;
/// `THREAD_POWER_THROTTLING_EXECUTION_SPEED`, the only state (Learn).
const POWER_THROTTLING_VALID: u32 = 0x1;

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
pub extern "system" fn GetLogicalProcessorInformationEx(relationship: u32, buffer: Ptr, returned: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    let returned = nt_types::wide(returned);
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
pub extern "system" fn GetNumaHighestNodeNumber(highest: Ptr) -> u32 {
    let highest = nt_types::wide(highest);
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
    info: Ptr,
    length: u32,
    returned: Ptr,
    process: SPtr,
    flags: u32,
) -> u32 {
    let info = nt_types::wide(info);
    let returned = nt_types::wide(returned);
    let process = nt_types::wide_s(process);
    if flags != 0 || returned == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    if process != 0 && process != u64::MAX && crate::create::GetProcessId(nt_types::narrow(process)) == 0 {
        return FALSE;
    }
    let mut p = process;
    let (input, input_length) = if process != 0 { (addr_of(&mut p), 8) } else { (0, 0) };
    query_into(SYSTEM_CPU_SET_INFORMATION, input, input_length, info, length, returned)
}

/// `BOOL SetThreadInformation(HANDLE hThread, THREAD_INFORMATION_CLASS
/// ThreadInformationClass, LPVOID ThreadInformation, DWORD
/// ThreadInformationSize)`: `ThreadMemoryPriority` is recorded (D1107),
/// `ThreadPowerThrottling` checked and accepted; minwine has neither memory
/// priorities nor EcoQoS, so nothing else changes.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadInformation(thread: SPtr, class: u32, info: Ptr, size: u32) -> u32 {
    let thread = nt_types::wide_s(thread);
    let info = nt_types::wide(info);
    if crate::thread::basic(thread).is_err() {
        return FALSE;
    }
    let words = GuestPtr::<u32>::new(info);
    let ok = match class {
        THREAD_MEMORY_PRIORITY if size == 4 && info != 0 => {
            return bool_of(imports::NtSetInformationThread(thread, th::PAGE_PRIORITY, info, size));
        }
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

/// `BOOL GetThreadInformation(HANDLE hThread, THREAD_INFORMATION_CLASS
/// ThreadInformationClass, LPVOID ThreadInformation, DWORD
/// ThreadInformationSize)` (D1107), with `THREAD_QUERY_INFORMATION`. Learn's
/// three classes, a DWORD each: the memory priority (what
/// `SetThreadInformation` recorded, else normal), the absolute CPU priority
/// (the thread's dynamic priority, inferred) and the dynamic code policy (0:
/// no exemption, minwine having no arbitrary-code guard). Another class
/// (`ThreadPowerThrottling`, which Learn gives `SetThreadInformation` only)
/// or size is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadInformation(thread: SPtr, class: u32, info: Ptr, size: u32) -> u32 {
    let thread = nt_types::wide_s(thread);
    let info = nt_types::wide(info);
    let nt_class = match class {
        THREAD_MEMORY_PRIORITY => th::PAGE_PRIORITY,
        THREAD_ABSOLUTE_CPU_PRIORITY | THREAD_DYNAMIC_CODE_POLICY => th::DYNAMIC_CODE_POLICY,
        _ => return fail(err::INVALID_PARAMETER),
    };
    if size != 4 || info == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    // The absolute priority is the basic class's, which needs only the
    // limited right: the policy class is asked first for the full one.
    let mut value = 0u32;
    let s = imports::NtQueryInformationThread(thread, nt_class, addr_of(&mut value), 4, 0);
    if s != 0 {
        nt_error(s);
        return FALSE;
    }
    if class == THREAD_ABSOLUTE_CPU_PRIORITY {
        match crate::thread::basic(thread) {
            Ok(b) => value = b.priority as u32,
            Err(_) => return FALSE,
        }
    }
    write_u32(info, value);
    TRUE
}

// ------------------------------------------------------------ M11 (D832)

/// `RelationAll`.
const RELATION_ALL: u32 = 0xFFFF;
/// `LOGICAL_PROCESSOR_RELATIONSHIP` values `GetLogicalProcessorInformation`
/// keeps (0 to 3).
const RELATION_PROCESSOR_CORE: u32 = 0;
const RELATION_CACHE: u32 = 2;
const RELATION_PROCESSOR_PACKAGE: u32 = 3;

/// Every `GetLogicalProcessorInformationEx(RelationAll)` record, in a heap
/// block, and their length; `Err` holds the error to set.
fn all_records() -> Result<(HeapBlock, u32), u32> {
    let mut r = RELATION_ALL;
    let mut needed = 0u32;
    let class = SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION;
    let s = imports::NtQuerySystemInformationEx(class, addr_of(&mut r), 4, 0, 0, addr_of(&mut needed));
    if s != NtStatus::INFO_LENGTH_MISMATCH.to_raw() {
        return Err(imports::RtlNtStatusToDosError(s));
    }
    let block = HeapBlock::new(u64::from(needed.max(1))).ok_or(err::NOT_ENOUGH_MEMORY)?;
    let mut got = 0u32;
    let s = imports::NtQuerySystemInformationEx(class, addr_of(&mut r), 4, block.addr(), needed, addr_of(&mut got));
    if s != 0 {
        return Err(imports::RtlNtStatusToDosError(s));
    }
    Ok((block, got.min(needed)))
}

/// The size of the Ex record at `at` (every record starts with the
/// relationship and the size).
fn record_size(at: u64) -> u32 {
    field!(GuestPtr::<ProcessorRelationship>::new(at), ProcessorRelationship.size).read()
}

/// Write the `SYSTEM_LOGICAL_PROCESSOR_INFORMATION` of the Ex record at `at`
/// to `dst` (0: only count it); false for a relationship above 3 or a
/// record of another group than 0 (native run 48995863837
/// `glpi-every-record-matches-an-ex-record`, `glpi-as-many-records-as-ex-group0`).
fn legacy_record(at: u64, dst: u64) -> bool {
    let relationship = field!(GuestPtr::<ProcessorRelationship>::new(at), ProcessorRelationship.relationship).read();
    match relationship {
        RELATION_PROCESSOR_CORE | RELATION_PROCESSOR_PACKAGE => {
            let r = GuestPtr::<ProcessorRelationship>::new(at).read();
            if r.group != 0 {
                return false;
            }
            if dst != 0 {
                // `ProcessorCore.Flags`; the rest zero (`glpi-core-package-rest-zero`).
                GuestPtr::<LogicalProcessorCoreInformation>::new(dst).write(LogicalProcessorCoreInformation {
                    processor_mask: r.mask,
                    relationship,
                    flags: r.flags,
                    ..Default::default()
                });
            }
        }
        RELATION_NUMA_NODE => {
            let r = GuestPtr::<NumaNodeRelationship>::new(at).read();
            if r.group != 0 {
                return false;
            }
            if dst != 0 {
                GuestPtr::<LogicalProcessorNumaInformation>::new(dst).write(LogicalProcessorNumaInformation {
                    processor_mask: r.mask,
                    relationship,
                    node_number: r.node_number,
                    ..Default::default()
                });
            }
        }
        RELATION_CACHE => {
            let r = GuestPtr::<CacheRelationship>::new(at).read();
            if r.group != 0 {
                return false;
            }
            if dst != 0 {
                GuestPtr::<LogicalProcessorCacheInformation>::new(dst).write(LogicalProcessorCacheInformation {
                    processor_mask: r.mask,
                    relationship,
                    level: r.level,
                    associativity: r.associativity,
                    line_size: r.line_size,
                    cache_size: r.cache_size,
                    cache_type: r.cache_type,
                    ..Default::default()
                });
            }
        }
        _ => return false,
    }
    true
}

/// `BOOL GetLogicalProcessorInformation(PSYSTEM_LOGICAL_PROCESSOR_INFORMATION
/// Buffer, PDWORD ReturnedLength)` (D832): the Ex form's group-0 records of
/// relationships 0 to 3, in the Ex form's order (packages, cores, caches,
/// NUMA nodes), 32 bytes each. Native run 48995863837: a NULL length is
/// `ERROR_INVALID_PARAMETER`; a short buffer is `ERROR_INSUFFICIENT_BUFFER`
/// with the length needed and the buffer written (here: the whole records
/// that fit, inferred); a NULL buffer with room is `ERROR_NOACCESS` with
/// the length needed; success writes the length used and leaves the last
/// error.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalProcessorInformation(buffer: Ptr, returned: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    let returned = nt_types::wide(returned);
    if returned == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let (block, len) = match all_records() {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let length = read_u32(returned);
    let size = core::mem::size_of::<SystemLogicalProcessorInformation>() as u32;
    let fit = length / size;
    let (mut at, end) = (block.addr(), block.addr() + u64::from(len));
    let mut count = 0u32;
    let records = GuestPtr::<SystemLogicalProcessorInformation>::new(buffer);
    while at + 8 <= end {
        let record_size = record_size(at);
        if record_size == 0 {
            break;
        }
        let dst = if buffer != 0 && count < fit { records.add(count as usize).addr() } else { 0 };
        if legacy_record(at, dst) {
            count += 1;
        }
        at += u64::from(record_size);
    }
    let need = count * size;
    write_u32(returned, need);
    if length < need {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    if buffer == 0 {
        return fail(err::NOACCESS);
    }
    TRUE
}

/// The NUMA node records (D777: one group each), how many.
fn numa_records(nodes: &mut [NumaNodeRelationship; 64]) -> usize {
    let mut length = size_of_val(nodes) as u32;
    let mut r = RELATION_NUMA_NODE;
    let s = imports::NtQuerySystemInformationEx(
        SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION,
        addr_of(&mut r),
        4,
        addr_of(nodes),
        length,
        addr_of(&mut length),
    );
    if s != 0 {
        return 0;
    }
    (length as usize / size_of::<NumaNodeRelationship>()).min(nodes.len())
}

/// `BOOL GetNumaProcessorNodeEx(PPROCESSOR_NUMBER Processor, PUSHORT
/// NodeNumber)` (D832): the node whose group-0 mask holds the processor.
/// Native run 48995863837: a processor past the last, group 1 or a nonzero
/// `Reserved` is `ERROR_INVALID_PARAMETER` with the node 0xFFFF; NULL
/// pointers fault.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaProcessorNodeEx(processor: Ptr, node: Ptr) -> u32 {
    let processor = nt_types::wide(processor);
    let node = nt_types::wide(node);
    let p = GuestPtr::<u32>::new(processor).read();
    let (group, number, reserved) = (p & 0xFFFF, (p >> 16) & 0xFF, p >> 24);
    let mut nodes = [NumaNodeRelationship::default(); 64];
    let n = numa_records(&mut nodes);
    let found = (group == 0 && reserved == 0 && number < 64)
        .then(|| nodes[..n].iter().find(|r| r.group == 0 && nt_types::wide(r.mask) & (1u64 << number) != 0))
        .flatten();
    let out = GuestPtr::<u16>::new(node);
    match found {
        Some(r) => {
            out.write(r.node_number as u16);
            TRUE
        }
        None => {
            out.write(0xFFFF);
            fail(err::INVALID_PARAMETER)
        }
    }
}

/// `BOOL GetNumaNodeProcessorMaskEx(USHORT Node, PGROUP_AFFINITY
/// ProcessorMask)` (D832): the node's group-0 `GROUP_AFFINITY`, its
/// reserved words zero. Native run 48995863837: a node that does not exist
/// is `ERROR_INVALID_PARAMETER` with the output untouched; a NULL output
/// faults.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaNodeProcessorMaskEx(node: u16, mask: Ptr) -> u32 {
    let mask = nt_types::wide(mask);
    let mut nodes = [NumaNodeRelationship::default(); 64];
    let n = numa_records(&mut nodes);
    let Some(r) = nodes[..n].iter().find(|r| r.node_number == u32::from(node)) else {
        return fail(err::INVALID_PARAMETER);
    };
    let out = GuestPtr::<GroupAffinity>::new(mask);
    field!(out, GroupAffinity.mask).write(r.mask);
    field!(out, GroupAffinity.group).write(r.group);
    field!(out, GroupAffinity.reserved0).write(0);
    field!(out, GroupAffinity.reserved1).write(0);
    field!(out, GroupAffinity.reserved2).write(0);
    TRUE
}

// ------------------------------------------------------------ M11 (D1112)

/// `BOOL GetNumaNodeProcessorMask2(USHORT NodeNumber, PGROUP_AFFINITY
/// ProcessorMasks, USHORT ProcessorMaskCount, PUSHORT RequiredMaskCount)`:
/// one `GROUP_AFFINITY` for each group the node has processors in: one in
/// minwine, none for a node without processors. Learn: too few elements is
/// `ERROR_INSUFFICIENT_BUFFER` with the count needed, a node past the highest
/// `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaNodeProcessorMask2(node: u16, masks: Ptr, count: u16, required: Ptr) -> u32 {
    let masks = nt_types::wide(masks);
    let required = nt_types::wide(required);
    let mut nodes = [NumaNodeRelationship::default(); 64];
    let n = numa_records(&mut nodes);
    let Some(r) = nodes[..n].iter().find(|r| r.node_number == u32::from(node)) else {
        return fail(err::INVALID_PARAMETER);
    };
    let need = u16::from(r.mask != 0);
    GuestPtr::<u16>::new(required).write(need);
    if count < need {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    if need != 0 {
        crate::cpu_sets::give_affinity(masks, nt_types::wide(r.mask), r.group);
    }
    TRUE
}

/// `BOOL GetNumaProximityNodeEx(ULONG ProximityId, PUSHORT NodeNumber)`: the
/// node whose number is the proximity domain's. Windows reads the domains
/// from the ACPI tables, which the host keeps to itself; that the two
/// numberings agree is inferred. An unknown domain is `ERROR_NOT_FOUND` with
/// the node 0 (native run 51620172278, `proximity-ex-12345`, D1157).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaProximityNodeEx(proximity: u32, node: Ptr) -> u32 {
    const ERROR_NOT_FOUND: u32 = 1168;
    let node = nt_types::wide(node);
    let mut nodes = [NumaNodeRelationship::default(); 64];
    let n = numa_records(&mut nodes);
    let known = nodes[..n].iter().any(|r| r.node_number == proximity);
    GuestPtr::<u16>::new(node).write(if known { proximity as u16 } else { 0 });
    if known { TRUE } else { fail(ERROR_NOT_FOUND) }
}
