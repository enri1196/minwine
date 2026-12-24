//! Writing to code pages, locking, and advice about pages (M11,
//! D1111): `WriteProcessMemory`, `DiscardVirtualMemory`,
//! `OfferVirtualMemory`, `ReclaimVirtualMemory` and
//! `PrefetchVirtualMemory`. The page work is the runtime's
//! (`crates/runtime/src/vm/residency.rs`).

use guest_common::ptr::{self, addr_of, write_ptr};
use nt_types::abi::MemoryBasicInformation;
use nt_types::memory::{
    MEM_COMMIT, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD,
    PAGE_READWRITE, PAGE_WRITECOPY,
};
use nt_types::procinfo::{VM_PREFETCH_INFORMATION, advise};
use nt_types::{Ptr, SPtr};
use nt_types::{RawCall, Sysno};

use crate::base::{CURRENT_PROCESS, bool_of, err, fail};
use crate::imports;

/// `ERROR_INVALID_ADDRESS`.
const INVALID_ADDRESS: u32 = 487;
/// `PROCESS_VM_OPERATION | PROCESS_VM_WRITE` (Learn).
const WRITE_ACCESS: u32 = 0x8 | 0x20;

/// What a region's protection means for `WriteProcessMemory`: writable as it
/// is, code to be opened for the write, or neither.
enum Region {
    Writable,
    Code,
    Closed,
}

/// The committed region at `at`: its end and kind; `None` if nothing is
/// committed there.
fn region(at: u64) -> Option<(u64, Region)> {
    let mut m = MemoryBasicInformation::default();
    let size = size_of::<MemoryBasicInformation>() as u64;
    if imports::NtQueryVirtualMemory(CURRENT_PROCESS, at, 0, addr_of(&mut m), size, 0) != 0 || m.state != MEM_COMMIT {
        return None;
    }
    let kind = match m.protect & 0xFF {
        _ if m.protect & PAGE_GUARD != 0 => Region::Closed,
        PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY => Region::Writable,
        PAGE_EXECUTE | PAGE_EXECUTE_READ => Region::Code,
        _ => Region::Closed,
    };
    Some((nt_types::wide(m.base_address) + nt_types::wide(m.region_size), kind))
}

/// `BOOL WriteProcessMemory(HANDLE hProcess, LPVOID lpBaseAddress, LPCVOID
/// lpBuffer, SIZE_T nSize, SIZE_T *lpNumberOfBytesWritten)`: the calling
/// process's memory only; another process's is `ERROR_NOT_SUPPORTED`, as
/// `ReadProcessMemory`'s (D771, D988).
///
/// Learn: the handle needs `PROCESS_VM_WRITE` and `PROCESS_VM_OPERATION`,
/// and the whole range must be writable or the call fails. Observed
/// (docs/m9-evidence/task52-r3-windows, `kio-wpm-readonly`): a read-only
/// page is `ERROR_NOACCESS`, with 0 bytes written and its protection kept.
/// Inferred: code pages without write access are opened for the write and
/// closed again, which debuggers and hooking libraries rely on; an
/// inaccessible page is `ERROR_NOACCESS` too and one with nothing committed
/// `ERROR_INVALID_ADDRESS`; nothing is written when any page fails. While
/// code is open it stays executable, for the threads running in it.
#[unsafe(no_mangle)]
pub extern "system" fn WriteProcessMemory(h: SPtr, base: Ptr, buffer: Ptr, size: Ptr, written: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let base = nt_types::wide(base);
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    let written = nt_types::wide(written);
    if written != 0 {
        write_ptr(written, 0);
    }
    if let Err(e) = crate::psapi::own(h) {
        return fail(e);
    }
    if crate::psapi::granted(h) & WRITE_ACCESS != WRITE_ACCESS {
        return fail(err::ACCESS_DENIED);
    }
    let Some(end) = base.checked_add(size) else { return fail(INVALID_ADDRESS) };
    let (mut at, mut code) = (base, false);
    while at < end {
        match region(at) {
            None => return fail(INVALID_ADDRESS),
            Some((_, Region::Closed)) => return fail(err::NOACCESS),
            Some((next, kind)) => {
                code |= matches!(kind, Region::Code);
                at = next;
            }
        }
    }
    if !code {
        return bool_of(imports::NtWriteVirtualMemory(h, base, buffer, size, written));
    }
    let mut at = base;
    let mut status = 0;
    let mut total = 0u64;
    while at < end && status == 0 {
        let Some((next, kind)) = region(at) else { return fail(INVALID_ADDRESS) };
        let n = next.min(end) - at;
        let (mut from, mut len, mut old) = (at, n, 0u32);
        let open = matches!(kind, Region::Code);
        if open {
            status = imports::NtProtectVirtualMemory(
                CURRENT_PROCESS,
                addr_of(&mut from),
                addr_of(&mut len),
                PAGE_EXECUTE_READWRITE,
                addr_of(&mut old),
            );
            if status != 0 {
                break;
            }
        }
        let mut done = 0u64;
        status = imports::NtWriteVirtualMemory(h, at, buffer + (at - base), n, addr_of(&mut done));
        total += done;
        if open {
            let mut opened = 0u32;
            let (from, len, opened) = (addr_of(&mut from), addr_of(&mut len), addr_of(&mut opened));
            imports::NtProtectVirtualMemory(CURRENT_PROCESS, from, len, old, opened);
        }
        at = next;
    }
    if written != 0 {
        write_ptr(written, total);
    }
    bool_of(status)
}

/// The private advice call's status as the error code these three return.
fn advice(operation: u32, address: u64, size: u64) -> u32 {
    let call = RawCall::new(Sysno::MinwineAdviseVirtualMemory, &[u64::from(operation), address, size]);
    let s = ptr::gate_call(&call);
    if s.is_success() { err::SUCCESS } else { imports::RtlNtStatusToDosError(s.to_raw()) }
}

/// `DWORD DiscardVirtualMemory(PVOID VirtualAddress, SIZE_T Size)`: page
/// aligned, `PAGE_READWRITE` memory only, contents undefined afterwards and
/// unchanged on failure (Learn). Here private pages are given back and read
/// as zeros; the pages of a mapped view, locked or write-watched ones keep
/// what they hold. The error is the return value, as for the next two.
#[unsafe(no_mangle)]
pub extern "system" fn DiscardVirtualMemory(address: Ptr, size: Ptr) -> u32 {
    let address = nt_types::wide(address);
    let size = nt_types::wide(size);
    advice(advise::DISCARD, address, size)
}

/// `DWORD OfferVirtualMemory(PVOID VirtualAddress, SIZE_T Size,
/// OFFER_PRIORITY Priority)`: the pages become the host's first choice to
/// swap out, whatever the priority (`VmOfferPriorityVeryLow` to `Normal`, 1
/// to 4; another is `ERROR_INVALID_PARAMETER`, inferred), and are unlocked
/// (Learn). They are never thrown away, so [`ReclaimVirtualMemory`] always
/// finds them, and they stay accessible, which a program that follows Learn
/// ("should not be accessed") does not see.
#[unsafe(no_mangle)]
pub extern "system" fn OfferVirtualMemory(address: Ptr, size: Ptr, priority: u32) -> u32 {
    let address = nt_types::wide(address);
    let size = nt_types::wide(size);
    if !(1..=4).contains(&priority) {
        return err::INVALID_PARAMETER;
    }
    advice(advise::OFFER, address, size)
}

/// `DWORD ReclaimVirtualMemory(PVOID VirtualAddress, SIZE_T Size)`:
/// `ERROR_SUCCESS`, the contents intact (Learn); never `ERROR_BUSY`, which
/// is for discarded ones.
#[unsafe(no_mangle)]
pub extern "system" fn ReclaimVirtualMemory(address: Ptr, size: Ptr) -> u32 {
    let address = nt_types::wide(address);
    let size = nt_types::wide(size);
    advice(advise::RECLAIM, address, size)
}

/// `BOOL PrefetchVirtualMemory(HANDLE hProcess, ULONG_PTR NumberOfEntries,
/// PWIN32_MEMORY_RANGE_ENTRY VirtualAddresses, ULONG Flags)`: the host reads
/// the ranges in; "a strong hint" (Learn). `Flags` is reserved, 0.
#[unsafe(no_mangle)]
pub extern "system" fn PrefetchVirtualMemory(h: SPtr, count: Ptr, ranges: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let count = nt_types::wide(count);
    let ranges = nt_types::wide(ranges);
    let mut v = flags;
    if v != 0 {
        return fail(err::INVALID_PARAMETER);
    }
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
