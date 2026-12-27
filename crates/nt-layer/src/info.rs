//! `NtQueryInformationProcess` and `NtQuerySystemInformation`: the basic
//! classes (plan M3: "minimal"), and from M4 `ProcessCookie` and
//! `SystemProcessorInformation`.

use nt_types::abi::{Plain, ProcessBasicInformation, SystemBasicInformation, SystemProcessorInformation};
use nt_types::layout::{ALLOCATION_GRANULARITY, GUEST_END, GUEST_START, PAGE_SIZE};
use nt_types::memory::{
    PROCESS_BASIC_INFORMATION, PROCESS_COOKIE, PROCESS_HANDLE_COUNT, PROCESS_INSTRUMENTATION_CALLBACK,
    PROCESSOR_ARCHITECTURE_AMD64, SYSTEM_BASIC_INFORMATION, SYSTEM_CPU_SET_INFORMATION,
    SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION, SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION,
    SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION, SYSTEM_PROCESSOR_INFORMATION,
};
use nt_types::sync::process;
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
            // phnt names the right; a handle with only the limited query
            // right is refused (native run 52106714478, D1416).
            if h != Handle::CURRENT_PROCESS && b.handles.get(h)?.access.0 & process::VM_WRITE == 0 {
                return Err(NtStatus::ACCESS_DENIED);
            }
            if length != 4 {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            if !buffer.is_multiple_of(4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            return Ok(b.cookie.to_le_bytes().to_vec());
        }
        PROCESS_HANDLE_COUNT => {
            // A ULONG, or PROCESS_HANDLE_INFORMATION with the high
            // watermark, which minwine does not keep: the count again
            // (D832; the sizes are phnt's, inferred).
            if !matches!(length, 4 | 8) {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            if !buffer.is_multiple_of(4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            let n = (b.handles.len() as u32).to_le_bytes();
            return Ok(if length == 4 { n.to_vec() } else { [n, n].concat() });
        }
        // Set only: a query is an invalid class (native run 50495258775,
        // D990).
        PROCESS_INSTRUMENTATION_CALLBACK => return Err(NtStatus::INVALID_INFO_CLASS),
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
        // The creator, when it is a member of this process's family (as
        // `SystemProcessInformation` gives it, D832); 0 for a root process.
        inherited_from_unique_process_id: u64::from(b.engine.family().and_then(|f| f.parent_pid()).unwrap_or(0)),
        ..Default::default()
    }
    .write_to(&mut out);
    Ok(out)
}

/// `NtSetInformationProcess` (D990). `ProcessInstrumentationCallback` is
/// served here, D1107's two classes by `cpu_sets`: nt-abi checked its buffer's alignment and length and copied
/// it; here the handle (`PROCESS_SET_INFORMATION`, a thread handle is
/// `STATUS_OBJECT_TYPE_MISMATCH` as native run 50495258775 shows) and, in
/// the 16-byte form, `Version` 0 (inferred: phnt names no other). The
/// callback itself lives in ntdll, which installs it once this succeeds.
/// Another process's callback is `STATUS_NOT_SUPPORTED`; other classes
/// are `STATUS_NOT_IMPLEMENTED`, or an invalid class past the last one.
pub(crate) fn set_process(b: &mut NtLayer, h: Handle, class: u32, data: &[u8]) -> Result<NtReply, NtStatus> {
    if let Some(r) = crate::cpu_sets::set_process(b, h, class, data) {
        return r.map(NtReply::Status);
    }
    if class != PROCESS_INSTRUMENTATION_CALLBACK {
        return Err(if class < MAX_PROCESS_CLASS { NtStatus::NOT_IMPLEMENTED } else { NtStatus::INVALID_INFO_CLASS });
    }
    match crate::process::process_of(b, h, nt_types::sync::process::SET_INFORMATION)? {
        crate::process::Proc::Current => {}
        crate::process::Proc::Child(_) => return Err(NtStatus::NOT_SUPPORTED),
    }
    if data.len() == 16 && data[..4] != [0; 4] {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(NtReply::Status(NtStatus::SUCCESS))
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

/// One process of [`query_processes`]' list.
struct ProcessEntry {
    pid: u32,
    parent: u32,
    name: Vec<u16>,
    base_priority: i32,
    session: u32,
    handles: u32,
    /// Each thread's id, priority and start address.
    threads: Vec<(u32, i32, u64)>,
    /// Creation, user and kernel times, 100 ns units.
    times: [u64; 3],
}

/// The last component of a DOS path: the name Toolhelp and
/// `SystemProcessInformation` give (observed: no path, run 48995863837
/// `toolhelp-names-have-no-path`).
fn base_name(path: &[u16]) -> Vec<u16> {
    let start = path.iter().rposition(|&u| u == u16::from(b'\\') || u == u16::from(b'/')).map_or(0, |i| i + 1);
    path[start..].to_vec()
}

/// The processes `SystemProcessInformation` lists (D832): Windows' idle
/// process (id 0, no name) and `System` (id 4), which every Windows system
/// has and Toolhelp gives first and second (observed, run 48995863837:
/// `toolhelp-first-pid-0`, `toolhelp-second-is-pid-4-system`; minwine's
/// ids are never 0 or 4, D37/D40), then the live members of this process's
/// family or prefix region in slot order, this process among them. Only
/// this process's threads, handle count and times are known; another
/// member is listed with no threads and no handles (`limit
/// process-list-other-threads`), and the two system entries have none.
fn process_entries(b: &NtLayer) -> Vec<ProcessEntry> {
    let own = b.process_id as u32;
    let system = |pid: u32, name: &str, base_priority: i32| ProcessEntry {
        pid,
        parent: 0,
        name: name.encode_utf16().collect(),
        base_priority,
        session: 0,
        handles: 0,
        threads: Vec::new(),
        times: [0; 3],
    };
    let mut out = vec![system(0, "", 0), system(4, "System", NORMAL_PRIORITY as i32)];
    let family = b.engine.family().cloned();
    let mut members = family.as_ref().map(|f| f.live_members()).unwrap_or_default();
    if !members.iter().any(|m| m.0 == own) {
        members.push((own, 0, Vec::new()));
    }
    for (pid, parent, image) in members {
        if pid == own {
            let (user, kernel) = sys::process::self_times();
            out.push(ProcessEntry {
                pid,
                parent: family.as_ref().and_then(|f| f.parent_pid()).unwrap_or(0),
                name: base_name(&b.image_path),
                base_priority: NORMAL_PRIORITY as i32,
                session: nt_types::sync::SESSION_ID,
                handles: b.handles.len() as u32,
                threads: b.threads.listing(),
                times: [b.create_time, user, kernel],
            });
        } else {
            out.push(ProcessEntry {
                pid,
                parent,
                name: base_name(&image),
                base_priority: NORMAL_PRIORITY as i32,
                session: nt_types::sync::SESSION_ID,
                handles: 0,
                threads: Vec::new(),
                times: [0; 3],
            });
        }
    }
    out
}

/// `KTHREAD_STATE` `Waiting` and `KWAIT_REASON` `UserRequest`: what every
/// listed thread reports, minwine keeping no scheduler state (inferred).
const THREAD_WAITING: u32 = 5;
const WAIT_USER_REQUEST: u32 = 6;

/// The bytes of `entries` as `SystemProcessInformation` lays them out at
/// guest address `buffer`: each `SYSTEM_PROCESS_INFORMATION`, its
/// `SYSTEM_THREAD_INFORMATION`s, then its NUL-terminated name, the entry
/// padded to 8 bytes.
fn process_records(entries: &[ProcessEntry], buffer: u64) -> Vec<u8> {
    use nt_types::abi::{BuffPtr, ClientId, SystemProcessInformation, SystemThreadInformation, UnicodeString};
    let mut out = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let start = out.len();
        let fixed = SystemProcessInformation::SIZE + e.threads.len() * SystemThreadInformation::SIZE;
        let size = (fixed + 2 * e.name.len() + 2).next_multiple_of(8);
        let name_at = buffer + (start + fixed) as u64;
        let image_name = if e.name.is_empty() {
            UnicodeString::default()
        } else {
            UnicodeString::terminated(BuffPtr::new(name_at), e.name.len())
        };
        let record = SystemProcessInformation {
            next_entry_offset: if i + 1 < entries.len() { size as u32 } else { 0 },
            number_of_threads: e.threads.len() as u32,
            number_of_threads_high_watermark: e.threads.len() as u32,
            create_time: e.times[0],
            user_time: e.times[1],
            kernel_time: e.times[2],
            image_name,
            base_priority: e.base_priority,
            unique_process_id: u64::from(e.pid),
            inherited_from_unique_process_id: u64::from(e.parent),
            handle_count: e.handles,
            session_id: e.session,
            unique_process_key: u64::from(e.pid),
            ..Default::default()
        };
        out.extend(guest_mem::to_bytes(&record));
        for &(tid, priority, start_address) in &e.threads {
            let t = SystemThreadInformation {
                start_address,
                client_id: ClientId { unique_process: u64::from(e.pid), unique_thread: u64::from(tid) },
                priority,
                base_priority: priority,
                thread_state: THREAD_WAITING,
                wait_reason: WAIT_USER_REQUEST,
                ..Default::default()
            };
            out.extend(guest_mem::to_bytes(&t));
        }
        out.extend(crate::objects::utf16_le(&e.name));
        out.resize(start + size, 0);
    }
    out
}

/// `NtQuerySystemInformation(SystemProcessInformation)` (D832): the
/// processes of [`process_entries`]. A buffer too small is
/// `STATUS_INFO_LENGTH_MISMATCH` with the length needed in
/// `ReturnLength` (Learn); a buffer not aligned to 4 is
/// `STATUS_DATATYPE_MISALIGNMENT` (inferred, as the other classes).
pub(crate) fn query_processes(
    b: &NtLayer,
    buffer: u64,
    length: u32,
    return_length: Option<guest_mem::GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let data = process_records(&process_entries(b), buffer);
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
    outputs.insert(0, Output::new(buffer, data));
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// `NtQuerySystemInformationEx` (D777): the processor records for the
/// `LOGICAL_PROCESSOR_RELATIONSHIP` in `input`, or the CPU sets (the input
/// an optional process handle, which changes nothing: no CPU set is
/// allocated), or the processors' idle or interrupt cycles (D1107). A short
/// buffer is `STATUS_INFO_LENGTH_MISMATCH` with the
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
        SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION | SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION => {
            crate::cycles::processors(b, class, input)?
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
