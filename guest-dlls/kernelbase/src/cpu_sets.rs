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

use nt_types::abi::{GroupAffinity, SystemCpuSetInformation};
use nt_types::memory::{
    PROCESS_AFFINITY_UPDATE_MODE, PROCESS_DEFAULT_CPU_SETS, PROCESS_GROUP_INFORMATION, SYSTEM_CPU_SET_INFORMATION,
};
use nt_types::sync::thread as th;

use crate::answer::{NOACCESS, R, Win32, boolean, check, of_status};
use crate::handle::Handle;
use crate::nt::{self, imports as ntdll};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::thread;

/// `ERROR_CPU_SET_INVALID`.
const CPU_SET_INVALID: Win32 = Win32(813);
/// The most CPU sets: one per processor, at most 64.
const MAX_SETS: usize = 64;

/// Processors of the one group, a bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Processors(u64);

impl Processors {
    const NONE: Processors = Processors(0);

    fn numbers(self) -> impl Iterator<Item = usize> {
        (0..MAX_SETS).filter(move |p| self.0 & 1 << p != 0)
    }

    fn count(self) -> u32 {
        self.0.count_ones()
    }

    fn with(self, processor: usize) -> Processors {
        Processors(self.0 | 1 << processor)
    }
}

/// The id of each processor's CPU set (0 for a processor there is not).
fn set_ids() -> R<[u32; MAX_SETS]> {
    let mut sets = [SystemCpuSetInformation::default(); MAX_SETS];
    let (mut needed, room) = (0, size_of_val(&sets) as u32);
    let (at, needed_at) = (GuestPtr::of(&mut sets).cast(), GuestPtr::of(&mut needed));
    // Of no process in particular: a NULL handle, in its 8 bytes.
    let (class, mut none) = (SYSTEM_CPU_SET_INFORMATION, 0u64);
    check(ntdll::NtQuerySystemInformationEx(class, GuestPtr::of(&mut none).cast(), 8, at, room, needed_at))?;
    let mut ids = [0; MAX_SETS];
    for set in sets.iter().take(needed as usize / size_of::<SystemCpuSetInformation>()) {
        if let Some(id) = ids.get_mut(usize::from(set.logical_processor_index)) {
            *id = set.id;
        }
    }
    Ok(ids)
}

/// The processors of the CPU sets with the ids `ids`.
fn of_ids(ids: GuestSlice<u32>) -> R<Processors> {
    if ids.is_empty() {
        return Ok(Processors::NONE);
    }
    let known = set_ids()?;
    ids.iter().try_fold(Processors::NONE, |of, id| match known.iter().position(|&k| k == id && id != 0) {
        Some(p) => Ok(of.with(p)),
        None => Err(CPU_SET_INVALID),
    })
}

/// The processors in `groups` that there are.
fn of_groups(groups: GuestSlice<GroupAffinity>) -> R<Processors> {
    if groups.is_empty() {
        return Ok(Processors::NONE);
    }
    let asked = groups.iter().try_fold(0, |mask, a| match a {
        GroupAffinity { group: 0, reserved0: 0, reserved1: 0, reserved2: 0, .. } => Ok(mask | nt_types::wide(a.mask)),
        _ => Err(Win32::INVALID_PARAMETER),
    })?;
    let known = set_ids()?;
    let there = (0..MAX_SETS).filter(|&p| known[p] != 0).fold(Processors::NONE, Processors::with);
    match asked & there.0 {
        0 => Err(Win32::INVALID_PARAMETER),
        both => Ok(Processors(both)),
    }
}

/// `processors` as CPU set ids into the room `ids`, their number to
/// `required`.
fn give_ids(processors: Processors, ids: GuestSlice<u32>, required: GuestPtr<u32>) -> R<()> {
    required.write(processors.count());
    if (ids.len() as u32) < processors.count() {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    if processors != Processors::NONE {
        let known = set_ids()?;
        processors.numbers().enumerate().for_each(|(i, p)| ids.set(i, known[p]));
    }
    Ok(())
}

/// `affinity` as the program's `GROUP_AFFINITY`s, one for the one group (none for no
/// processor).
pub(crate) fn give_groups(
    affinity: GroupAffinity,
    groups: GuestSlice<GroupAffinity>,
    required: GuestPtr<u16>,
) -> R<()> {
    let some = affinity.mask != 0;
    required.write(some.into());
    if some && groups.is_empty() {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    if some {
        groups.set(0, affinity);
    }
    Ok(())
}

/// Whose CPU sets, by handle.
#[derive(Clone, Copy)]
enum Of {
    Thread(Handle),
    Process(Handle),
}

impl Of {
    /// What is selected.
    fn selection(self) -> R<Processors> {
        let mask = match self {
            Of::Thread(h) => nt::thread_information(h, th::SELECTED_CPU_SETS),
            Of::Process(h) => nt::process_information(h, PROCESS_DEFAULT_CPU_SETS),
        };
        mask.map(Processors).map_err(of_status)
    }

    fn select(self, processors: R<Processors>) -> u32 {
        boolean(processors.and_then(|Processors(mask)| {
            check(match self {
                Of::Thread(h) => nt::set_thread_information(h, th::SELECTED_CPU_SETS, mask),
                Of::Process(h) => nt::set_process_information(h, PROCESS_DEFAULT_CPU_SETS, mask),
            })
        }))
    }

    fn give_ids(self, ids: GuestPtr<u32>, count: u32, required: GuestPtr<u32>) -> R<()> {
        give_ids(self.selection()?, GuestSlice::new(ids, count as usize), required)
    }

    fn give_groups(self, groups: GuestPtr<GroupAffinity>, count: u16, required: GuestPtr<u16>) -> R<()> {
        let affinity = GroupAffinity { mask: nt_types::narrow(self.selection()?.0), ..Default::default() };
        give_groups(affinity, GuestSlice::new(groups, count.into()), required)
    }
}

/// `BOOL SetThreadSelectedCpuSets(HANDLE Thread, const ULONG *CpuSetIds,
/// ULONG CpuSetIdCount)`: each id one of `GetSystemCpuSetInformation`'s.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadSelectedCpuSets(thread: Handle, ids: GuestPtr<u32>, count: u32) -> u32 {
    Of::Thread(thread).select(of_ids(GuestSlice::new(ids, count as usize)))
}

/// `BOOL SetThreadSelectedCpuSetMasks(HANDLE Thread, PGROUP_AFFINITY
/// CpuSetMasks, USHORT CpuSetMaskCount)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadSelectedCpuSetMasks(thread: Handle, masks: GuestPtr<GroupAffinity>, count: u16) -> u32 {
    Of::Thread(thread).select(of_groups(GuestSlice::new(masks, count.into())))
}

/// `BOOL SetProcessDefaultCpuSets(HANDLE Process, const ULONG *CpuSetIds,
/// ULONG CpuSetIdCount)`
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDefaultCpuSets(process: Handle, ids: GuestPtr<u32>, count: u32) -> u32 {
    Of::Process(process).select(of_ids(GuestSlice::new(ids, count as usize)))
}

/// `BOOL SetProcessDefaultCpuSetMasks(HANDLE Process, PGROUP_AFFINITY
/// CpuSetMasks, USHORT CpuSetMaskCount)`
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDefaultCpuSetMasks(
    process: Handle,
    masks: GuestPtr<GroupAffinity>,
    count: u16,
) -> u32 {
    Of::Process(process).select(of_groups(GuestSlice::new(masks, count.into())))
}

/// `BOOL GetThreadSelectedCpuSets(HANDLE Thread, PULONG CpuSetIds, ULONG
/// CpuSetIdCount, PULONG RequiredIdCount)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadSelectedCpuSets(
    thread: Handle,
    ids: GuestPtr<u32>,
    count: u32,
    required: GuestPtr<u32>,
) -> u32 {
    boolean(Of::Thread(thread).give_ids(ids, count, required))
}

/// `BOOL GetThreadSelectedCpuSetMasks(HANDLE Thread, PGROUP_AFFINITY
/// CpuSetMasks, USHORT CpuSetMaskCount, PUSHORT RequiredMaskCount)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadSelectedCpuSetMasks(
    thread: Handle,
    masks: GuestPtr<GroupAffinity>,
    count: u16,
    required: GuestPtr<u16>,
) -> u32 {
    boolean(Of::Thread(thread).give_groups(masks, count, required))
}

/// `BOOL GetProcessDefaultCpuSets(HANDLE Process, PULONG CpuSetIds, ULONG
/// CpuSetIdCount, PULONG RequiredIdCount)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessDefaultCpuSets(
    process: Handle,
    ids: GuestPtr<u32>,
    count: u32,
    required: GuestPtr<u32>,
) -> u32 {
    boolean(Of::Process(process).give_ids(ids, count, required))
}

/// `BOOL GetProcessDefaultCpuSetMasks(HANDLE Process, PGROUP_AFFINITY
/// CpuSetMasks, USHORT CpuSetMaskCount, PUSHORT RequiredMaskCount)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessDefaultCpuSetMasks(
    process: Handle,
    masks: GuestPtr<GroupAffinity>,
    count: u16,
    required: GuestPtr<u16>,
) -> u32 {
    boolean(Of::Process(process).give_groups(masks, count, required))
}

/// `BOOL GetThreadGroupAffinity(HANDLE hThread, PGROUP_AFFINITY
/// GroupAffinity)`: group 0 and the mask `SetThreadAffinityMask` or
/// `SetThreadGroupAffinity` recorded. NULL is `ERROR_NOACCESS`, for 32-bit code
/// `ERROR_INVALID_PARAMETER` (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadGroupAffinity(thread: Handle, affinity: GuestPtr<GroupAffinity>) -> u32 {
    if affinity.is_null() {
        let wow64 = cfg!(target_pointer_width = "32");
        return boolean(Err(if wow64 { Win32::INVALID_PARAMETER } else { NOACCESS }));
    }
    boolean(thread::basic(thread).map(|info| {
        affinity.write(GroupAffinity { mask: info.affinity_mask, ..Default::default() });
    }))
}

/// `BOOL GetProcessGroupAffinity(HANDLE hProcess, PUSHORT GroupCount, PUSHORT
/// GroupArray)`: `GroupCount` is the array's elements on input, the groups
/// on output, also when the array is short (`ERROR_INSUFFICIENT_BUFFER`,
/// Learn). No place for the count is `ERROR_INVALID_PARAMETER` (inferred), an array of
/// some elements at NULL `ERROR_NOACCESS` (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessGroupAffinity(process: Handle, count: GuestPtr<u16>, groups: GuestPtr<u16>) -> u32 {
    if count.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let room = count.read();
    if groups.is_null() && room != 0 {
        return boolean(Err(NOACCESS));
    }
    boolean(nt::process_information(process, PROCESS_GROUP_INFORMATION).map_err(of_status).and_then(|group: u16| {
        count.write(1);
        if room == 0 {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        groups.write(group);
        Ok(())
    }))
}

/// `BOOL QueryProcessAffinityUpdateMode(HANDLE hProcess, PDWORD
/// lpdwFlags)`: `PROCESS_AFFINITY_ENABLE_AUTO_UPDATE` or 0, the default. No
/// place for it is fine (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn QueryProcessAffinityUpdateMode(process: Handle, flags: GuestPtr<u32>) -> u32 {
    boolean(nt::process_information(process, PROCESS_AFFINITY_UPDATE_MODE).map_err(of_status).map(|mode| {
        if !flags.is_null() {
            flags.write(mode);
        }
    }))
}

/// `BOOL SetProcessAffinityUpdateMode(HANDLE hProcess, DWORD dwFlags)`:
/// recorded; with one processor group there is no affinity to update.
/// Learn: the update cannot be turned on again once it was turned off
/// (`ERROR_ACCESS_DENIED`, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessAffinityUpdateMode(process: Handle, flags: u32) -> u32 {
    boolean(check(nt::set_process_information(process, PROCESS_AFFINITY_UPDATE_MODE, flags)))
}
