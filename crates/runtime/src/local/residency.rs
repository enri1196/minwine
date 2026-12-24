//! The memory calls of D1111 on the VA manager: `NtWriteVirtualMemory`,
//! `NtLockVirtualMemory` and `NtUnlockVirtualMemory`,
//! `NtSetInformationVirtualMemory(VmPrefetchInformation)`, and
//! `MinwineAdviseVirtualMemory`.

use nt_types::procinfo::{self, MemoryRange, advise};

use super::*;

/// `NtWriteVirtualMemory(ProcessHandle, BaseAddress, Buffer,
/// NumberOfBytesToWrite, NumberOfBytesWritten)` of the current process, with
/// the checks and their order of [`read_virtual_memory`] (inferred). Unlike a
/// read, a write into a range with a page that is not writable writes what
/// lies before that page, with `STATUS_PARTIAL_COPY` and those bytes counted
/// (native run 51620172278, D1156). A source with a page that is not
/// readable writes nothing, as a read does (observed for a NULL source).
pub fn write_virtual_memory<H: Host>(
    vm: &Mutex<Vm<H>>,
    mem: &dyn GuestMemory,
    process: Result<(), NtStatus>,
    (address, buffer, length, bytes_written): (u64, u64, u64, u64),
) -> NtStatus {
    // What lies before the first page that is not writable. A range that
    // wraps or leaves user space is refused below.
    let end = address.checked_add(length).filter(|&e| e <= HIGHEST_USER_ADDRESS + 1);
    let writable = end.map_or(length, |end| {
        let vm = crate::dispatch::lock(vm);
        let mut at = address;
        while at < end {
            match vm.query(at) {
                Ok(i) if matches!(i.state, State::Committed(p) if p.writable()) => at = i.base + i.region_size,
                _ => break,
            }
        }
        at.min(end) - address
    });
    if writable == length || writable == 0 {
        return read_virtual_memory(vm, mem, process, (buffer, address, length, bytes_written));
    }
    match read_virtual_memory(vm, mem, process, (buffer, address, writable, bytes_written)) {
        NtStatus::SUCCESS => NtStatus::PARTIAL_COPY,
        s => s,
    }
}

/// The pages a process whose working set minimum is `minimum` bytes may
/// lock: "the number of pages in its minimum working set minus a small
/// overhead" (documented; the size of the overhead is observed, D1156).
pub fn lock_limit(minimum: u64) -> u64 {
    (minimum / PAGE_SIZE).saturating_sub(procinfo::LOCK_OVERHEAD_PAGES)
}

/// `NtLockVirtualMemory` (`lock`) and `NtUnlockVirtualMemory`: the process,
/// then `MapType`, `MAP_PROCESS` or `MAP_SYSTEM`; the latter needs the lock
/// pages privilege, which programs do not hold. The rounded range goes back.
/// The order of the checks is inferred.
pub fn lock<H: Host>(
    vm: &mut Vm<H>,
    (lock, map_type, max_pages): (bool, u32, u64),
    process: Handle,
    (base_ptr, base): (GuestPtr<u64>, u64),
    (size_ptr, size): (GuestPtr<u64>, u64),
) -> NtReply {
    let mut run = || {
        current(process)?;
        if map_type == 0 || map_type & !(procinfo::MAP_PROCESS | procinfo::MAP_SYSTEM) != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        if map_type & procinfo::MAP_SYSTEM != 0 {
            return Err(NtStatus::PRIVILEGE_NOT_HELD);
        }
        let (start, end, status) = if lock {
            let (a, b, was) = vm.lock_pages(base, size, max_pages)?;
            (a, b, if was { NtStatus::WAS_LOCKED } else { NtStatus::SUCCESS })
        } else {
            let (a, b) = vm.unlock_pages(base, size)?;
            (a, b, NtStatus::SUCCESS)
        };
        Ok(NtReply::Out { status, outputs: vec![Output::u64(base_ptr, start), Output::u64(size_ptr, end - start)] })
    };
    run().unwrap_or_else(NtReply::Status)
}

/// `VmPrefetchInformation` of the current process: documented as a strong
/// hint, so a range with nothing to read in is no error; an empty range is
/// `STATUS_INVALID_PARAMETER` (observed, D1156), with nothing read in
/// (inferred).
pub fn prefetch<H: Host>(vm: &mut Vm<H>, process: Result<(), NtStatus>, ranges: &[MemoryRange]) -> NtStatus {
    if let Err(s) = process {
        return s;
    }
    if ranges.iter().any(|r| r.size == 0) {
        return NtStatus::INVALID_PARAMETER;
    }
    for r in ranges {
        vm.prefetch_pages(r.address, r.size);
    }
    NtStatus::SUCCESS
}

/// `MinwineAdviseVirtualMemory(Operation, BaseAddress, Size)`. A discard of
/// pages that were all locked is `STATUS_WAS_LOCKED`, a success.
pub fn advise<H: Host>(vm: &mut Vm<H>, operation: u32, base: u64, size: u64) -> NtStatus {
    let r = match operation {
        advise::DISCARD => match vm.discard_pages(base, size) {
            Ok(true) => return NtStatus::WAS_LOCKED,
            r => r.map(drop),
        },
        advise::OFFER => vm.offer_pages(base, size),
        advise::RECLAIM => vm.reclaim_pages(base, size),
        _ => Err(NtStatus::INVALID_PARAMETER_1),
    };
    r.err().unwrap_or(NtStatus::SUCCESS)
}
