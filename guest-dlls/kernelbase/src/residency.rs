//! Writing to code pages, locking, and advice about pages (M11,
//! D1111): `WriteProcessMemory`, `DiscardVirtualMemory`,
//! `OfferVirtualMemory`, `ReclaimVirtualMemory` and
//! `PrefetchVirtualMemory`. The page work is the runtime's
//! (`crates/runtime/src/vm/residency.rs`).

use guest_common::ptr::{self, addr_of};
use nt_types::abi::MemoryBasicInformation;
use nt_types::memory::{
    MEM_COMMIT, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_READONLY,
};
use nt_types::procinfo::{VM_PREFETCH_INFORMATION, advise};
use nt_types::{NtStatus, RawCall, Sysno};
use nt_types::{Ptr, SPtr};

use crate::base::{self, CURRENT_PROCESS, bool_of, err, fail};
use crate::imports;

/// `PROCESS_VM_OPERATION | PROCESS_VM_WRITE` (Learn).
const WRITE_ACCESS: u32 = 0x8 | 0x20;

/// The committed region at `at` of process `h`: its end and its `PAGE_*` protection; `None`
/// if nothing is committed there. An address past the user's is
/// `STATUS_INVALID_PARAMETER`.
fn region(h: u64, at: u64) -> Result<Option<(u64, u32)>, NtStatus> {
    if cfg!(target_pointer_width = "32") && at > 0xFFFE_FFFF {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut m = MemoryBasicInformation::default();
    let size = size_of::<MemoryBasicInformation>() as u64;
    match NtStatus(imports::NtQueryVirtualMemory(h, at, 0, addr_of(&mut m), size, 0)) {
        NtStatus::SUCCESS if m.state != MEM_COMMIT => Ok(None),
        NtStatus::SUCCESS => Ok(Some((nt_types::wide(m.base_address) + nt_types::wide(m.region_size), m.protect))),
        s => Err(s),
    }
}

/// `BOOL WriteProcessMemory(HANDLE hProcess, LPVOID lpBaseAddress, LPCVOID
/// lpBuffer, SIZE_T nSize, SIZE_T *lpNumberOfBytesWritten)`: the
/// memory of the calling process or of one it debugs (D1326); any other
/// process's is `ERROR_NOT_SUPPORTED`, as `ReadProcessMemory`'s (D771, D988).
///
/// Learn: the handle needs `PROCESS_VM_WRITE` and `PROCESS_VM_OPERATION`,
/// and the whole range must be writable or the call fails. Observed (native
/// run 51620172278, `wpm-*`, D1156): the page the write starts in decides.
/// Read-only, inaccessible or with nothing committed, it is
/// `ERROR_NOACCESS`, the count left alone; executable without write access,
/// it is opened for the write and closed again, which debuggers and hooking
/// libraries rely on. Otherwise the write goes as far as the pages allow: up
/// to the first that is not writable, code pages included, with
/// `ERROR_PARTIAL_COPY` and the bytes counted. A write of nothing is looked at
/// the same way, an address past the user's is `ERROR_INVALID_PARAMETER`, and
/// the count is left alone whenever the first page already decides (native
/// run 52106714478, D1417). Inferred: the opening covers
/// the run of pages with the first one's protection. While code is open it
/// stays executable, for the threads running in it.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProcessMemory(h: SPtr, base: Ptr, buffer: Ptr, size: Ptr, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let base = nt_types::wide(base);
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    let written = nt_types::wide(written);
    let own = crate::psapi::own(h).is_ok();
    // The memory calls take a handle of another process only (D1326).
    let target = if own { CURRENT_PROCESS } else { h };
    let (next, code) = match region(target, base) {
        Ok(None | Some((_, PAGE_READONLY | PAGE_NOACCESS))) => return fail(err::NOACCESS),
        Ok(Some((next, protect))) => (next, matches!(protect, PAGE_EXECUTE | PAGE_EXECUTE_READ)),
        // A handle that cannot ask may still write.
        Err(NtStatus::ACCESS_DENIED) => (base, false),
        Err(s) => return bool_of(s.to_raw()),
    };
    if crate::psapi::granted(h) & WRITE_ACCESS != WRITE_ACCESS {
        return fail(err::ACCESS_DENIED);
    }
    let h = target;
    if written != 0 {
        ptr::write_ptr(written, 0);
    }
    if !code {
        return bool_of(imports::NtWriteVirtualMemory(h, base, buffer, size, written));
    }
    let mut old = 0u32;
    let open = |protect: u32, old: &mut u32| {
        let (mut from, mut len) = (base, size.min(next - base));
        let (from, len) = (addr_of(&mut from), addr_of(&mut len));
        imports::NtProtectVirtualMemory(h, from, len, protect, addr_of(old))
    };
    let s = open(PAGE_EXECUTE_READWRITE, &mut old);
    if s != 0 {
        return bool_of(s);
    }
    let s = imports::NtWriteVirtualMemory(h, base, buffer, size, written);
    let mut opened = 0u32;
    open(old, &mut opened);
    bool_of(s)
}

/// The private advice call: its status when it succeeds, else the error code
/// these three return.
fn advice(operation: u32, address: u64, size: u64) -> Result<NtStatus, u32> {
    let call = RawCall::new(Sysno::MinwineAdviseVirtualMemory, &[u64::from(operation), address, size]);
    let s = ptr::gate_call(&call);
    if s.is_success() { Ok(s) } else { Err(imports::RtlNtStatusToDosError(s.to_raw())) }
}

/// `DWORD DiscardVirtualMemory(PVOID VirtualAddress, SIZE_T Size)`: page
/// aligned, `PAGE_READWRITE` memory only, contents undefined afterwards and
/// unchanged on failure (Learn). Here private pages are given back and read
/// as zeros; the pages of a mapped view and write-watched ones keep what they
/// hold. The error is the return value, as for the next two. Observed
/// (native run 51620172278, D1156): the pages lose their lock, and unless
/// they all had one the last error of a success is `ERROR_NOT_LOCKED`.
#[unsafe(no_mangle)]
pub extern "system" fn DiscardVirtualMemory(address: Ptr, size: Ptr) -> u32 {
    let address = nt_types::wide(address);
    let size = nt_types::wide(size);
    match advice(advise::DISCARD, address, size) {
        Ok(s) => {
            if s != NtStatus::WAS_LOCKED {
                base::set_error(err::NOT_LOCKED);
            }
            err::SUCCESS
        }
        Err(e) => e,
    }
}

/// `DWORD OfferVirtualMemory(PVOID VirtualAddress, SIZE_T Size,
/// OFFER_PRIORITY Priority)`: the pages become the host's first choice to
/// swap out, whatever the priority (`VmOfferPriorityVeryLow` to `Normal`, 1
/// to 4), and are unlocked (Learn). They are never thrown away, so
/// [`ReclaimVirtualMemory`] always finds them; until then they are
/// `PAGE_NOACCESS`. Only `PAGE_READWRITE` pages can be offered, once;
/// anything else is `ERROR_INVALID_PARAMETER` (observed, D1156).
#[unsafe(no_mangle)]
pub extern "system" fn OfferVirtualMemory(address: Ptr, size: Ptr, priority: u32) -> u32 {
    let address = nt_types::wide(address);
    let size = nt_types::wide(size);
    if !(1..=4).contains(&priority) {
        return err::INVALID_PARAMETER;
    }
    advice(advise::OFFER, address, size).err().unwrap_or(err::SUCCESS)
}

/// `DWORD ReclaimVirtualMemory(PVOID VirtualAddress, SIZE_T Size)`:
/// `ERROR_SUCCESS`, the contents intact (Learn); never `ERROR_BUSY`, which
/// is for discarded ones. Pages that are not offered are
/// `ERROR_INVALID_PARAMETER` (observed, D1156).
#[unsafe(no_mangle)]
pub extern "system" fn ReclaimVirtualMemory(address: Ptr, size: Ptr) -> u32 {
    let address = nt_types::wide(address);
    let size = nt_types::wide(size);
    advice(advise::RECLAIM, address, size).err().unwrap_or(err::SUCCESS)
}

/// `BOOL PrefetchVirtualMemory(HANDLE hProcess, ULONG_PTR NumberOfEntries,
/// PWIN32_MEMORY_RANGE_ENTRY VirtualAddresses, ULONG Flags)`: the host reads
/// the ranges in; "a strong hint" (Learn). `Flags` is reserved: another
/// value than 0 changes nothing (observed for 1, D1156).
#[unsafe(no_mangle)]
pub extern "system" fn PrefetchVirtualMemory(h: SPtr, count: Ptr, ranges: Ptr, _flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let count = nt_types::wide(count);
    let ranges = nt_types::wide(ranges);
    let mut v = 0u32;
    let (class, info) = (VM_PREFETCH_INFORMATION, addr_of(&mut v));
    bool_of(imports::NtSetInformationVirtualMemory(h, class, count, ranges, info, 4))
}

/// `BOOL VirtualLock(LPVOID lpAddress, SIZE_T dwSize)` and `VirtualUnlock`:
/// `NtLockVirtualMemory` or `NtUnlockVirtualMemory` with `MAP_PROCESS`.
pub(crate) fn lock(lock: bool, address: u64, size: u64) -> u32 {
    let (mut base, mut len) = (address, size);
    let (base, len) = (addr_of(&mut base), addr_of(&mut len));
    let map = nt_types::procinfo::MAP_PROCESS;
    if size == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    // STATUS_WAS_LOCKED is a success: there is no lock count (Learn).
    bool_of(if lock {
        imports::NtLockVirtualMemory(CURRENT_PROCESS, base, len, map)
    } else {
        imports::NtUnlockVirtualMemory(CURRENT_PROCESS, base, len, map)
    })
}
