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
use nt_types::NtStatus;
use nt_types::abi::{
    CacheRelationship, GroupAffinity, LogicalProcessorCacheInformation, LogicalProcessorCoreInformation,
    LogicalProcessorNumaInformation, NumaNodeRelationship, ProcessorNumber, ProcessorRelationship,
    SystemCpuSetInformation, SystemLogicalProcessorInformation,
};
use nt_types::memory::{SYSTEM_CPU_SET_INFORMATION, SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION};
use nt_types::sync::thread as th;

use crate::answer::{GEN_FAILURE, NOACCESS, R, Win32, boolean, check, given, of_status};
use crate::cpu_sets::give_groups;
use crate::handle::Handle;
use crate::nt::{self, CURRENT_PROCESS, imports as ntdll};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{Bytes, room_at, touch_out, touch_room, zeroed};
use crate::thread;

/// `THREAD_INFORMATION_CLASS`.
const THREAD_MEMORY_PRIORITY: u32 = 0;
const THREAD_ABSOLUTE_CPU_PRIORITY: u32 = 1;
const THREAD_DYNAMIC_CODE_POLICY: u32 = 2;
const THREAD_POWER_THROTTLING: u32 = 3;
/// `THREAD_POWER_THROTTLING_CURRENT_VERSION`.
const POWER_THROTTLING_VERSION: u32 = 1;
/// `THREAD_POWER_THROTTLING_EXECUTION_SPEED`, the only state (Learn).
const POWER_THROTTLING_VALID: u32 = 0x1;

/// `LOGICAL_PROCESSOR_RELATIONSHIP`: a core, a NUMA node, a cache, a package, all.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Relationship(u32);

impl Relationship {
    const PROCESSOR_CORE: Relationship = Relationship(0);
    const NUMA_NODE: Relationship = Relationship(1);
    const CACHE: Relationship = Relationship(2);
    const PROCESSOR_PACKAGE: Relationship = Relationship(3);
    const ALL: Relationship = Relationship(0xFFFF);

    /// The records of this relationship into `room`, or how many bytes they need
    /// there. The length goes to `needed` in both cases.
    fn records(mut self, room: GuestSlice<u8>, needed: &mut u32) -> NtStatus {
        let input = GuestPtr::of(&mut self).cast();
        let class = SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION;
        let (at, length) = (room.ptr(), room.len() as u32);
        ntdll::NtQuerySystemInformationEx(class, input, 4, at, length, GuestPtr::of(needed))
    }
}

/// The answer of a query whose length is `needed`: TRUE, or `ERROR_INSUFFICIENT_BUFFER`,
/// both with the length in `returned` (Learn), or the status's error.
fn answer(status: NtStatus, needed: u32, returned: GuestPtr<u32>) -> u32 {
    // The CPU sets' class has the second status (D1645).
    let short = matches!(status, NtStatus::INFO_LENGTH_MISMATCH | NtStatus::BUFFER_TOO_SMALL);
    if short || status == NtStatus::SUCCESS {
        returned.write(needed);
    }
    boolean(if short { Err(Win32::INSUFFICIENT_BUFFER) } else { check(status) })
}

/// `BOOL GetLogicalProcessorInformationEx(LOGICAL_PROCESSOR_RELATIONSHIP
/// RelationshipType, PSYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX Buffer, PDWORD
/// ReturnedLength)`: `ReturnedLength` is the buffer's size on input, the
/// bytes written (or needed) on output.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalProcessorInformationEx(
    relationship: Relationship,
    buffer: GuestPtr<ProcessorRelationship>,
    returned: GuestPtr<u32>,
) -> u32 {
    if returned.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let mut needed = 0;
    let room = GuestSlice::new(buffer.cast(), returned.read() as usize);
    answer(relationship.records(room, &mut needed), needed, returned)
}

/// The NUMA nodes' records (D777: one group each).
struct Nodes {
    records: [NumaNodeRelationship; 64],
    count: usize,
}

impl Nodes {
    fn all() -> R<Nodes> {
        let (mut nodes, mut length) = (Nodes { records: [NumaNodeRelationship::default(); 64], count: 0 }, 0);
        let room = GuestSlice::new(GuestPtr::of(&mut nodes.records).cast(), size_of_val(&nodes.records));
        check(Relationship::NUMA_NODE.records(room, &mut length))?;
        nodes.count = (length as usize / size_of::<NumaNodeRelationship>()).min(nodes.records.len());
        Ok(nodes)
    }

    fn iter(&self) -> impl Iterator<Item = &NumaNodeRelationship> {
        self.records[..self.count].iter()
    }

    /// The node `number`; `ERROR_INVALID_PARAMETER` for none.
    fn node(number: u32) -> R<NumaNodeRelationship> {
        Nodes::all()?.iter().find(|r| r.node_number == number).copied().ok_or(Win32::INVALID_PARAMETER)
    }

    /// The number of the node that `processor` is in.
    fn of_processor(processor: ProcessorNumber) -> R<u16> {
        let ProcessorNumber { group: 0, number: number @ 0..64, reserved: 0 } = processor else {
            return Err(Win32::INVALID_PARAMETER);
        };
        let holds = |r: &&NumaNodeRelationship| r.group == 0 && nt_types::wide(r.mask) & 1 << number != 0;
        Nodes::all()?.iter().find(holds).map(|r| r.node_number as u16).ok_or(Win32::INVALID_PARAMETER)
    }
}

/// `BOOL GetNumaHighestNodeNumber(PULONG HighestNodeNumber)` (D790): the
/// highest `NodeNumber` of the NUMA node records
/// `GetLogicalProcessorInformationEx` gives (D777: the host's nodes, each
/// record 48 bytes with one group), so the two calls agree. That Windows
/// reads it from the system's NUMA map rather than these records is
/// inferred; so is `ERROR_INVALID_PARAMETER` for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaHighestNodeNumber(highest: GuestPtr<u32>) -> u32 {
    boolean(given(highest).and_then(|_| {
        highest.write(Nodes::all()?.iter().map(|r| r.node_number).max().unwrap_or(0));
        Ok(())
    }))
}

/// `BOOL GetSystemCpuSetInformation(PSYSTEM_CPU_SET_INFORMATION Information,
/// ULONG BufferLength, PULONG ReturnedLength, HANDLE Process, ULONG Flags)`:
/// a CPU set per processor; `Flags` is reserved, 0 (Learn). No set is
/// allocated to any process, so `Process` changes no flag.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemCpuSetInformation(
    info: GuestPtr<SystemCpuSetInformation>,
    length: u32,
    returned: GuestPtr<u32>,
    process: Handle,
    flags: u32,
) -> u32 {
    if flags != 0 || returned.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    if !process.is_null()
        && process != CURRENT_PROCESS
        && let Err(e) = crate::create::process_id(process)
    {
        return boolean(Err(e));
    }
    // The class takes the handle in 8 bytes, NULL too (D1645).
    let (mut wide, mut needed) = (process.wide(), 0);
    let input = GuestPtr::of(&mut wide).cast();
    let (at, needed_at) = (info.cast(), GuestPtr::of(&mut needed));
    let class = SYSTEM_CPU_SET_INFORMATION;
    let status = ntdll::NtQuerySystemInformationEx(class, input, 8, at, length, needed_at);
    answer(status, needed, returned)
}

/// `BOOL SetThreadInformation(HANDLE hThread, THREAD_INFORMATION_CLASS
/// ThreadInformationClass, LPVOID ThreadInformation, DWORD
/// ThreadInformationSize)`: `ThreadMemoryPriority` is recorded (D1107),
/// `ThreadPowerThrottling` checked and accepted; minwine has neither memory
/// priorities nor EcoQoS, so nothing else changes.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadInformation(thread: Handle, class: u32, info: GuestPtr<u32>, size: u32) -> u32 {
    boolean(thread::basic(thread).and_then(|_| match (class, size) {
        (THREAD_MEMORY_PRIORITY, 4) => {
            check(nt::set_thread_information(thread, th::PAGE_PRIORITY, given(info)?.read()))
        }
        (THREAD_POWER_THROTTLING, 12) => {
            let mut state = [0; 3];
            GuestSlice::new(given(info)?, 3).read_into(&mut state);
            match state {
                [POWER_THROTTLING_VERSION, control, state]
                    if control & !POWER_THROTTLING_VALID == 0 && state & !control == 0 =>
                {
                    Ok(())
                }
                _ => Err(Win32::INVALID_PARAMETER),
            }
        }
        _ => Err(Win32::INVALID_PARAMETER),
    }))
}

/// `BOOL GetThreadInformation(HANDLE hThread, THREAD_INFORMATION_CLASS
/// ThreadInformationClass, LPVOID ThreadInformation, DWORD
/// ThreadInformationSize)` (D1107), with the right that the NT class needs. Learn's
/// three classes, a DWORD each: the memory priority (what
/// `SetThreadInformation` recorded, else normal), the absolute CPU priority
/// (the thread's dynamic priority, inferred) and the dynamic code policy (0:
/// no exemption, minwine having no arbitrary-code guard). Another class
/// (`ThreadPowerThrottling`, which Learn gives `SetThreadInformation` only)
/// or size is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadInformation(thread: Handle, class: u32, info: GuestPtr<u32>, size: u32) -> u32 {
    let nt_class = match class {
        THREAD_MEMORY_PRIORITY => th::PAGE_PRIORITY,
        THREAD_ABSOLUTE_CPU_PRIORITY | THREAD_DYNAMIC_CODE_POLICY => th::DYNAMIC_CODE_POLICY,
        _ => return boolean(Err(Win32::INVALID_PARAMETER)),
    };
    if size != 4 || info.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    // The absolute priority is the basic class's; the class asked first
    // checks the handle, for the limited right (D1645).
    let value = nt::thread_information(thread, nt_class).map_err(of_status);
    boolean(value.and_then(|value: u32| {
        info.write(match class {
            THREAD_ABSOLUTE_CPU_PRIORITY => thread::basic(thread)?.priority as u32,
            _ => value,
        });
        Ok(())
    }))
}

// ------------------------------------------------------------ M11 (D832)

/// Every `GetLogicalProcessorInformationEx(RelationAll)` record.
fn all_records() -> R<Bytes> {
    let mut length = 0;
    let status = Relationship::ALL.records(GuestSlice::new(GuestPtr::null(), 0), &mut length);
    if status != NtStatus::INFO_LENGTH_MISMATCH {
        return Err(check(status).err().unwrap_or(GEN_FAILURE));
    }
    let mut records: Bytes = zeroed(length as usize)?;
    let room = GuestSlice::new(ptr::start_of_mut(&mut records), records.len());
    check(Relationship::ALL.records(room, &mut length))?;
    records.truncate(length as usize);
    Ok(records)
}

/// A record of `GetLogicalProcessorInformation`.
enum Legacy {
    Core(LogicalProcessorCoreInformation),
    Node(LogicalProcessorNumaInformation),
    Cache(LogicalProcessorCacheInformation),
}

impl Legacy {
    /// The record of `GetLogicalProcessorInformationEx` at `at`; `None` for a
    /// relationship above 3 or a record of another group than 0 (native run 48995863837
    /// `glpi-every-record-matches-an-ex-record`, `glpi-as-many-records-as-ex-group0`).
    fn of(at: GuestPtr<ProcessorRelationship>) -> Option<Legacy> {
        let relationship = field!(at, ProcessorRelationship.relationship).read();
        match Relationship(relationship) {
            Relationship::PROCESSOR_CORE | Relationship::PROCESSOR_PACKAGE => {
                let r = at.read();
                // `ProcessorCore.Flags`; the rest zero (`glpi-core-package-rest-zero`).
                (r.group == 0).then(|| {
                    Legacy::Core(LogicalProcessorCoreInformation {
                        processor_mask: r.mask,
                        relationship,
                        flags: r.flags,
                        ..Default::default()
                    })
                })
            }
            Relationship::NUMA_NODE => {
                let r = at.cast::<NumaNodeRelationship>().read();
                (r.group == 0).then(|| {
                    Legacy::Node(LogicalProcessorNumaInformation {
                        processor_mask: r.mask,
                        relationship,
                        node_number: r.node_number,
                        ..Default::default()
                    })
                })
            }
            Relationship::CACHE => {
                let r = at.cast::<CacheRelationship>().read();
                (r.group == 0).then(|| {
                    Legacy::Cache(LogicalProcessorCacheInformation {
                        processor_mask: r.mask,
                        relationship,
                        level: r.level,
                        associativity: r.associativity,
                        line_size: r.line_size,
                        cache_size: r.cache_size,
                        cache_type: r.cache_type,
                        ..Default::default()
                    })
                })
            }
            _ => None,
        }
    }

    fn write(self, to: GuestPtr<SystemLogicalProcessorInformation>) {
        match self {
            Legacy::Core(r) => to.cast().write(r),
            Legacy::Node(r) => to.cast().write(r),
            Legacy::Cache(r) => to.cast().write(r),
        }
    }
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
pub extern "system" fn GetLogicalProcessorInformation(
    buffer: GuestPtr<SystemLogicalProcessorInformation>,
    returned: GuestPtr<u32>,
) -> u32 {
    if returned.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let length = returned.read();
    touch_out(returned);
    touch_room(room_at(buffer, length / size_of::<SystemLogicalProcessorInformation>() as u32));
    boolean(all_records().and_then(|records| {
        let size = size_of::<SystemLogicalProcessorInformation>() as u32;
        let room = if buffer.is_null() { 0 } else { length / size };
        let (mut rest, mut count) = (&records[..], 0);
        // Every record starts with the relationship and the size.
        while let Some(&[_, _, _, _, a, b, c, d]) = rest.first_chunk() {
            let next = match u32::from_ne_bytes([a, b, c, d]) as usize {
                0 => break,
                n => rest.get(n..).unwrap_or_default(),
            };
            if let Some(record) = Legacy::of(ptr::start_of(rest).cast()) {
                if count < room {
                    record.write(buffer.add(count as usize));
                }
                count += 1;
            }
            rest = next;
        }
        returned.write(count * size);
        match () {
            () if length < count * size => Err(Win32::INSUFFICIENT_BUFFER),
            () if buffer.is_null() => Err(NOACCESS),
            () => Ok(()),
        }
    }))
}

/// `BOOL GetNumaProcessorNodeEx(PPROCESSOR_NUMBER Processor, PUSHORT
/// NodeNumber)` (D832): the node whose group-0 mask holds the processor.
/// Native run 48995863837: a processor past the last, group 1 or a nonzero
/// `Reserved` is `ERROR_INVALID_PARAMETER` with the node 0xFFFF; NULL
/// pointers fault.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaProcessorNodeEx(processor: GuestPtr<ProcessorNumber>, node: GuestPtr<u16>) -> u32 {
    let found = Nodes::of_processor(processor.read());
    node.write(found.unwrap_or(0xFFFF));
    boolean(found.map(drop))
}

/// `BOOL GetNumaNodeProcessorMaskEx(USHORT Node, PGROUP_AFFINITY
/// ProcessorMask)` (D832): the node's group-0 `GROUP_AFFINITY`, its
/// reserved words zero. Native run 48995863837: a node that does not exist
/// is `ERROR_INVALID_PARAMETER` with the output untouched; a NULL output
/// faults.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaNodeProcessorMaskEx(node: u16, mask: GuestPtr<GroupAffinity>) -> u32 {
    boolean(Nodes::node(node.into()).map(|r| {
        mask.write(GroupAffinity { mask: r.mask, group: r.group, ..Default::default() });
    }))
}

// ------------------------------------------------------------ M11 (D1112)

/// `BOOL GetNumaNodeProcessorMask2(USHORT NodeNumber, PGROUP_AFFINITY
/// ProcessorMasks, USHORT ProcessorMaskCount, PUSHORT RequiredMaskCount)`:
/// one `GROUP_AFFINITY` for each group the node has processors in: one in
/// minwine, none for a node without processors. Learn: too few elements is
/// `ERROR_INSUFFICIENT_BUFFER` with the count needed, a node past the highest
/// `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaNodeProcessorMask2(
    node: u16,
    masks: GuestPtr<GroupAffinity>,
    count: u16,
    required: GuestPtr<u16>,
) -> u32 {
    boolean(Nodes::node(node.into()).and_then(|r| {
        let affinity = GroupAffinity { mask: r.mask, group: r.group, ..Default::default() };
        give_groups(affinity, GuestSlice::new(masks, count.into()), required)
    }))
}

/// `BOOL GetNumaProximityNodeEx(ULONG ProximityId, PUSHORT NodeNumber)`: the
/// node whose number is the proximity domain's. Windows reads the domains
/// from the ACPI tables, which the host keeps to itself; that the two
/// numberings agree is inferred. An unknown domain is `ERROR_NOT_FOUND` with
/// the node 0 (native run 51620172278, `proximity-ex-12345`, D1157).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaProximityNodeEx(proximity: u32, node: GuestPtr<u16>) -> u32 {
    /// `ERROR_NOT_FOUND`.
    const NOT_FOUND: Win32 = Win32(1168);
    let found = Nodes::node(proximity).map(|r| r.node_number as u16).map_err(|_| NOT_FOUND);
    node.write(found.unwrap_or(0));
    boolean(found.map(drop))
}
