//! The CPU sets a thread selects and the process's default ones, processor
//! groups and the affinity update mode (M11, D1107; `SetThreadSelectedCpuSets`
//! from D777).
//!
//! The selections are recorded in the NT layer, a bit per processor, and
//! reported back; no thread is placed, as with the affinity masks (D75).
//! minwine has one processor group, 0, and a CPU set per processor.
//!
//! Learn: a query always gives the count needed, succeeds with 0 when
//! nothing is selected, and fails with `ERROR_INSUFFICIENT_BUFFER` when the
//! buffer is short; NULL or a count of 0 clears a selection; the mask forms
//! mean every CPU set whose home processor is in a mask. Observed (native
//! run 48535403403, D781): an id that is not a CPU set is
//! `ERROR_CPU_SET_INVALID`. Inferred: `ERROR_INVALID_PARAMETER` for a NULL
//! count pointer, a NULL buffer with a count, a group other than 0, a
//! nonzero reserved word and masks that name no processor there is.

use core::mem::size_of;
use nt_types::{Ptr, SPtr};

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, write_u16, write_u32};
use nt_types::abi::{GroupAffinity, SystemCpuSetInformation};
use nt_types::memory::{
    PROCESS_AFFINITY_UPDATE_MODE, PROCESS_DEFAULT_CPU_SETS, PROCESS_GROUP_INFORMATION, SYSTEM_CPU_SET_INFORMATION,
};
use nt_types::sync::thread as th;

use crate::base::{FALSE, TRUE, bool_of, err, fail};
use crate::imports;

/// `ERROR_CPU_SET_INVALID`.
const ERROR_CPU_SET_INVALID: u32 = 813;
/// The most CPU sets: one per processor, at most 64.
const MAX_SETS: usize = 64;

/// The id of each processor's CPU set (0 for a processor there is not), or
/// the status.
fn set_ids() -> Result<[u32; MAX_SETS], u32> {
    let mut sets = [SystemCpuSetInformation::default(); MAX_SETS];
    let mut needed = 0u32;
    let size = size_of_val(&sets) as u32;
    let s = imports::NtQuerySystemInformationEx(
        SYSTEM_CPU_SET_INFORMATION,
        0,
        0,
        addr_of(&mut sets),
        size,
        addr_of(&mut needed),
    );
    if s != 0 {
        return Err(s);
    }
    let n = (needed as usize / size_of::<SystemCpuSetInformation>()).min(MAX_SETS);
    let mut ids = [0; MAX_SETS];
    for s in &sets[..n] {
        if let Some(id) = ids.get_mut(usize::from(s.logical_processor_index)) {
            *id = s.id;
        }
    }
    Ok(ids)
}

/// The processors of the `count` ids at `ids`, or FALSE with the error set.
fn mask_of_ids(ids: u64, count: u32) -> Result<u64, u32> {
    if count == 0 {
        return Ok(0);
    }
    if ids == 0 {
        return Err(fail(err::INVALID_PARAMETER));
    }
    let known = set_ids().map_err(bool_of)?;
    let ids = GuestPtr::<u32>::new(ids);
    let mut mask = 0;
    for i in 0..count as usize {
        let id = ids.add(i).read();
        match known.iter().position(|&k| k == id && id != 0) {
            Some(p) => mask |= 1u64 << p,
            None => return Err(fail(ERROR_CPU_SET_INVALID)),
        }
    }
    Ok(mask)
}

/// The processors of the `count` `GROUP_AFFINITY`s at `masks`, or FALSE with
/// the error set.
fn mask_of_groups(masks: u64, count: u16) -> Result<u64, u32> {
    if count == 0 || masks == 0 {
        return if count == 0 { Ok(0) } else { Err(fail(err::INVALID_PARAMETER)) };
    }
    let mut mask = 0;
    for i in 0..usize::from(count) {
        let a = GuestPtr::<GroupAffinity>::new(masks).add(i);
        let reserved = field!(a, GroupAffinity.reserved0).read()
            | field!(a, GroupAffinity.reserved1).read()
            | field!(a, GroupAffinity.reserved2).read();
        if field!(a, GroupAffinity.group).read() != 0 || reserved != 0 {
            return Err(fail(err::INVALID_PARAMETER));
        }
        mask |= nt_types::wide(field!(a, GroupAffinity.mask).read());
    }
    let known = set_ids().map_err(bool_of)?;
    let there = (0..MAX_SETS).filter(|&p| known[p] != 0).fold(0, |m, p| m | 1u64 << p);
    if mask & there == 0 {
        return Err(fail(err::INVALID_PARAMETER));
    }
    Ok(mask & there)
}

/// `mask` as CPU set ids into the `count` ULONGs at `ids`, their number into
/// `required`.
fn give_ids(mask: u64, ids: u64, count: u32, required: u64) -> u32 {
    write_u32(required, mask.count_ones());
    if mask == 0 {
        return TRUE;
    }
    if count < mask.count_ones() {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let known = match set_ids() {
        Ok(k) => k,
        Err(s) => return bool_of(s),
    };
    let ids = GuestPtr::<u32>::new(ids);
    for (i, p) in (0..MAX_SETS).filter(|p| mask & 1 << p != 0).enumerate() {
        ids.add(i).write(known[p]);
    }
    TRUE
}

/// `mask` as `GROUP_AFFINITY`s, one for the one group (none for no mask).
fn give_groups(mask: u64, masks: u64, count: u16, required: u64) -> u32 {
    write_u16(required, u16::from(mask != 0));
    if mask == 0 {
        return TRUE;
    }
    if count == 0 {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    give_affinity(masks, mask, 0);
    TRUE
}

/// `mask` of `group` into the `GROUP_AFFINITY` at `at`, field by field.
pub(crate) fn give_affinity(at: u64, mask: u64, group: u16) {
    let p = GuestPtr::<GroupAffinity>::new(at);
    field!(p, GroupAffinity.mask).write(nt_types::narrow(mask));
    field!(p, GroupAffinity.group).write(group);
    field!(p, GroupAffinity.reserved0).write(0);
    field!(p, GroupAffinity.reserved1).write(0);
    field!(p, GroupAffinity.reserved2).write(0);
}

/// A thread's or the process's selection, or FALSE with the error set. The
/// output pointers are checked first.
fn selection(of: Of, buffer: u64, count: u32, required: u64) -> Result<u64, u32> {
    if required == 0 || (buffer == 0 && count != 0) {
        return Err(fail(err::INVALID_PARAMETER));
    }
    let mut mask = 0u64;
    let s = match of {
        Of::Thread(h) => imports::NtQueryInformationThread(h, th::SELECTED_CPU_SETS, addr_of(&mut mask), 8, 0),
        Of::Process(h) => imports::NtQueryInformationProcess(h, PROCESS_DEFAULT_CPU_SETS, addr_of(&mut mask), 8, 0),
    };
    if s == 0 { Ok(mask) } else { Err(bool_of(s)) }
}

fn select(of: Of, mask: Result<u64, u32>) -> u32 {
    let mut mask = match mask {
        Ok(m) => m,
        Err(failed) => return failed,
    };
    bool_of(match of {
        Of::Thread(h) => imports::NtSetInformationThread(h, th::SELECTED_CPU_SETS, addr_of(&mut mask), 8),
        Of::Process(h) => imports::NtSetInformationProcess(h, PROCESS_DEFAULT_CPU_SETS, addr_of(&mut mask), 8),
    })
}

/// Whose CPU sets, by handle.
enum Of {
    Thread(u64),
    Process(u64),
}

/// `BOOL SetThreadSelectedCpuSets(HANDLE Thread, const ULONG *CpuSetIds,
/// ULONG CpuSetIdCount)`: each id one of `GetSystemCpuSetInformation`'s.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadSelectedCpuSets(thread: SPtr, ids: Ptr, count: u32) -> u32 {
    let thread = nt_types::wide_s(thread);
    let ids = nt_types::wide(ids);
    select(Of::Thread(thread), mask_of_ids(ids, count))
}

/// `BOOL SetThreadSelectedCpuSetMasks(HANDLE Thread, PGROUP_AFFINITY
/// CpuSetMasks, USHORT CpuSetMaskCount)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadSelectedCpuSetMasks(thread: SPtr, masks: Ptr, count: u16) -> u32 {
    let thread = nt_types::wide_s(thread);
    let masks = nt_types::wide(masks);
    select(Of::Thread(thread), mask_of_groups(masks, count))
}

/// `BOOL SetProcessDefaultCpuSets(HANDLE Process, const ULONG *CpuSetIds,
/// ULONG CpuSetIdCount)`
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDefaultCpuSets(process: SPtr, ids: Ptr, count: u32) -> u32 {
    let process = nt_types::wide_s(process);
    let ids = nt_types::wide(ids);
    select(Of::Process(process), mask_of_ids(ids, count))
}

/// `BOOL SetProcessDefaultCpuSetMasks(HANDLE Process, PGROUP_AFFINITY
/// CpuSetMasks, USHORT CpuSetMaskCount)`
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDefaultCpuSetMasks(process: SPtr, masks: Ptr, count: u16) -> u32 {
    let process = nt_types::wide_s(process);
    let masks = nt_types::wide(masks);
    select(Of::Process(process), mask_of_groups(masks, count))
}

/// `BOOL GetThreadSelectedCpuSets(HANDLE Thread, PULONG CpuSetIds, ULONG
/// CpuSetIdCount, PULONG RequiredIdCount)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadSelectedCpuSets(thread: SPtr, ids: Ptr, count: u32, required: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let ids = nt_types::wide(ids);
    let required = nt_types::wide(required);
    selection(Of::Thread(thread), ids, count, required).map_or_else(|f| f, |m| give_ids(m, ids, count, required))
}

/// `BOOL GetThreadSelectedCpuSetMasks(HANDLE Thread, PGROUP_AFFINITY
/// CpuSetMasks, USHORT CpuSetMaskCount, PUSHORT RequiredMaskCount)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadSelectedCpuSetMasks(thread: SPtr, masks: Ptr, count: u16, required: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let masks = nt_types::wide(masks);
    let required = nt_types::wide(required);
    let m = selection(Of::Thread(thread), masks, u32::from(count), required);
    m.map_or_else(|f| f, |m| give_groups(m, masks, count, required))
}

/// `BOOL GetProcessDefaultCpuSets(HANDLE Process, PULONG CpuSetIds, ULONG
/// CpuSetIdCount, PULONG RequiredIdCount)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessDefaultCpuSets(process: SPtr, ids: Ptr, count: u32, required: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let ids = nt_types::wide(ids);
    let required = nt_types::wide(required);
    selection(Of::Process(process), ids, count, required).map_or_else(|f| f, |m| give_ids(m, ids, count, required))
}

/// `BOOL GetProcessDefaultCpuSetMasks(HANDLE Process, PGROUP_AFFINITY
/// CpuSetMasks, USHORT CpuSetMaskCount, PUSHORT RequiredMaskCount)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessDefaultCpuSetMasks(process: SPtr, masks: Ptr, count: u16, required: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let masks = nt_types::wide(masks);
    let required = nt_types::wide(required);
    let m = selection(Of::Process(process), masks, u32::from(count), required);
    m.map_or_else(|f| f, |m| give_groups(m, masks, count, required))
}

/// `BOOL GetThreadGroupAffinity(HANDLE hThread, PGROUP_AFFINITY
/// GroupAffinity)`: group 0 and the mask `SetThreadAffinityMask` or
/// `SetThreadGroupAffinity` recorded. NULL is `ERROR_NOACCESS` (inferred, as
/// `SetThreadGroupAffinity`'s).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadGroupAffinity(thread: SPtr, affinity: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let affinity = nt_types::wide(affinity);
    if affinity == 0 {
        return fail(err::NOACCESS);
    }
    match crate::thread::basic(thread) {
        Ok(b) => {
            give_affinity(affinity, nt_types::wide(b.affinity_mask), 0);
            TRUE
        }
        Err(_) => FALSE,
    }
}

/// `BOOL GetProcessGroupAffinity(HANDLE hProcess, PUSHORT GroupCount, PUSHORT
/// GroupArray)`: `GroupCount` is the array's elements on input, the groups
/// on output, also when the array is short (`ERROR_INSUFFICIENT_BUFFER`,
/// Learn). NULL pointers are `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessGroupAffinity(process: SPtr, count: Ptr, groups: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let count = nt_types::wide(count);
    let groups = nt_types::wide(groups);
    let count = GuestPtr::<u16>::new(count);
    if count.is_null() || (groups == 0 && count.read() != 0) {
        return fail(err::INVALID_PARAMETER);
    }
    let mut group = 0u16;
    let s = imports::NtQueryInformationProcess(process, PROCESS_GROUP_INFORMATION, addr_of(&mut group), 2, 0);
    if s != 0 {
        return bool_of(s);
    }
    let room = count.read();
    count.write(1);
    if room == 0 {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    write_u16(groups, group);
    TRUE
}

/// `BOOL QueryProcessAffinityUpdateMode(HANDLE hProcess, PDWORD
/// lpdwFlags)`: `PROCESS_AFFINITY_ENABLE_AUTO_UPDATE` or 0, the default.
#[unsafe(no_mangle)]
pub extern "system" fn QueryProcessAffinityUpdateMode(process: SPtr, flags: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let flags = nt_types::wide(flags);
    if flags == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut mode = 0u32;
    let s = imports::NtQueryInformationProcess(process, PROCESS_AFFINITY_UPDATE_MODE, addr_of(&mut mode), 4, 0);
    if s == 0 {
        write_u32(flags, mode);
    }
    bool_of(s)
}

/// `BOOL SetProcessAffinityUpdateMode(HANDLE hProcess, DWORD dwFlags)`:
/// recorded; with one processor group there is no affinity to update.
/// Learn: the update cannot be turned on again once it was turned off
/// (`ERROR_ACCESS_DENIED`, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessAffinityUpdateMode(process: SPtr, flags: u32) -> u32 {
    let process = nt_types::wide_s(process);
    let mut mode = flags;
    bool_of(imports::NtSetInformationProcess(process, PROCESS_AFFINITY_UPDATE_MODE, addr_of(&mut mode), 4))
}
