//! The virtual-memory `Local` calls on the VA manager (plan M3):
//! `Nt{Allocate,Free,Protect,Query}VirtualMemory`, and the VA side of the
//! section views (D170): the placement of `NtMapViewOfSection`,
//! `NtUnmapViewOfSection` and `NtFlushVirtualMemory`, which the dispatcher
//! drives because they also need the NT layer, guest copies and host I/O
//! outside the VA manager's lock.
//!
//! M9 Task 52 (D729, D730): `MEM_WRITE_WATCH`, `NtGetWriteWatch` and
//! `NtResetWriteWatch`, with the argument checks and their order from the
//! native runs filed in `docs/m9-evidence/task52-README.md`.
//!
//! Arguments arrive decoded by `nt_abi::local`; results go back as an
//! `NtReply` that the dispatcher copies out. Status values follow the
//! oracle where Windows documents nothing else (D42): for example
//! committing in free memory is `STATUS_NOT_MAPPED_VIEW`, protecting free
//! memory or freeing an image view `STATUS_INVALID_PARAMETER`.

use std::sync::Mutex;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_abi::local::{ExtendedAllocation, LocalRequest};
use nt_abi::{NtReply, Output};
use nt_types::abi::{MemoryBasicInformation, MemoryRegionInformation};
use nt_types::layout::{ALLOCATION_GRANULARITY, GUEST_END, GUEST_START, PAGE_SIZE};
use nt_types::memory::*;
use nt_types::{Handle, NtStatus};

use crate::vm::{Host, MemType, Protect, State, View, Vm, VmError};

mod residency;
pub use residency::{advise, lock, lock_limit, prefetch, write_virtual_memory};

/// `STATUS_INVALID_PARAMETER_3`: a bad `ZeroBits`.
const STATUS_INVALID_PARAMETER_3: NtStatus = NtStatus(0xC000_00F1);

/// Windows x64's highest user-mode address (`MmHighestUserAddress`): a
/// write-watch base above it is a kernel address, `STATUS_INVALID_PARAMETER_3`
/// (`_2` for `NtResetWriteWatch`), r1 `kernel-address`. minwine's guest
/// range ends lower ([`GUEST_END`]); a base between the two is simply not
/// a watched allocation, as on Windows.
pub(crate) const HIGHEST_USER_ADDRESS: u64 = 0x7FFF_FFFE_FFFF;

/// One past the last `MEMORY_INFORMATION_CLASS` treated as known.
const MAX_MEMORY_CLASS: u32 = 16;

fn protect_status(e: VmError) -> NtStatus {
    match e {
        VmError::InvalidProtection(_) => NtStatus::INVALID_PAGE_PROTECTION,
        VmError::InvalidParameter | VmError::OutOfRange { .. } => NtStatus::INVALID_PARAMETER,
        VmError::Conflict { .. } => NtStatus::CONFLICTING_ADDRESSES,
        VmError::NoMemory { .. } | VmError::Host(_) => NtStatus::NO_MEMORY,
        VmError::NotReserved { .. } => NtStatus::MEMORY_NOT_ALLOCATED,
        VmError::NotCommitted { .. } => NtStatus::NOT_COMMITTED,
        VmError::AccessDenied { .. } => NtStatus::ACCESS_DENIED,
        VmError::NotAtBase { .. } => NtStatus::FREE_VM_NOT_AT_BASE,
    }
}

/// The page protection for a request. `PAGE_WRITECOPY` and
/// `PAGE_EXECUTE_WRITECOPY` exist only for mapped and image memory.
fn protection(v: u32, kind: MemType) -> Result<Protect, NtStatus> {
    let p = Protect::from_win32(v).map_err(protect_status)?;
    if p.write_copy() && kind == MemType::Private {
        return Err(NtStatus::INVALID_PAGE_PROTECTION);
    }
    Ok(p)
}

/// The highest address `ZeroBits` allows, as the oracle computes it:
/// 1 to 21 are counted from bit 31, 32 and up are a mask.
pub fn zero_bits_limit(zero_bits: u64) -> Result<Option<u64>, NtStatus> {
    match zero_bits {
        0 => Ok(None),
        1..=21 => Ok(Some((1u64 << (32 - zero_bits)) - 1)),
        22..=31 => Err(STATUS_INVALID_PARAMETER_3),
        mask => Ok(Some(u64::MAX >> mask.leading_zeros())),
    }
}

fn page_bounds(addr: u64, size: u64) -> Option<(u64, u64)> {
    let start = addr & !(PAGE_SIZE - 1);
    let end = addr.checked_add(size)?.checked_next_multiple_of(PAGE_SIZE)?;
    Some((start, end))
}

/// The reply of a call that writes back a base address and a size.
fn base_and_size(base_ptr: GuestPtr<u64>, base: u64, size_ptr: GuestPtr<u64>, size: u64) -> NtReply {
    NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u64(base_ptr, base), Output::u64(size_ptr, size)] }
}

/// Handle a virtual-memory request. The other local requests are the
/// dispatcher's (`crate::dispatch`) and are refused here.
pub fn handle<H: Host>(vm: &mut Vm<H>, req: LocalRequest) -> NtReply {
    let r = match req {
        LocalRequest::AllocateVirtualMemory {
            process,
            base_ptr,
            base,
            zero_bits,
            size_ptr,
            size,
            allocation_type,
            protect,
        } => current(process)
            .and_then(|()| allocate(vm, base, zero_bits, size, allocation_type, protect))
            .map(|(b, s)| base_and_size(base_ptr, b, size_ptr, s)),
        LocalRequest::AllocateVirtualMemoryEx {
            process,
            base_ptr,
            base,
            size_ptr,
            size,
            allocation_type,
            protect,
            extended,
        } => current(process)
            .and_then(|()| allocate_ex(vm, base, size, allocation_type, protect, &extended))
            .map(|(b, s)| base_and_size(base_ptr, b, size_ptr, s)),
        LocalRequest::FreeVirtualMemory { process, base_ptr, base, size_ptr, size, free_type } => current(process)
            .and_then(|()| free(vm, base, size, free_type))
            .map(|(b, s)| base_and_size(base_ptr, b, size_ptr, s)),
        LocalRequest::ProtectVirtualMemory { process, base_ptr, base, size_ptr, size, new_protect, old_protect } => {
            let protected = current(process).and_then(|()| protect_range(vm, base, size, new_protect));
            if let Err(status) = protected
                && process == Handle::CURRENT_PROCESS
                && vm.view_at(base).is_some()
            {
                // D176: guarded NT copy-out supports the observed Win32
                // failure output without changing private-memory behavior.
                return NtReply::Out { status, outputs: vec![Output::u32(old_protect, PAGE_NOACCESS)] };
            }
            protected.map(|(b, s, old)| NtReply::Out {
                status: NtStatus::SUCCESS,
                outputs: vec![Output::u64(base_ptr, b), Output::u64(size_ptr, s), Output::u32(old_protect, old)],
            })
        }
        LocalRequest::QueryVirtualMemory { process, address, class, buffer, length, return_length } => {
            let answer = |()| query_bytes(vm, address, class, buffer.addr(), length);
            current(process).and_then(answer).map(|(data, written)| {
                let mut outputs = vec![Output::new(buffer.addr(), data)];
                if let Some(rl) = return_length {
                    outputs.push(Output::u64(rl, written));
                }
                NtReply::Out { status: NtStatus::SUCCESS, outputs }
            })
        }
        LocalRequest::ResetWriteWatch { process, base, size } => {
            reset_write_watch(vm, process, base, size).map(|()| NtReply::Status(NtStatus::SUCCESS))
        }
        // The loader's and the time calls are the dispatcher's, and so is
        // `NtGetWriteWatch`, which copies in and out around the VA
        // manager's lock ([`get_write_watch`]).
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    };
    r.unwrap_or_else(NtReply::Status)
}

/// `NtQueryVirtualMemory`'s answer in a buffer at `buffer`, and the length it
/// needs.
pub(crate) fn query_bytes<H: Host>(
    vm: &Vm<H>,
    address: u64,
    class: u32,
    buffer: u64,
    length: u64,
) -> Result<(Vec<u8>, u64), NtStatus> {
    match class {
        MEMORY_REGION_INFORMATION => region_information(vm, address, buffer, length),
        _ => query(vm, address, class, buffer, length)
            .map(|info| (guest_mem::to_bytes(&info), size_of::<MemoryBasicInformation>() as u64)),
    }
}

/// Only the current process: there are no other process handles (plan §1).
fn current(process: Handle) -> Result<(), NtStatus> {
    if process == Handle::CURRENT_PROCESS { Ok(()) } else { Err(NtStatus::INVALID_HANDLE) }
}

/// The process of a write-watch call (D730): the current process only, as
/// for the other virtual-memory calls; NULL `STATUS_INVALID_HANDLE` and the
/// current-thread pseudo handle `STATUS_OBJECT_TYPE_MISMATCH` as observed
/// (r1/r2 `process-null`, `process-thread-pseudo`). A real handle to this
/// process is `STATUS_INVALID_HANDLE` here: Windows takes one with
/// `PROCESS_VM_OPERATION` (r1 `process-own-vmop`), and refuses one without
/// it with `STATUS_ACCESS_DENIED` (r1 `process-own-query`).
fn watch_process(process: Handle) -> Result<(), NtStatus> {
    match process {
        Handle::CURRENT_PROCESS => Ok(()),
        Handle::CURRENT_THREAD => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        _ => Err(NtStatus::INVALID_HANDLE),
    }
}

/// The watched range of a write-watch call: `base` rounded down and
/// `base + size` rounded up to pages, inside one watched reservation, else
/// `STATUS_INVALID_PARAMETER_1` (r1 `basic`, `others`).
fn watched_range<H: Host>(vm: &Vm<H>, base: u64, size: u64) -> Result<(u64, u64), NtStatus> {
    let (start, end) = page_bounds(base, size).ok_or(NtStatus::INVALID_PARAMETER_1)?;
    vm.watched_region(start, end).map(|_| (start, end)).ok_or(NtStatus::INVALID_PARAMETER_1)
}

/// `NtResetWriteWatch(ProcessHandle, BaseAddress, RegionSize)` (D730): size
/// 0 `_3`, a kernel base `_2`, the process, the range (`_1`, also for a
/// NULL base); then every page of the range reads as unwritten, reserved
/// and decommitted pages included (r1 `rw-*`, `nrw-*`; r2 `nrw-*`).
fn reset_write_watch<H: Host>(vm: &mut Vm<H>, process: Handle, base: u64, size: u64) -> Result<(), NtStatus> {
    if size == 0 {
        return Err(NtStatus::INVALID_PARAMETER_3);
    }
    if base > HIGHEST_USER_ADDRESS {
        return Err(NtStatus::INVALID_PARAMETER_2);
    }
    watch_process(process)?;
    let (start, end) = watched_range(vm, base, size)?;
    vm.written_pages(start, end, 0, true, &mut Vec::new()).map_err(protect_status)
}

/// Touch the bytes `addr..addr + len` for writing, one 8-byte window (or
/// fewer) per page they span, by writing back what is read: the outputs of
/// `NtGetWriteWatch` fail with `STATUS_ACCESS_VIOLATION` before anything is
/// reset, and with nothing changed (r1 `null-addrs-reset`, `null-gran`).
fn probe_write(mem: &dyn GuestMemory, addr: u64, len: u64) -> Result<(), NtStatus> {
    if len == 0 {
        return Ok(());
    }
    let end = addr.checked_add(len).ok_or(NtStatus::ACCESS_VIOLATION)?;
    let mut at = addr;
    while at < end {
        let n = (end - at).min(8) as usize;
        let mut b = [0u8; 8];
        mem.read(at, &mut b[..n])?;
        mem.write(at, &b[..n])?;
        at = (at | (PAGE_SIZE - 1)) + 1;
    }
    Ok(())
}

/// `NtGetWriteWatch(ProcessHandle, Flags, BaseAddress, RegionSize,
/// UserAddressArray, EntriesInUserAddressArray, Granularity)` (D730). The
/// checks run in the order the native runs show where they show one (r1
/// `basic`, `others`; r2 `misc`), the rest is minwine's: size 0 `_4`, flags
/// other than `WRITE_WATCH_FLAG_RESET` `_2`, `*Entries` unreadable
/// `STATUS_ACCESS_VIOLATION` and 0 `_5`, a kernel base `_3`, the process,
/// the range `_1`, then the outputs probed for writing (at most as many
/// entries as the range has pages). Then, under the VA manager's lock, the
/// written pages of the range, ascending, at most `*Entries`, reset with the
/// flag (only those returned); then the addresses, `*Entries` (the number
/// returned) and `*Granularity` (4096) are written. Nothing is written or
/// reset on failure. Guest memory is never touched under the lock.
pub fn get_write_watch<H: Host>(
    vm: &Mutex<Vm<H>>,
    mem: &dyn GuestMemory,
    (process, flags, base, size): (Handle, u32, u64, u64),
    (addresses, count, granularity): (u64, u64, u64),
) -> NtStatus {
    // 32-bit code's array has 4-byte addresses (D1152).
    let (addresses, word) = nt_abi::iosb_layout(addresses);
    let run = || -> Result<NtStatus, NtStatus> {
        if size == 0 {
            return Err(NtStatus::INVALID_PARAMETER_4);
        }
        if flags & !WRITE_WATCH_FLAG_RESET != 0 {
            return Err(NtStatus::INVALID_PARAMETER_2);
        }
        let entries = mem.read_u64(count)?;
        if entries == 0 {
            return Err(NtStatus::INVALID_PARAMETER_5);
        }
        if base > HIGHEST_USER_ADDRESS {
            return Err(NtStatus::INVALID_PARAMETER_3);
        }
        watch_process(process)?;
        let (start, end) = watched_range(&crate::dispatch::lock(vm), base, size)?;
        let max = entries.min((end - start) / PAGE_SIZE);
        probe_write(mem, addresses, max * word as u64)?;
        probe_write(mem, count, 8)?;
        probe_write(mem, granularity, 4)?;
        let mut pages = Vec::new();
        {
            let mut vm = crate::dispatch::lock(vm);
            // Freed or replaced while the outputs were probed.
            let (start, end) = watched_range(&vm, base, size)?;
            vm.written_pages(start, end, max, flags & WRITE_WATCH_FLAG_RESET != 0, &mut pages)
                .map_err(protect_status)?;
        }
        let mut outputs = Vec::with_capacity(3);
        if !pages.is_empty() {
            outputs.push(Output::new(
                addresses,
                pages.iter().flat_map(|p| p.to_le_bytes().into_iter().take(word)).collect(),
            ));
        }
        outputs.push(Output::u64(GuestPtr::new(count), pages.len() as u64));
        outputs.push(Output::u32(GuestPtr::new(granularity), PAGE_SIZE as u32));
        Ok(nt_abi::complete(&NtReply::Out { status: NtStatus::SUCCESS, outputs }, mem).status)
    };
    run().unwrap_or_else(|s| s)
}

/// The bytes of `[addr, addr + len)` before the first page that is not
/// committed memory whose protection passes `ok`; 0 for a range that wraps.
pub(crate) fn passing<H: Host>(vm: &Vm<H>, addr: u64, len: u64, ok: fn(Protect) -> bool) -> u64 {
    let Some(end) = addr.checked_add(len) else { return 0 };
    let mut at = addr;
    while at < end {
        match vm.query(at) {
            Ok(i) if matches!(i.state, State::Committed(p) if ok(p)) => at = i.base + i.region_size,
            _ => break,
        }
    }
    at.min(end) - addr
}

/// Does every page of `[addr, addr + len)` (len > 0) lie in committed
/// memory whose protection passes `ok`?
pub(crate) fn pages_pass<H: Host>(vm: &Vm<H>, addr: u64, len: u64, ok: fn(Protect) -> bool) -> bool {
    passing(vm, addr, len, ok) == len
}

/// The most bytes [`read_virtual_memory`] copies at once. Nothing is read of a
/// piece that does not all read, but the pieces before it are: a longer read
/// that ran out of its region on Windows had written past a buffer of
/// `0x23456` bytes (`m11_b_p18_control`, native run 52106714478, D1417). The
/// size of a piece is inferred.
pub(crate) const READ_CHUNK: u64 = 64 << 10;

/// `NtReadVirtualMemory(ProcessHandle, BaseAddress, Buffer,
/// NumberOfBytesToRead, NumberOfBytesRead)` (D988) of the current process,
/// its handle already resolved (`process`). Native run 50495258775 on
/// Windows 26100: a source range with a page that is not committed and
/// readable (address 0 included) is `STATUS_PARTIAL_COPY` with nothing
/// copied and 0 read; a length of 0 succeeds with 0 read; a NULL
/// `NumberOfBytesRead` is allowed. A destination is written up to its first
/// page that takes no write, with `STATUS_PARTIAL_COPY` and those bytes
/// counted (native run 52106714478, D1417). A range that wraps or passes the
/// highest user address is `STATUS_ACCESS_VIOLATION`, and the count is
/// probed for writing first (both inferred, ReactOS's order). A page that
/// faults during the copy (freed meanwhile) ends it with
/// `STATUS_PARTIAL_COPY` and the bytes copied before it.
pub fn read_virtual_memory<H: Host>(
    vm: &Mutex<Vm<H>>,
    mem: &dyn GuestMemory,
    process: Result<(), NtStatus>,
    (address, buffer, length, bytes_read): (u64, u64, u64, u64),
) -> NtStatus {
    let run = || -> Result<NtStatus, NtStatus> {
        let beyond = |a: u64| a.checked_add(length).is_none_or(|e| e > HIGHEST_USER_ADDRESS + 1);
        if beyond(address) || beyond(buffer) {
            return Err(NtStatus::ACCESS_VIOLATION);
        }
        if bytes_read != 0 {
            probe_write(mem, bytes_read, 8)?;
        }
        process?;
        let mut done = 0u64;
        let mut status = NtStatus::SUCCESS;
        if length != 0 {
            let room = {
                let vm = crate::dispatch::lock(vm);
                let source = match passing(&vm, address, length, Protect::readable) {
                    whole if whole == length => whole,
                    some => some - some % READ_CHUNK,
                };
                passing(&vm, buffer, source, Protect::writable)
            };
            if room != length {
                status = NtStatus::PARTIAL_COPY;
            }
            let mut chunk = Vec::new();
            while done < room {
                let n = (room - done).min(READ_CHUNK) as usize;
                chunk.resize(n, 0);
                if mem.read(address + done, &mut chunk).is_err() || mem.write(buffer + done, &chunk).is_err() {
                    status = NtStatus::PARTIAL_COPY;
                    break;
                }
                done += n as u64;
            }
        }
        if bytes_read != 0 {
            mem.write_u64(bytes_read, done)?;
        }
        Ok(status)
    };
    run().unwrap_or_else(|s| s)
}

pub(crate) fn allocate<H: Host>(
    vm: &mut Vm<H>,
    base: u64,
    zero_bits: u64,
    size: u64,
    allocation_type: u32,
    protect: u32,
) -> Result<(u64, u64), NtStatus> {
    const KNOWN: u32 = MEM_COMMIT | MEM_RESERVE | MEM_TOP_DOWN | MEM_RESET | MEM_RESET_UNDO;
    if allocation_type & MEM_PHYSICAL != 0 {
        // Windows accepts MEM_RESERVE | MEM_PHYSICAL | MEM_WRITE_WATCH (r2
        // `va-physical-ww`); MEM_PHYSICAL stays refused (D730).
        return Err(NtStatus::NOT_SUPPORTED);
    }
    // MEM_WRITE_WATCH needs MEM_RESERVE, and takes neither the resets, nor
    // large pages, nor an unknown bit (r1 `alloc`, D730).
    let watch = allocation_type & MEM_WRITE_WATCH != 0;
    if watch
        && (allocation_type & MEM_RESERVE == 0
            || allocation_type & (MEM_RESET | MEM_RESET_UNDO | MEM_LARGE_PAGES) != 0
            || allocation_type & !(KNOWN | MEM_WRITE_WATCH) != 0)
    {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if allocation_type & MEM_LARGE_PAGES != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let allocation_type = allocation_type & !MEM_WRITE_WATCH;
    if allocation_type & !KNOWN != 0 || size == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let limit = zero_bits_limit(zero_bits)?;
    let reset = allocation_type & (MEM_RESET | MEM_RESET_UNDO);
    if reset != 0 {
        // MEM_RESET and MEM_RESET_UNDO stand alone. Keeping the contents is
        // a valid way to "discard" them, so on committed pages both are
        // no-ops.
        if allocation_type != reset || reset == MEM_RESET | MEM_RESET_UNDO {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let (start, end) = page_bounds(base, size).ok_or(NtStatus::INVALID_PARAMETER)?;
        for page in (start..end).step_by(PAGE_SIZE as usize) {
            match vm.query(page).map_err(protect_status)?.state {
                State::Committed(_) => {}
                _ => return Err(NtStatus::NOT_COMMITTED),
            }
        }
        // MEM_RESET clears the watch of the pages it resets (r1
        // `after-mem-reset-5`); MEM_RESET_UNDO reports nothing (D730).
        if reset == MEM_RESET {
            vm.reset_written(start, end).map_err(protect_status)?;
        }
        return Ok((start, end - start));
    }
    if allocation_type & (MEM_COMMIT | MEM_RESERVE) == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let prot = protection(protect, MemType::Private)?;
    let reserve = allocation_type & MEM_RESERVE != 0 || base == 0;
    if reserve {
        let at = (base != 0).then_some(base);
        // MEM_COMMIT with it commits the whole reservation: one host mapping.
        let commit = allocation_type & MEM_COMMIT != 0;
        let start = if watch {
            // A host without write watches refuses the allocation rather
            // than give an unwatched region; the dispatcher says why.
            vm.write_watch_ready().map_err(|_| NtStatus::NOT_SUPPORTED)?;
            vm.reserve_watched(at, size, prot, commit)
        } else if commit {
            vm.reserve_committed(at, size, MemType::Private, prot)
        } else {
            vm.reserve(at, size, MemType::Private, prot)
        }
        .map_err(protect_status)?;
        let end = match at {
            Some(a) => page_bounds(a, size).ok_or(NtStatus::INVALID_PARAMETER)?.1,
            None => start + size.next_multiple_of(PAGE_SIZE),
        };
        if limit.is_some_and(|l| end - 1 > l) {
            let _ = vm.release(start);
            return Err(NtStatus::NO_MEMORY);
        }
        return Ok((start, end - start));
    }
    // Commit inside an existing reservation. Pages already committed get
    // the new protection, as under the oracle (D36).
    let (start, end) = page_bounds(base, size).ok_or(NtStatus::INVALID_PARAMETER)?;
    if start < GUEST_START || end > GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    match vm.region_at(start) {
        Some((rb, rs, kind)) if end <= rb + rs => {
            let prot = protection(protect, kind)?;
            // An image view's pages change protection as a module's do.
            if let Some((_, _, v)) = vm.view_at(start).filter(|_| kind != MemType::Image) {
                within_view(prot, v.max, v.shared)?;
            }
            vm.commit(start, end - start, prot).map_err(protect_status)?;
            Ok((start, end - start))
        }
        _ => Err(NtStatus::NOT_MAPPED_VIEW),
    }
}

/// `NtAllocateVirtualMemoryEx` (D838): `NtAllocateVirtualMemory` with
/// ZeroBits 0, or, with `MEM_ADDRESS_REQUIREMENTS`, a new private
/// reservation inside the window and on the alignment it names. Native
/// run 48995863837 (m11_filemem_probe) gives the checks, all
/// `STATUS_INVALID_PARAMETER`: a base with requirements, a lowest address
/// off the 64 KiB granularity, a highest address not ending a granule,
/// the lowest above the highest, an alignment that is not a power of two
/// of at least 64 KiB, a window smaller than the size; 0 means "none" for
/// each. A highest address past the user range is refused too (inferred).
/// The placeholder types: `MEM_RESERVE_PLACEHOLDER` without `MEM_RESERVE`,
/// with `MEM_COMMIT` or with a protection other than `PAGE_NOACCESS` is
/// `STATUS_INVALID_PARAMETER` (observed); minwine has no placeholders, so
/// a valid placeholder request is `STATUS_NOT_SUPPORTED`. The NUMA node
/// is the dispatcher's to check; memory has no node affinity here.
fn allocate_ex<H: Host>(
    vm: &mut Vm<H>,
    base: u64,
    size: u64,
    allocation_type: u32,
    protect: u32,
    extended: &ExtendedAllocation,
) -> Result<(u64, u64), NtStatus> {
    if allocation_type & (MEM_RESERVE_PLACEHOLDER | MEM_REPLACE_PLACEHOLDER) != 0 {
        if allocation_type & MEM_RESERVE_PLACEHOLDER != 0
            && (allocation_type & MEM_RESERVE == 0
                || allocation_type & (MEM_COMMIT | MEM_REPLACE_PLACEHOLDER) != 0
                || protect != PAGE_NOACCESS)
        {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let Some(r) = extended.requirements else {
        return allocate(vm, base, 0, size, allocation_type, protect);
    };
    if base != 0 || size == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let window_end = match r.highest {
        0 => u64::MAX,
        h if h > HIGHEST_USER_ADDRESS || !(h + 1).is_multiple_of(ALLOCATION_GRANULARITY) => {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        h => h + 1,
    };
    let alignment = if r.alignment == 0 { ALLOCATION_GRANULARITY } else { r.alignment };
    let size = size.checked_next_multiple_of(PAGE_SIZE).ok_or(NtStatus::INVALID_PARAMETER)?;
    if !r.lowest.is_multiple_of(ALLOCATION_GRANULARITY)
        || r.lowest >= window_end
        || !alignment.is_power_of_two()
        || alignment < ALLOCATION_GRANULARITY
        || window_end - r.lowest < size
    {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // A new reservation: the requirements place it. Write watches, the
    // resets, physical and large pages are not taken with them here.
    if allocation_type & (MEM_WRITE_WATCH | MEM_PHYSICAL | MEM_LARGE_PAGES) != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if allocation_type & !(MEM_COMMIT | MEM_RESERVE | MEM_TOP_DOWN) != 0
        || allocation_type & (MEM_COMMIT | MEM_RESERVE) == 0
    {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let prot = protection(protect, MemType::Private)?;
    let commit = (allocation_type & MEM_COMMIT != 0).then_some(prot);
    let start = vm.reserve_in((r.lowest, window_end, alignment), size, prot, commit).map_err(protect_status)?;
    Ok((start, size))
}

pub(crate) fn free<H: Host>(vm: &mut Vm<H>, base: u64, size: u64, free_type: u32) -> Result<(u64, u64), NtStatus> {
    if base >= GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER); // Server 2025 K3.
    }
    let release = match free_type {
        MEM_RELEASE => true,
        MEM_DECOMMIT => false,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let page = base & !(PAGE_SIZE - 1);
    let (rb, rs, kind) = vm.region_at(page).ok_or(NtStatus::MEMORY_NOT_ALLOCATED)?;
    if kind == MemType::Mapped {
        return Err(if release && base != rb {
            NtStatus::FREE_VM_NOT_AT_BASE
        } else {
            NtStatus::UNABLE_TO_DELETE_SECTION
        });
    }
    if kind == MemType::Image {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if size == 0 {
        if release {
            if page != rb {
                return Err(NtStatus::FREE_VM_NOT_AT_BASE);
            }
            vm.release(rb).map_err(protect_status)?;
            return Ok((rb, rs));
        }
        // Decommit from the address to the end of the reservation.
        let len = rb + rs - page;
        vm.decommit(page, len).map_err(protect_status)?;
        return Ok((page, len));
    }
    let (start, end) = page_bounds(base, size).ok_or(NtStatus::INVALID_PARAMETER)?;
    if end > rb + rs {
        return Err(NtStatus::MEMORY_NOT_ALLOCATED);
    }
    if release {
        vm.release_range(start, end - start).map_err(protect_status)?;
    } else {
        vm.decommit(start, end - start).map_err(protect_status)?;
    }
    Ok((start, end - start))
}

pub(crate) fn protect_range<H: Host>(
    vm: &mut Vm<H>,
    base: u64,
    size: u64,
    new: u32,
) -> Result<(u64, u64, u32), NtStatus> {
    // A size of 0 still names the page holding `base`.
    let (start, end) = page_bounds(base, size.max(1)).ok_or(NtStatus::INVALID_PARAMETER)?;
    let (rb, rs, kind) = vm.region_at(start).ok_or(NtStatus::INVALID_PARAMETER)?;
    if end > rb + rs {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let prot = protection(new, kind)?;
    // An image view's pages change protection as a module's do (D445).
    if let Some((_, _, v)) = vm.view_at(start).filter(|_| kind != MemType::Image) {
        within_view(prot, v.max, v.shared)?;
    }
    let old = vm.protect(start, end - start, prot).map_err(protect_status)?;
    Ok((start, end - start, old.to_win32()))
}

/// The exact map-time compatibility bound (D173). Shared-to-COW
/// conversion remains visibly unsupported under the approved subset.
fn within_view(p: Protect, max: Protect, shared: bool) -> Result<(), NtStatus> {
    if !nt_types::section::view_compatible(max.to_win32(), p.to_win32()) {
        return Err(NtStatus::SECTION_PROTECTION);
    }
    if shared && p.write_copy() {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    Ok(())
}

/// Where and how large a view is, from `NtMapViewOfSection`'s arguments
/// (D170 steps 8 to 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewPlan {
    /// The requested base; `None` lets the VA manager place it.
    pub base: Option<u64>,
    pub offset: u64,
    /// A page multiple.
    pub size: u64,
    /// The zero-bits limit on the view's last byte.
    pub limit: Option<u64>,
}

/// D170 steps 8 to 11: zero bits, alignment, range and size, against the
/// section's exact `section_size`.
pub fn plan_view(base: u64, zero_bits: u64, offset: u64, size: u64, section_size: u64) -> Result<ViewPlan, NtStatus> {
    use nt_types::layout::ALLOCATION_GRANULARITY;
    if (22..=32).contains(&zero_bits) || size > GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let limit = zero_bits_limit(zero_bits).map_err(|_| NtStatus::INVALID_PARAMETER)?;
    if !offset.is_multiple_of(ALLOCATION_GRANULARITY) || !base.is_multiple_of(ALLOCATION_GRANULARITY) {
        return Err(NtStatus::MAPPED_ALIGNMENT);
    }
    if base != 0 && !(GUEST_START..GUEST_END).contains(&base) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if offset >= section_size {
        return Err(NtStatus::INVALID_VIEW_SIZE);
    }
    let bytes = if size == 0 { section_size - offset } else { size };
    if bytes > section_size - offset {
        return Err(NtStatus::INVALID_VIEW_SIZE);
    }
    let size = bytes.checked_next_multiple_of(PAGE_SIZE).ok_or(NtStatus::INVALID_VIEW_SIZE)?;
    if base != 0 && base.checked_add(size).is_none_or(|end| end > GUEST_END) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(ViewPlan { base: (base != 0).then_some(base), offset, size, limit })
}

/// A failed map: the status, and a view that was placed and removed again
/// (to be dropped outside the lock).
pub type MapFailure<S> = (NtStatus, Option<View<S>>);

/// D170 steps 12 and 13: place and map the view. Returns its base and id.
/// On failure nothing is mapped. A view placed above the zero-bits limit is
/// removed again and returned with the error, for the caller to drop after
/// releasing the lock.
pub fn map_view<H: Host>(
    vm: &mut Vm<H>,
    plan: &ViewPlan,
    protect: u32,
    source: H::Source,
    shared: bool,
) -> Result<(u64, u64), MapFailure<H::Source>> {
    let prot = Protect::from_win32(protect).map_err(|e| (protect_status(e), None))?;
    let (base, id) = vm.map_view(plan.base, plan.size, prot, source, plan.offset, shared).map_err(|e| {
        let status = match e {
            VmError::Conflict { .. } => NtStatus::CONFLICTING_ADDRESSES,
            VmError::AccessDenied { .. } => NtStatus::ACCESS_DENIED,
            VmError::InvalidParameter | VmError::OutOfRange { .. } => NtStatus::INVALID_PARAMETER,
            _ => NtStatus::NO_MEMORY,
        };
        (status, None)
    })?;
    if plan.limit.is_some_and(|l| base + plan.size - 1 > l) {
        let removed = vm.unmap_view(base, Some(id)).ok();
        return Err((NtStatus::NO_MEMORY, removed));
    }
    Ok((base, id))
}

/// What an image view needs from its section (D445).
#[derive(Clone, Debug)]
pub struct ImageViewPlan {
    /// Each page's `PAGE_*` protection.
    pub pages: Vec<u32>,
    pub preferred_base: u64,
    /// `IMAGE_FILE_RELOCS_STRIPPED`: no other base will do.
    pub relocs_stripped: bool,
    pub machine: u16,
    /// `MEM_DIFFERENT_IMAGE_BASE_OK` was passed (D981).
    pub different_base_ok: bool,
}

/// Map a view of an image section (D445): at the requested base, else at
/// the image's preferred base when it is free, else, unless its
/// relocations are stripped, wherever there is room. The memory manager
/// applies no relocations; a view elsewhere succeeds with
/// `STATUS_IMAGE_NOT_AT_BASE` ("local fixes must be performed"), or with
/// `STATUS_IMAGE_AT_DIFFERENT_BASE` when it was asked with
/// `MEM_DIFFERENT_IMAGE_BASE_OK` (D981), and an image of another machine
/// with `STATUS_IMAGE_MACHINE_TYPE_MISMATCH`
/// (`nt_layer::sections::image_view_status`). A 32-bit process's views lie
/// below its limit (D1143).
/// Returns the base, the view's id and the success status.
pub fn map_image_view<H: Host>(
    vm: &mut Vm<H>,
    plan: &ViewPlan,
    image: &ImageViewPlan,
    source: H::Source,
) -> Result<(u64, u64, NtStatus), MapFailure<H::Source>> {
    let pages = image
        .pages
        .iter()
        .map(|&p| Protect::from_win32(p))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| (protect_status(e), None))?;
    let preferred = image.preferred_base;
    // In 32-bit code an x64 image's base is usually past the address space.
    let end = vm.limit32().unwrap_or(u64::MAX);
    let in_limit = |b: u64| b.checked_add(plan.size - 1).is_some_and(|e| e < end && plan.limit.is_none_or(|l| e <= l));
    let try_preferred = plan.base.is_none() && in_limit(preferred);
    // A stripped image goes nowhere but its base (choice, D445).
    if image.relocs_stripped && (plan.base.is_some_and(|b| b != preferred) || plan.base.is_none() && !try_preferred) {
        return Err((NtStatus::CONFLICTING_ADDRESSES, None));
    }
    let placed =
        vm.map_image_view(plan.base, try_preferred.then_some(preferred), !image.relocs_stripped, &pages, source);
    let (base, id) = placed.map_err(|e| {
        let status = match e {
            VmError::Conflict { .. } => NtStatus::CONFLICTING_ADDRESSES,
            VmError::AccessDenied { .. } => NtStatus::ACCESS_DENIED,
            VmError::InvalidParameter | VmError::OutOfRange { .. } if plan.base.is_some() => {
                NtStatus::INVALID_PARAMETER
            }
            // A stripped image whose base is unusable cannot go elsewhere.
            VmError::InvalidParameter | VmError::OutOfRange { .. } => NtStatus::CONFLICTING_ADDRESSES,
            _ => NtStatus::NO_MEMORY,
        };
        (status, None)
    })?;
    if !in_limit(base) {
        let removed = vm.unmap_view(base, Some(id)).ok();
        return Err((NtStatus::NO_MEMORY, removed));
    }
    // An i386 image is a 32-bit process's own kind, an x64 one is not.
    let own = if vm.limit32().is_some() { pe::MACHINE_I386 } else { pe::MACHINE_AMD64 };
    let status = nt_layer::sections::image_view_status(image.machine, own, base, preferred, image.different_base_ok);
    Ok((base, id, status))
}

/// `NtUnmapViewOfSection`: any address inside a view unmaps all of it,
/// image views (D445) included; a module the loader mapped is not a view.
/// Returns the removed view, for the caller to drop after releasing the
/// lock. A failed host unmap keeps the region (`STATUS_NO_MEMORY`).
pub fn unmap_view<H: Host>(vm: &mut Vm<H>, process: Handle, base: u64) -> Result<View<H::Source>, NtStatus> {
    current(process)?;
    match vm.region_at(base) {
        // Mapped device memory (D1167) is no section's view.
        Some((rb, _, MemType::Mapped)) if vm.view_at(rb).is_none() => Err(NtStatus::NOT_MAPPED_VIEW),
        Some((rb, _, MemType::Mapped)) => vm.unmap_view(rb, None).map_err(|_| NtStatus::NO_MEMORY),
        Some((rb, _, MemType::Image)) if vm.view_at(rb).is_some() => {
            vm.unmap_view(rb, None).map_err(|_| NtStatus::NO_MEMORY)
        }
        Some((_, _, MemType::Image)) => Err(NtStatus::NOT_SUPPORTED),
        _ => Err(NtStatus::NOT_MAPPED_VIEW),
    }
}

/// What `NtFlushVirtualMemory` reports and writes back.
#[derive(Debug)]
pub struct Flush<S> {
    pub status: NtStatus,
    pub base: u64,
    pub size: u64,
    /// The file range to write, for a shared file view: the source, the
    /// offset and the length.
    pub sync: Option<(S, u64, u64)>,
}

/// D173: the base rounded down, size preserved; zero means the rest of
/// one view. A boundary failure still publishes the rounded base.
pub fn flush_plan<H: Host>(vm: &Vm<H>, process: Handle, base: u64, size: u64) -> Result<Flush<H::Source>, NtStatus> {
    current(process)?;
    if base != 0 && !(GUEST_START..GUEST_END).contains(&base) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let start = base & !(PAGE_SIZE - 1);
    let failure = |status| Flush { status, base: start, size, sync: None };
    let Some((rb, rs, kind)) = vm.region_at(start) else {
        return Ok(failure(NtStatus::NOT_MAPPED_VIEW));
    };
    if kind == MemType::Private {
        return if size > GUEST_END {
            Err(NtStatus::INVALID_PARAMETER)
        } else {
            Ok(failure(NtStatus::NOT_MAPPED_VIEW))
        };
    }
    if kind == MemType::Image {
        return Ok(failure(NtStatus::NOT_MAPPED_DATA));
    }
    let region_end = rb + rs;
    let end = match size {
        0 => region_end,
        n => match base.checked_add(n).and_then(|e| e.checked_next_multiple_of(PAGE_SIZE)) {
            Some(end) if end <= region_end => end,
            _ => return Ok(failure(NtStatus::NOT_MAPPED_VIEW)),
        },
    };
    let (_, _, v) = vm.view_at(start).expect("a mapped region is a view");
    if H::source_is_anonymous(&v.source) {
        return Ok(failure(NtStatus::NOT_MAPPED_DATA));
    }
    let sync = v.shared.then(|| (v.source.clone(), v.offset + (start - rb), end - start));
    Ok(Flush { status: NtStatus::SUCCESS, base: start, size, sync })
}

fn query<H: Host>(
    vm: &Vm<H>,
    address: u64,
    class: u32,
    buffer: u64,
    length: u64,
) -> Result<MemoryBasicInformation, NtStatus> {
    match class {
        MEMORY_BASIC_INFORMATION => {}
        c if c < MAX_MEMORY_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    }
    if length < size_of::<MemoryBasicInformation>() as u64 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    if address >= GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let page = address & !(PAGE_SIZE - 1);
    let (base, alloc_base, alloc_prot, region, state, prot, kind) = if address < GUEST_START {
        // Below the guest range: free and inaccessible, as the first
        // 64 KiB on Windows.
        (page, 0, 0, GUEST_START - page, MEM_FREE, PAGE_NOACCESS, 0)
    } else {
        let q = vm.query(address).map_err(protect_status)?;
        let (state, prot) = match q.state {
            State::Free => (MEM_FREE, PAGE_NOACCESS),
            State::Reserved => (MEM_RESERVE, 0),
            State::Committed(p) => (MEM_COMMIT, p.to_win32()),
        };
        (
            q.base,
            q.allocation_base,
            q.allocation_protect,
            q.region_size,
            state,
            prot,
            q.kind.map_or(0, MemType::to_win32),
        )
    };
    // `PartitionId` and the holes stay zero, as the zeroed answer had them.
    Ok(MemoryBasicInformation {
        base_address: base,
        allocation_base: alloc_base,
        allocation_protect: alloc_prot,
        region_size: region,
        state,
        protect: prot,
        type_: kind,
        ..Default::default()
    })
}

/// `NtQueryVirtualMemory(MemoryRegionInformation)` (D997): the whole
/// allocation holding `address`, as bytes, and how many were written. The
/// 32 bytes of Learn's `WIN32_MEMORY_REGION_INFORMATION` are written for a
/// buffer of 32 to 47 bytes, all 48 of `MEMORY_REGION_INFORMATION` for a
/// larger one; less than 32 is `STATUS_INFO_LENGTH_MISMATCH`. An address in
/// no allocation is `STATUS_INVALID_ADDRESS`. (Inferred, not observed.)
fn region_information<H: Host>(vm: &Vm<H>, address: u64, buffer: u64, length: u64) -> Result<(Vec<u8>, u64), NtStatus> {
    const SHORT: u64 = 32;
    if length < SHORT {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    if address >= GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let r = vm.region_info(address).ok_or(NtStatus::INVALID_ADDRESS)?;
    let region_type = match (r.kind, r.pagefile_view) {
        (MemType::Private, _) => REGION_PRIVATE,
        (MemType::Image, _) => REGION_MAPPED_IMAGE,
        (MemType::Mapped, Some(true)) => REGION_MAPPED_PAGE_FILE,
        (MemType::Mapped, _) => REGION_MAPPED_DATA_FILE,
    };
    let info = MemoryRegionInformation {
        allocation_base: r.base,
        allocation_protect: r.allocation_protect,
        region_type,
        region_size: r.size,
        commit_size: r.committed,
        ..Default::default()
    };
    let mut data = guest_mem::to_bytes(&info);
    let written = if length < data.len() as u64 { SHORT } else { data.len() as u64 };
    data.truncate(written as usize);
    Ok((data, written))
}

#[cfg(test)]
mod tests;
