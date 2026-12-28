//! Writing to code pages, locking, and advice about pages (M11,
//! D1111): `WriteProcessMemory`, `DiscardVirtualMemory`,
//! `OfferVirtualMemory`, `ReclaimVirtualMemory` and
//! `PrefetchVirtualMemory`. The page work is the runtime's
//! (`crates/runtime/src/vm/residency.rs`).

use nt_types::abi::MemoryBasicInformation;
use nt_types::memory::{
    MEM_COMMIT, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_READONLY,
};
use nt_types::procinfo::{MAP_PROCESS, VM_PREFETCH_INFORMATION, advise};
use nt_types::{NtStatus, RawCall, Sysno, wide};

use crate::answer::{N, NOACCESS, NOT_LOCKED, R, Win32, boolean, check, of_status, set_last};
use crate::handle::Handle;
use crate::nt::{CURRENT_PROCESS, MemoryRange, imports as ntdll};
use crate::process::of_this_process;
use crate::ptr::{self, GuestPtr};

/// `PROCESS_VM_OPERATION | PROCESS_VM_WRITE` (Learn).
const WRITE_ACCESS: u32 = 0x8 | 0x20;

/// A committed region: where it ends, and its `PAGE_*` protection.
struct Region {
    end: u64,
    protect: u32,
}

/// The committed region at `at` of `process`; `None` if nothing is committed
/// there. An address past the user's is `STATUS_INVALID_PARAMETER`.
fn region(process: Handle, at: GuestPtr<u8>) -> N<Option<Region>> {
    if cfg!(target_pointer_width = "32") && at.addr() > 0xFFFE_FFFF {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut m = MemoryBasicInformation::default();
    let (to, size) = (GuestPtr::of(&mut m).cast(), size_of::<MemoryBasicInformation>());
    match ntdll::NtQueryVirtualMemory(process, at, 0, to, size, GuestPtr::null()) {
        NtStatus::SUCCESS => {
            let region = Region { end: wide(m.base_address) + wide(m.region_size), protect: m.protect };
            Ok((m.state == MEM_COMMIT).then_some(region))
        }
        status => Err(status),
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
/// stays executable, for the threads running in it. A write that began in code
/// and could not go on past it is a success, with the bytes it wrote (native run
/// 52289337856, code before a read-only and before an inaccessible page).
#[unsafe(no_mangle)]
pub extern "system" fn WriteProcessMemory(
    process: Handle,
    base: GuestPtr<u8>,
    buffer: GuestPtr<u8>,
    size: usize,
    written: GuestPtr<usize>,
) -> u32 {
    boolean(write(process, base, buffer, size, written))
}

fn write(process: Handle, base: GuestPtr<u8>, buffer: GuestPtr<u8>, size: usize, written: GuestPtr<usize>) -> R<()> {
    // The memory calls take a handle of another process only (D1326).
    let target = if of_this_process(process).is_ok() { CURRENT_PROCESS } else { process };
    let code = match region(target, base) {
        Ok(None | Some(Region { protect: PAGE_READONLY | PAGE_NOACCESS, .. })) => return Err(NOACCESS),
        Ok(Some(region)) => matches!(region.protect, PAGE_EXECUTE | PAGE_EXECUTE_READ).then_some(region),
        // A handle that cannot ask may still write.
        Err(NtStatus::ACCESS_DENIED) => None,
        Err(status) => return Err(of_status(status)),
    };
    if crate::psapi::granted(process) & WRITE_ACCESS != WRITE_ACCESS {
        return Err(Win32::ACCESS_DENIED);
    }
    if !written.is_null() {
        written.write(0);
    }
    let Some(code) = code else {
        return check(ntdll::NtWriteVirtualMemory(target, base, buffer, size, written));
    };
    // The run of pages with the first one's protection, in the range.
    let protect = |new: u32| {
        let (mut from, mut length, mut old) = (base, size.min((code.end - base.addr()) as usize), 0);
        let (from, length) = (GuestPtr::of(&mut from), GuestPtr::of(&mut length));
        check(ntdll::NtProtectVirtualMemory(target, from, length, new, GuestPtr::of(&mut old))).map(|()| old)
    };
    protect(PAGE_EXECUTE_READWRITE)?;
    let mut done = 0;
    let status = ntdll::NtWriteVirtualMemory(target, base, buffer, size, GuestPtr::of(&mut done));
    // What was seen before the first call: another thread's write may have the page
    // open, and its protection would stay. That it fails cannot be helped.
    let _ = protect(code.protect);
    if !written.is_null() {
        written.write(done);
    }
    if status == NtStatus::PARTIAL_COPY && done != 0 { Ok(()) } else { check(status) }
}

/// The private advice call: its status when it succeeds, else the error that
/// these three return.
fn advice(operation: u32, address: GuestPtr<u8>, size: usize) -> R<NtStatus> {
    let call = RawCall::new(Sysno::MinwineAdviseVirtualMemory, &[operation.into(), address.addr(), size as u64]);
    let status = ptr::gate_call(&call);
    check(status).map(|()| status)
}

/// The error of `advice`, which is the return value.
fn code(advice: R<NtStatus>) -> Win32 {
    advice.err().unwrap_or(Win32::SUCCESS)
}

/// `DWORD DiscardVirtualMemory(PVOID VirtualAddress, SIZE_T Size)`: page
/// aligned, `PAGE_READWRITE` memory only, contents undefined afterwards and
/// unchanged on failure (Learn). Here private pages are given back and read
/// as zeros; the pages of a mapped view and write-watched ones keep what they
/// hold. The error is the return value, as for the next two. Observed
/// (native run 51620172278, D1156): the pages lose their lock, and unless
/// they all had one the last error of a success is `ERROR_NOT_LOCKED`.
#[unsafe(no_mangle)]
pub extern "system" fn DiscardVirtualMemory(address: GuestPtr<u8>, size: usize) -> Win32 {
    let done = advice(advise::DISCARD, address, size);
    if done.is_ok_and(|status| status != NtStatus::WAS_LOCKED) {
        set_last(NOT_LOCKED);
    }
    code(done)
}

/// `DWORD OfferVirtualMemory(PVOID VirtualAddress, SIZE_T Size,
/// OFFER_PRIORITY Priority)`: the pages become the host's first choice to
/// swap out, whatever the priority (`VmOfferPriorityVeryLow` to `Normal`, 1
/// to 4), and are unlocked (Learn). They are never thrown away, so
/// [`ReclaimVirtualMemory`] always finds them; until then they are
/// `PAGE_NOACCESS`. Only `PAGE_READWRITE` pages can be offered, once;
/// anything else is `ERROR_INVALID_PARAMETER` (observed, D1156).
#[unsafe(no_mangle)]
pub extern "system" fn OfferVirtualMemory(address: GuestPtr<u8>, size: usize, priority: u32) -> Win32 {
    if !(1..=4).contains(&priority) {
        return Win32::INVALID_PARAMETER;
    }
    code(advice(advise::OFFER, address, size))
}

/// `DWORD ReclaimVirtualMemory(PVOID VirtualAddress, SIZE_T Size)`:
/// `ERROR_SUCCESS`, the contents intact (Learn); never `ERROR_BUSY`, which
/// is for discarded ones. Pages that are not offered are
/// `ERROR_INVALID_PARAMETER` (observed, D1156).
#[unsafe(no_mangle)]
pub extern "system" fn ReclaimVirtualMemory(address: GuestPtr<u8>, size: usize) -> Win32 {
    code(advice(advise::RECLAIM, address, size))
}

/// `BOOL PrefetchVirtualMemory(HANDLE hProcess, ULONG_PTR NumberOfEntries,
/// PWIN32_MEMORY_RANGE_ENTRY VirtualAddresses, ULONG Flags)`: the host reads
/// the ranges in; "a strong hint" (Learn). `Flags` is reserved: another
/// value than 0 changes nothing (observed for 1, D1156).
#[unsafe(no_mangle)]
pub extern "system" fn PrefetchVirtualMemory(
    process: Handle,
    count: usize,
    ranges: GuestPtr<MemoryRange>,
    _flags: u32,
) -> u32 {
    let mut flags = 0u32;
    let info = GuestPtr::of(&mut flags);
    boolean(check(ntdll::NtSetInformationVirtualMemory(process, VM_PREFETCH_INFORMATION, count, ranges, info, 4)))
}

/// `BOOL VirtualLock(LPVOID lpAddress, SIZE_T dwSize)` and `VirtualUnlock`:
/// `NtLockVirtualMemory` or `NtUnlockVirtualMemory` with `MAP_PROCESS`.
pub(crate) fn lock(lock: bool, address: GuestPtr<u8>, size: usize) -> R<()> {
    if size == 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let (mut address, mut size) = (address, size);
    let (at, size) = (GuestPtr::of(&mut address), GuestPtr::of(&mut size));
    // STATUS_WAS_LOCKED is a success: there is no lock count (Learn).
    check(if lock {
        ntdll::NtLockVirtualMemory(CURRENT_PROCESS, at, size, MAP_PROCESS)
    } else {
        ntdll::NtUnlockVirtualMemory(CURRENT_PROCESS, at, size, MAP_PROCESS)
    })
}
