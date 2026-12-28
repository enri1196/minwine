//! Memory: `Virtual*` over the virtual-memory calls, `Heap*` over the Rtl
//! heaps (`HeapAlloc`, `HeapReAlloc` and `HeapSize` are forwarders to
//! ntdll, as on Windows), the `Local*`/`Global*` compatibility functions,
//! `GlobalMemoryStatus(Ex)` and the `IsBad*Ptr` checks.
//!
//! `LMEM_MOVEABLE` memory is not moved: its handle is its address, which
//! `LocalLock` returns; a prefix keeps its lock count.

use core::mem::size_of;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{
    EventBasicInformation, KuserSharedData, MemoryBasicInformation, MemoryStatus, MemoryStatusEx, ProcessHeapEntry,
    RtlHeapWalkEntry, SystemBasicInformation,
};
use nt_types::memory::{
    MEM_COMMIT, MEM_RELEASE, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY,
    PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
};

use crate::base::{self, FALSE, TRUE, bool_of, err, fail};
use crate::imports;
use nt_types::{Ptr, SPtr};

/// `LPVOID VirtualAllocEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize,
/// DWORD flAllocationType, DWORD flProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAllocEx(process: SPtr, addr: Ptr, size: Ptr, kind: u32, protect: u32) -> u64 {
    let process = nt_types::wide_s(process);
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    let (mut base, mut sz) = (addr, size);
    let s = imports::NtAllocateVirtualMemory(process, addr_of(&mut base), 0, addr_of(&mut sz), kind, protect);
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    base
}

/// `LPVOID VirtualAlloc(LPVOID lpAddress, SIZE_T dwSize, DWORD flAllocationType, DWORD flProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAlloc(addr: Ptr, size: Ptr, kind: u32, protect: u32) -> u64 {
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    VirtualAllocEx(
        nt_types::narrow(base::CURRENT_PROCESS),
        nt_types::narrow(addr),
        nt_types::narrow(size),
        kind,
        protect,
    )
}

/// `LPVOID VirtualAllocExNuma(..., DWORD nndPreferred)`: one node.
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAllocExNuma(
    process: SPtr,
    addr: Ptr,
    size: Ptr,
    kind: u32,
    protect: u32,
    _node: u32,
) -> u64 {
    let process = nt_types::wide_s(process);
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    VirtualAllocEx(nt_types::narrow(process), nt_types::narrow(addr), nt_types::narrow(size), kind, protect)
}

/// `PVOID VirtualAlloc2(HANDLE Process, PVOID BaseAddress, SIZE_T Size,
/// ULONG AllocationType, ULONG PageProtection, MEM_EXTENDED_PARAMETER
/// *ExtendedParameters, ULONG ParameterCount)` (D838):
/// `NtAllocateVirtualMemoryEx`; a NULL process is the current one (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAlloc2(
    process: SPtr,
    addr: Ptr,
    size: Ptr,
    kind: u32,
    protect: u32,
    parameters: Ptr,
    count: u32,
) -> u64 {
    let process = nt_types::wide_s(process);
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    let parameters = nt_types::wide(parameters);
    let process = if process == 0 { base::CURRENT_PROCESS } else { process };
    let (mut at, mut sz) = (addr, size);
    let s = imports::NtAllocateVirtualMemoryEx(
        process,
        addr_of(&mut at),
        addr_of(&mut sz),
        kind,
        protect,
        parameters,
        count,
    );
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    at
}

/// `PVOID VirtualAlloc2FromApp(HANDLE Process, PVOID BaseAddress, SIZE_T
/// Size, ULONG AllocationType, ULONG PageProtection, MEM_EXTENDED_PARAMETER
/// *ExtendedParameters, ULONG ParameterCount)` (D838): `VirtualAlloc2`
/// without executable protections, which are `ERROR_INVALID_PARAMETER`
/// (Learn; native run 48995863837).
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAlloc2FromApp(
    process: SPtr,
    addr: Ptr,
    size: Ptr,
    kind: u32,
    protect: u32,
    parameters: Ptr,
    count: u32,
) -> u64 {
    let process = nt_types::wide_s(process);
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    let parameters = nt_types::wide(parameters);
    const EXECUTE: u32 = nt_types::memory::PAGE_EXECUTE
        | nt_types::memory::PAGE_EXECUTE_READ
        | nt_types::memory::PAGE_EXECUTE_READWRITE
        | nt_types::memory::PAGE_EXECUTE_WRITECOPY;
    if protect & EXECUTE != 0 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    VirtualAlloc2(
        nt_types::narrow(process),
        nt_types::narrow(addr),
        nt_types::narrow(size),
        kind,
        protect,
        nt_types::narrow(parameters),
        count,
    )
}

/// `BOOL VirtualFreeEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize, DWORD dwFreeType)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualFreeEx(process: SPtr, addr: Ptr, size: Ptr, kind: u32) -> u32 {
    let process = nt_types::wide_s(process);
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    if kind & MEM_RELEASE != 0 && size != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let (mut base, mut sz) = (addr, size);
    bool_of(imports::NtFreeVirtualMemory(process, addr_of(&mut base), addr_of(&mut sz), kind))
}

/// `BOOL VirtualFree(LPVOID lpAddress, SIZE_T dwSize, DWORD dwFreeType)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualFree(addr: Ptr, size: Ptr, kind: u32) -> u32 {
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    VirtualFreeEx(nt_types::narrow(base::CURRENT_PROCESS), nt_types::narrow(addr), nt_types::narrow(size), kind)
}

/// A fiber's stack (fiber.rs, D795): `reserve` bytes reserved, and all
/// but the lowest page committed read-write, as a thread's stack is. The
/// reservation's base, or 0 with the error set.
pub(crate) fn alloc_stack(reserve: u64) -> u64 {
    let stack = VirtualAlloc(0, nt_types::narrow(reserve), nt_types::memory::MEM_RESERVE, PAGE_READWRITE);
    if stack == 0 {
        return 0;
    }
    let page = nt_types::layout::PAGE_SIZE;
    if VirtualAlloc(nt_types::narrow(stack + page), nt_types::narrow(reserve - page), MEM_COMMIT, PAGE_READWRITE) == 0 {
        let e = ptr::last_error();
        VirtualFree(nt_types::narrow(stack), 0, MEM_RELEASE);
        base::set_error(e);
        return 0;
    }
    stack
}

/// Release a stack [`alloc_stack`] made.
pub(crate) fn free_stack(stack: u64) {
    VirtualFree(nt_types::narrow(stack), 0, MEM_RELEASE);
}

/// `BOOL VirtualProtectEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize,
/// DWORD flNewProtect, PDWORD lpflOldProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualProtectEx(process: SPtr, addr: Ptr, size: Ptr, new: u32, old: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    let old = nt_types::wide(old);
    if old == 0 {
        return fail(err::NOACCESS);
    }
    let (mut base, mut sz) = (addr, size);
    bool_of(imports::NtProtectVirtualMemory(process, addr_of(&mut base), addr_of(&mut sz), new, old))
}

/// `BOOL VirtualProtect(LPVOID lpAddress, SIZE_T dwSize, DWORD flNewProtect, PDWORD lpflOldProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualProtect(addr: Ptr, size: Ptr, new: u32, old: Ptr) -> u32 {
    let addr = nt_types::wide(addr);
    let size = nt_types::wide(size);
    let old = nt_types::wide(old);
    VirtualProtectEx(
        nt_types::narrow(base::CURRENT_PROCESS),
        nt_types::narrow(addr),
        nt_types::narrow(size),
        new,
        nt_types::narrow(old),
    )
}

/// `UINT GetWriteWatch(DWORD dwFlags, PVOID lpBaseAddress, SIZE_T
/// dwRegionSize, PVOID *lpAddresses, ULONG_PTR *lpdwCount, LPDWORD
/// lpdwGranularity)` (D730): 0, or `(UINT)-1` with the last error from the
/// status (87 for the parameter statuses, 998 for an access violation; r1
/// `gw-*`).
#[unsafe(no_mangle)]
pub extern "system" fn GetWriteWatch(
    flags: u32,
    base: Ptr,
    size: Ptr,
    addresses: Ptr,
    count: Ptr,
    granularity: Ptr,
) -> u32 {
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    let addresses = nt_types::wide(addresses);
    let count = nt_types::wide(count);
    let granularity = nt_types::wide(granularity);
    let s = imports::NtGetWriteWatch(base::CURRENT_PROCESS, flags, base, size, addresses, count, granularity);
    if s != 0 {
        base::nt_error(s);
        return u32::MAX;
    }
    0
}

/// `UINT ResetWriteWatch(LPVOID lpBaseAddress, SIZE_T dwRegionSize)`
/// (D730): 0, or `(UINT)-1` with the last error (r1 `rw-*`).
#[unsafe(no_mangle)]
pub extern "system" fn ResetWriteWatch(base: Ptr, size: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    let s = imports::NtResetWriteWatch(base::CURRENT_PROCESS, base, size);
    if s != 0 {
        base::nt_error(s);
        return u32::MAX;
    }
    0
}

/// `SIZE_T VirtualQueryEx(HANDLE hProcess, LPCVOID lpAddress,
/// PMEMORY_BASIC_INFORMATION lpBuffer, SIZE_T dwLength)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualQueryEx(process: SPtr, addr: Ptr, info: Ptr, len: Ptr) -> u64 {
    let process = nt_types::wide_s(process);
    let addr = nt_types::wide(addr);
    let info = nt_types::wide(info);
    let len = nt_types::wide(len);
    let mut ret = 0u64;
    let s = imports::NtQueryVirtualMemory(process, addr, 0, info, len, addr_of(&mut ret));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    ret
}

/// `SIZE_T VirtualQuery(LPCVOID lpAddress, PMEMORY_BASIC_INFORMATION lpBuffer, SIZE_T dwLength)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualQuery(addr: Ptr, info: Ptr, len: Ptr) -> u64 {
    let addr = nt_types::wide(addr);
    let info = nt_types::wide(info);
    let len = nt_types::wide(len);
    VirtualQueryEx(
        nt_types::narrow(base::CURRENT_PROCESS),
        nt_types::narrow(addr),
        nt_types::narrow(info),
        nt_types::narrow(len),
    )
}

/// `BOOL VirtualLock(LPVOID lpAddress, SIZE_T dwSize)` (D1111): the pages
/// are locked in the host's memory (`mlock`). Learn: they must be committed
/// and accessible, and a process may lock its minimum working set less a
/// small overhead (`SetProcessWorkingSetSize`): past it
/// `ERROR_WORKING_SET_QUOTA`, which the host's own limit gives too
/// (`RLIMIT_MEMLOCK`). The other errors are inferred: `ERROR_NOACCESS` for
/// a page not committed or not accessible, `ERROR_INVALID_PARAMETER` for
/// size 0.
#[unsafe(no_mangle)]
pub extern "system" fn VirtualLock(addr: Ptr, size: Ptr) -> u32 {
    crate::residency::lock(true, nt_types::wide(addr), nt_types::wide(size))
}

/// `BOOL VirtualUnlock(LPVOID lpAddress, SIZE_T dwSize)` (D1111): one call
/// unlocks a page however often it was locked, and a range with a page that
/// is not locked is `ERROR_NOT_LOCKED` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn VirtualUnlock(addr: Ptr, size: Ptr) -> u32 {
    crate::residency::lock(false, nt_types::wide(addr), nt_types::wide(size))
}

// ------------------------------------------------------------ heaps

/// `HANDLE GetProcessHeap(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessHeap() -> u64 {
    base::process_heap()
}

/// `BOOL FreeEnvironmentStringsW(LPWCH penv)`: the process-heap block
/// `GetEnvironmentStringsW` made.
#[unsafe(no_mangle)]
pub extern "system" fn FreeEnvironmentStringsW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    HeapFree(nt_types::narrow(base::process_heap()), 0, nt_types::narrow(p))
}

/// `BOOL FreeEnvironmentStringsA(LPCH penv)`: as the W form.
#[unsafe(no_mangle)]
pub extern "system" fn FreeEnvironmentStringsA(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    HeapFree(nt_types::narrow(base::process_heap()), 0, nt_types::narrow(p))
}

/// `DWORD GetProcessHeaps(DWORD NumberOfHeaps, PHANDLE ProcessHeaps)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessHeaps(n: u32, heaps: Ptr) -> u32 {
    let heaps = nt_types::wide(heaps);
    imports::RtlGetProcessHeaps(n, heaps)
}

/// `HEAP_GROWABLE`, `HEAP_ZERO_MEMORY`, `HEAP_REALLOC_IN_PLACE_ONLY`.
const HEAP_GROWABLE: u32 = 0x2;
const HEAP_ZERO_MEMORY: u32 = 0x8;
const HEAP_REALLOC_IN_PLACE_ONLY: u32 = 0x10;

/// `HANDLE HeapCreate(DWORD flOptions, SIZE_T dwInitialSize, SIZE_T dwMaximumSize)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapCreate(flags: u32, initial: Ptr, max: Ptr) -> u64 {
    let initial = nt_types::wide(initial);
    let max = nt_types::wide(max);
    let flags = flags | if max == 0 { HEAP_GROWABLE } else { 0 };
    let h = imports::RtlCreateHeap(flags, 0, max, initial, 0, 0);
    if h == 0 {
        base::set_error(err::NOT_ENOUGH_MEMORY);
    }
    h
}

/// `BOOL HeapDestroy(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapDestroy(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    if imports::RtlDestroyHeap(h) == 0 { TRUE } else { fail(err::INVALID_HANDLE) }
}

/// `BOOL HeapFree(HANDLE hHeap, DWORD dwFlags, LPVOID lpMem)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapFree(h: SPtr, flags: u32, p: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let p = nt_types::wide(p);
    if imports::RtlFreeHeap(h, flags, p) != 0 { TRUE } else { fail(err::INVALID_PARAMETER) }
}

/// `BOOL HeapValidate(HANDLE hHeap, DWORD dwFlags, LPCVOID lpMem)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapValidate(h: SPtr, flags: u32, p: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let p = nt_types::wide(p);
    imports::RtlValidateHeap(h, flags, p) as u32
}

/// `SIZE_T HeapCompact(HANDLE hHeap, DWORD dwFlags)`: the size of the largest
/// committed free block; nothing is coalesced (D48). A success leaves the last
/// error (D1416). 0 is a heap without one, with `ERROR_SUCCESS`, or a failure
/// (Learn): then `h` is no heap, and the error says so (which error is
/// inferred: Windows raises an exception for NULL).
#[unsafe(no_mangle)]
pub extern "system" fn HeapCompact(h: SPtr, flags: u32) -> u64 {
    let h = nt_types::wide_s(h);
    let largest = imports::RtlCompactHeap(h, flags);
    if largest == 0 {
        let failed = imports::RtlValidateHeap(h, 0, 0) == 0;
        base::set_error(if failed { err::INVALID_HANDLE } else { err::SUCCESS });
    }
    largest
}

/// `BOOL HeapLock(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapLock(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    imports::RtlLockHeap(h) as u32
}

/// `BOOL HeapUnlock(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapUnlock(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    imports::RtlUnlockHeap(h) as u32
}

/// `BOOL HeapWalk(HANDLE hHeap, LPPROCESS_HEAP_ENTRY lpEntry)`: the heap's
/// entry after `lpEntry`, or its first one if `lpData` is NULL
/// (`RtlWalkHeap`); at the end `ERROR_NO_MORE_ITEMS`, with `lpEntry` as it
/// was. A region comes first with `PROCESS_HEAP_REGION`, then its blocks
/// (`PROCESS_HEAP_ENTRY_BUSY`, or no flag for a free one), then
/// `PROCESS_HEAP_UNCOMMITTED_RANGE` (Learn). As native run 51442191743 shows
/// (D1093): a region's `cbData` is what lies before its first block, its two
/// sizes the whole region; regions and uncommitted ranges have index 0; a
/// moveable block of `LocalAlloc` or `GlobalAlloc` is a busy block like any
/// other, its prefix overhead; and an entry's `Block` or `Region` is written
/// only as far as its kind has fields, `Block.hMem` never.
///
/// A handle that is no heap is `ERROR_INVALID_HANDLE`, an `lpData` the heap
/// has no entry at `ERROR_INVALID_PARAMETER`: Windows reads through either and
/// raises an access violation.
#[unsafe(no_mangle)]
pub extern "system" fn HeapWalk(h: SPtr, entry: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let entry = nt_types::wide(entry);
    let entry = GuestPtr::<ProcessHeapEntry>::new(entry);
    let from = entry.read();
    let mut e = RtlHeapWalkEntry { data_address: from.data, ..Default::default() };
    if from.data != 0 {
        if from.flags & ProcessHeapEntry::REGION != 0 {
            e.flags = RtlHeapWalkEntry::SEGMENT;
        } else if from.flags & ProcessHeapEntry::UNCOMMITTED_RANGE != 0 {
            e.flags = RtlHeapWalkEntry::UNCOMMITTED_RANGE;
        }
    }
    // The lock stays over the looks at the blocks' prefixes.
    let locked = imports::RtlLockHeap(h) != 0;
    if e.flags == 0
        && h == base::process_heap()
        && let Some(Local::Moveable(block)) = classify(nt_types::wide(from.data))
    {
        e.data_address = nt_types::narrow(block);
    }
    let s = imports::RtlWalkHeap(h, addr_of(&mut e));
    let moveable = s == 0
        && h == base::process_heap()
        && e.flags == RtlHeapWalkEntry::BUSY
        && nt_types::wide(e.data_size) >= PREFIX
        && field!(prefix(nt_types::wide(e.data_address)), MoveablePrefix.magic).read() == MOVEABLE_MAGIC;
    if locked {
        imports::RtlUnlockHeap(h);
    }
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    let flags = match e.flags {
        RtlHeapWalkEntry::SEGMENT => ProcessHeapEntry::REGION,
        RtlHeapWalkEntry::UNCOMMITTED_RANGE => ProcessHeapEntry::UNCOMMITTED_RANGE,
        RtlHeapWalkEntry::BUSY => ProcessHeapEntry::BUSY,
        _ => 0,
    };
    let extra = if moveable { PREFIX } else { 0 };
    let size = if flags == ProcessHeapEntry::REGION {
        nt_types::wide(e.first_entry - e.data_address)
    } else {
        nt_types::wide(e.data_size) - extra
    };
    let of_blocks = flags & (ProcessHeapEntry::REGION | ProcessHeapEntry::UNCOMMITTED_RANGE) == 0;
    field!(entry, ProcessHeapEntry.data).write(nt_types::narrow(nt_types::wide(e.data_address) + extra));
    // A DWORD: a larger block or range is 0xFFFFFFFF (inferred).
    field!(entry, ProcessHeapEntry.cb_data).write(u32::try_from(size).unwrap_or(u32::MAX));
    field!(entry, ProcessHeapEntry.cb_overhead).write(e.overhead_bytes.saturating_add(extra as u8));
    field!(entry, ProcessHeapEntry.region_index).write(if of_blocks { e.segment_index } else { 0 });
    field!(entry, ProcessHeapEntry.flags).write(flags);
    if !of_blocks {
        field!(entry, ProcessHeapEntry.committed_size).write(e.committed_size);
        field!(entry, ProcessHeapEntry.uncommitted_size).write(e.uncommitted_size);
        field!(entry, ProcessHeapEntry.first_block).write(e.first_entry);
        field!(entry, ProcessHeapEntry.last_block).write(e.last_entry);
    } else if flags == ProcessHeapEntry::BUSY {
        // Block.dwReserved, the three DWORDs after hMem's pointer.
        let reserved = field!(entry, ProcessHeapEntry.committed_size).addr() + size_of::<Ptr>() as u64;
        for i in 0..3 {
            GuestPtr::<u32>::new(reserved + 4 * i).write(0);
        }
    }
    TRUE
}

/// `BOOL HeapQueryInformation(HANDLE HeapHandle, HEAP_INFORMATION_CLASS HeapInformationClass,
/// PVOID HeapInformation, SIZE_T HeapInformationLength, PSIZE_T ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapQueryInformation(h: SPtr, class: u32, info: Ptr, len: Ptr, ret: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    let len = nt_types::wide(len);
    let ret = nt_types::wide(ret);
    bool_of(imports::RtlQueryHeapInformation(h, class, info, len, ret))
}

/// `BOOL HeapSetInformation(HANDLE HeapHandle, HEAP_INFORMATION_CLASS HeapInformationClass,
/// PVOID HeapInformation, SIZE_T HeapInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapSetInformation(h: SPtr, class: u32, info: Ptr, len: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    let len = nt_types::wide(len);
    bool_of(imports::RtlSetHeapInformation(h, class, info, len))
}

// ------------------------------------------------------------ Local, Global

/// `LMEM_MOVEABLE`, `LMEM_ZEROINIT`, `LMEM_MODIFY`, `LMEM_INVALID_HANDLE`,
/// `LMEM_LOCKCOUNT`, `LMEM_DISCARDED`, `LMEM_DISCARDABLE`,
/// `GMEM_DISCARDABLE`.
const LMEM_MOVEABLE: u32 = 0x2;
const LMEM_ZEROINIT: u32 = 0x40;
const LMEM_MODIFY: u32 = 0x80;
const LMEM_INVALID_HANDLE: u32 = 0x8000;
const LMEM_LOCKCOUNT: u32 = 0xFF;
const LMEM_DISCARDED: u32 = 0x4000;
const LMEM_DISCARDABLE: u32 = 0xF00;
const GMEM_DISCARDABLE: u32 = 0x100;

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A moveable block is a process-heap block with this prefix: the magic,
    /// then the lock count and what it is. Its handle (and address) is just after it. Fixed
    /// blocks are plain process-heap blocks, as on Windows. The prefix is part
    /// of a block a program can see (`HeapSize`, a heap walk: D688 rule 3) and
    /// `classify` finds it by address, so it stays an in-heap layout reached
    /// by field projections, not an owner.
    #[repr(C)]
    struct MoveablePrefix {
        magic: u64 = 0,
        locks: u32 = 8,
        /// `LMEM_DISCARDED` for a block of no bytes (it has one, a zero, so
        /// that no other block starts at its handle), and `GMEM_DISCARDABLE`.
        state: u32 = 12,
    }
}

const PREFIX: u64 = size_of::<MoveablePrefix>() as u64;
const MOVEABLE_MAGIC: u64 = 0x4D57_4C4D_4F56_4531; // "MWLMOVE1"

/// The prefix at the start of the heap block `block`.
fn prefix(block: u64) -> GuestPtr<MoveablePrefix> {
    GuestPtr::new(block)
}

/// What a `HLOCAL` is.
#[derive(Clone, Copy)]
enum Local {
    Fixed(u64),
    /// The heap block holding the prefix.
    Moveable(u64),
}

fn heap_size(p: u64) -> Option<u64> {
    let n = imports::RtlSizeHeap(base::process_heap(), 0, p);
    (n != usize::MAX as u64).then_some(n)
}

fn classify(h: u64) -> Option<Local> {
    if h == 0 || !h.is_multiple_of(8) {
        return None;
    }
    if heap_size(h).is_some() {
        return Some(Local::Fixed(h));
    }
    let block = h.checked_sub(PREFIX)?;
    (heap_size(block).is_some_and(|n| n >= PREFIX)
        && field!(prefix(block), MoveablePrefix.magic).read() == MOVEABLE_MAGIC)
        .then_some(Local::Moveable(block))
}

/// The handle, or `ERROR_INVALID_HANDLE`.
fn local_of(h: u64) -> Option<Local> {
    let l = classify(h);
    if l.is_none() {
        base::set_error(err::INVALID_HANDLE);
    }
    l
}

fn lock_count(block: u64) -> u32 {
    field!(prefix(block), MoveablePrefix.locks).read()
}

fn is_discarded(block: u64) -> bool {
    field!(prefix(block), MoveablePrefix.state).read() & LMEM_DISCARDED != 0
}

/// Say that the block has no bytes, or that it has some.
fn set_discarded(block: u64, discarded: bool) {
    let state = field!(prefix(block), MoveablePrefix.state);
    let other = state.read() & !LMEM_DISCARDED;
    if discarded {
        GuestPtr::<u8>::new(block + PREFIX).write(0);
    }
    state.write(other | if discarded { LMEM_DISCARDED } else { 0 });
}

// The blocks kernelbase itself hands out to be freed with `LocalFree`
// (`LocalBlock`, D682 item 1).
guest_common::local_mem!(local_alloc, local_realloc, local_free);

/// The heap block for `size` bytes (at least one) and the prefix's `extra`;
/// `None` if no `SIZE_T` holds the sum.
fn block_bytes(size: u64, extra: u64) -> Option<u64> {
    size.max(1).checked_add(extra).filter(|&n| n <= usize::MAX as u64)
}

/// A moveable block of no bytes is a discarded one (Learn; native run r2): its
/// size is 0 and it cannot be locked. A fixed one is a block of no bytes.
fn local_alloc(flags: u32, size: u64) -> u64 {
    let zero = if flags & LMEM_ZEROINIT != 0 { HEAP_ZERO_MEMORY } else { 0 };
    let moveable = flags & LMEM_MOVEABLE != 0;
    let extra = if moveable { PREFIX } else { 0 };
    let bytes = if moveable { block_bytes(size, extra) } else { Some(size) };
    let p = bytes.map_or(0, |n| imports::RtlAllocateHeap(base::process_heap(), zero, n));
    if p == 0 {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    }
    if moveable {
        let m = prefix(p);
        field!(m, MoveablePrefix.magic).write(MOVEABLE_MAGIC);
        field!(m, MoveablePrefix.locks).write(0);
        field!(m, MoveablePrefix.state).write(flags & GMEM_DISCARDABLE);
        if size == 0 {
            set_discarded(p, true);
        }
    }
    p + extra
}

fn local_free(h: u64) -> u64 {
    if h == 0 {
        return 0;
    }
    let block = match local_of(h) {
        Some(Local::Fixed(p)) => p,
        Some(Local::Moveable(b)) => {
            field!(prefix(b), MoveablePrefix.magic).write(0);
            b
        }
        None => return h,
    };
    imports::RtlFreeHeap(base::process_heap(), 0, block);
    0
}

fn local_realloc(h: u64, size: u64, flags: u32) -> u64 {
    let Some(l) = local_of(h) else { return 0 };
    if flags & LMEM_MODIFY != 0 {
        if let Local::Moveable(b) = l {
            let state = field!(prefix(b), MoveablePrefix.state);
            state.write(state.read() & !GMEM_DISCARDABLE | flags & GMEM_DISCARDABLE);
        }
        return h;
    }
    // GlobalDiscard and LocalDiscard: the handle stays (Learn).
    if let Local::Moveable(b) = l
        && size == 0
        && flags & LMEM_MOVEABLE != 0
        && lock_count(b) == 0
    {
        // That the memory stays when it cannot be given back does no harm.
        imports::RtlReAllocateHeap(base::process_heap(), HEAP_REALLOC_IN_PLACE_ONLY, b, PREFIX + 1);
        set_discarded(b, true);
        return h;
    }
    let zero = if flags & LMEM_ZEROINIT != 0 { HEAP_ZERO_MEMORY } else { 0 };
    let (block, extra, in_place) = match l {
        Local::Fixed(p) => (p, 0, flags & LMEM_MOVEABLE == 0),
        // A locked moveable block stays where it is.
        Local::Moveable(b) => (b, PREFIX, lock_count(b) != 0 && flags & LMEM_MOVEABLE == 0),
    };
    let f = zero | if in_place { HEAP_REALLOC_IN_PLACE_ONLY } else { 0 };
    let p = block_bytes(size, extra).map_or(0, |n| imports::RtlReAllocateHeap(base::process_heap(), f, block, n));
    if p == 0 {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    }
    if extra != 0 {
        set_discarded(p, false);
    }
    p + extra
}

fn local_size(h: u64) -> u64 {
    match local_of(h) {
        Some(Local::Fixed(p)) => heap_size(p).unwrap_or(0),
        Some(Local::Moveable(b)) if is_discarded(b) => 0,
        Some(Local::Moveable(b)) => heap_size(b).map_or(0, |n| n - PREFIX),
        None => 0,
    }
}

fn local_lock(h: u64) -> u64 {
    match local_of(h) {
        Some(Local::Fixed(p)) => p,
        Some(Local::Moveable(b)) if is_discarded(b) => {
            base::set_error(err::DISCARDED);
            0
        }
        Some(Local::Moveable(b)) => {
            let n = lock_count(b);
            if n < LMEM_LOCKCOUNT {
                field!(prefix(b), MoveablePrefix.locks).write(n + 1);
            }
            h
        }
        None => 0,
    }
}

/// TRUE while still locked; FALSE with `NO_ERROR` when the count reaches
/// 0, and with `ERROR_NOT_LOCKED` when it was not locked.
fn local_unlock(h: u64) -> u32 {
    match local_of(h) {
        Some(Local::Moveable(b)) if lock_count(b) > 0 => {
            let n = lock_count(b) - 1;
            field!(prefix(b), MoveablePrefix.locks).write(n);
            if n > 0 {
                return TRUE;
            }
            base::set_error(err::SUCCESS);
            FALSE
        }
        Some(_) => fail(err::NOT_LOCKED),
        None => FALSE,
    }
}

/// The lock count, and what the block is: `discardable` for one that may be
/// discarded.
fn local_flags(h: u64, discardable: u32) -> u32 {
    match classify(h) {
        Some(Local::Fixed(_)) => 0,
        Some(Local::Moveable(b)) => {
            let state = field!(prefix(b), MoveablePrefix.state).read();
            lock_count(b) | state & LMEM_DISCARDED | if state & GMEM_DISCARDABLE != 0 { discardable } else { 0 }
        }
        None => {
            base::set_error(err::INVALID_HANDLE);
            LMEM_INVALID_HANDLE
        }
    }
}

macro_rules! local_family {
    ($alloc:ident, $free:ident, $realloc:ident, $size:ident, $lock:ident, $unlock:ident, $flags:ident, $handle:ident,
     $discardable:ident, $least:literal) => {
        /// `HLOCAL LocalAlloc(UINT uFlags, SIZE_T uBytes)` (and the `Global`
        /// twin, whose fixed blocks have at least one byte: native run r2)
        #[unsafe(no_mangle)]
        pub extern "system" fn $alloc(flags: u32, size: Ptr) -> u64 {
            let least = if flags & LMEM_MOVEABLE != 0 { 0 } else { $least };
            local_alloc(flags, nt_types::wide(size).max(least))
        }
        /// `HLOCAL LocalFree(HLOCAL hMem)`: NULL on success.
        #[unsafe(no_mangle)]
        pub extern "system" fn $free(h: Ptr) -> u64 {
            local_free(nt_types::wide(h))
        }
        /// `HLOCAL LocalReAlloc(HLOCAL hMem, SIZE_T uBytes, UINT uFlags)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $realloc(h: Ptr, size: Ptr, flags: u32) -> u64 {
            local_realloc(nt_types::wide(h), nt_types::wide(size), flags)
        }
        /// `SIZE_T LocalSize(HLOCAL hMem)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $size(h: Ptr) -> u64 {
            local_size(nt_types::wide(h))
        }
        /// `LPVOID LocalLock(HLOCAL hMem)`: the handle is the address.
        #[unsafe(no_mangle)]
        pub extern "system" fn $lock(h: Ptr) -> u64 {
            local_lock(nt_types::wide(h))
        }
        /// `BOOL LocalUnlock(HLOCAL hMem)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $unlock(h: Ptr) -> u32 {
            local_unlock(nt_types::wide(h))
        }
        /// `UINT LocalFlags(HLOCAL hMem)`: the lock count, and whether the
        /// block is discarded or may be. Only a program discards one.
        #[unsafe(no_mangle)]
        pub extern "system" fn $flags(h: Ptr) -> u32 {
            local_flags(nt_types::wide(h), $discardable)
        }
        /// `HLOCAL LocalHandle(LPCVOID pMem)`: the address is the handle.
        #[unsafe(no_mangle)]
        pub extern "system" fn $handle(p: Ptr) -> u64 {
            let p = nt_types::wide(p);
            if local_of(p).is_some() { p } else { 0 }
        }
    };
}

local_family!(
    LocalAlloc,
    LocalFree,
    LocalReAlloc,
    LocalSize,
    LocalLock,
    LocalUnlock,
    LocalFlags,
    LocalHandle,
    LMEM_DISCARDABLE,
    0
);
local_family!(
    GlobalAlloc,
    GlobalFree,
    GlobalReAlloc,
    GlobalSize,
    GlobalLock,
    GlobalUnlock,
    GlobalFlags,
    GlobalHandle,
    GMEM_DISCARDABLE,
    1
);

/// `SIZE_T LocalCompact(UINT uMinFree)`: obsolete; as if all were free.
#[unsafe(no_mangle)]
pub extern "system" fn LocalCompact(_min: u32) -> u64 {
    0x10_0000
}

/// `SIZE_T LocalShrink(HLOCAL hMem, UINT cbNewSize)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn LocalShrink(_h: Ptr, _size: u32) -> u64 {
    let _h = nt_types::wide(_h);
    0x10_0000
}

/// `SIZE_T GlobalCompact(DWORD dwMinFree)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalCompact(_min: u32) -> u64 {
    0x10_0000
}

/// `void GlobalFix(HGLOBAL hMem)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalFix(_h: Ptr) {
    let _h = nt_types::wide(_h);
}

/// `void GlobalUnfix(HGLOBAL hMem)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalUnfix(_h: Ptr) {
    let _h = nt_types::wide(_h);
}

/// `LPVOID GlobalWire(HGLOBAL hMem)`: obsolete, `GlobalLock`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalWire(h: Ptr) -> u64 {
    nt_types::wide(h)
}

/// `BOOL GlobalUnWire(HGLOBAL hMem)`: obsolete, `GlobalUnlock`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalUnWire(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    GlobalUnlock(nt_types::narrow(h))
}

/// `SYSTEM_BASIC_INFORMATION`.
fn basic_info() -> Option<SystemBasicInformation> {
    let mut b = SystemBasicInformation::default();
    let s = imports::NtQuerySystemInformation(0, addr_of(&mut b), size_of::<SystemBasicInformation>() as u32, 0);
    (s == 0).then_some(b)
}

/// The sandbox's memory, in bytes: (physical, user address space). The
/// guest is the machine's only user (D58), so all of it is available.
pub(crate) fn memory() -> Option<(u64, u64)> {
    let b = basic_info()?;
    let page = b.page_size as u64;
    let pages = b.number_of_physical_pages as u64;
    let (lo, hi) = (b.minimum_user_mode_address, b.maximum_user_mode_address);
    Some((page * pages, nt_types::wide(hi - lo + 1)))
}

/// `SIZE_T GetLargePageMinimum(void)`: `KUSER_SHARED_DATA.LargePageMinimum`,
/// widened. Windows' function reading that field is inferred (its
/// documented result is the field's meaning: 0 when large pages are not
/// supported); minwine keeps the field 0, having no large pages (D595), so
/// a caller does not ask for `MEM_LARGE_PAGES`.
#[unsafe(no_mangle)]
pub extern "system" fn GetLargePageMinimum() -> u64 {
    let kusd = GuestPtr::<KuserSharedData>::new(nt_types::layout::KUSER_SHARED_DATA);
    u64::from(field!(kusd, KuserSharedData.large_page_minimum).read())
}

/// `BOOL GlobalMemoryStatusEx(LPMEMORYSTATUSEX lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GlobalMemoryStatusEx(m: Ptr) -> u32 {
    let m = nt_types::wide(m);
    let m = GuestPtr::<MemoryStatusEx>::new(m);
    if field!(m, MemoryStatusEx.length).read() != size_of::<MemoryStatusEx>() as u32 {
        return fail(err::INVALID_PARAMETER);
    }
    let Some((phys, virt)) = memory() else { return fail(err::INVALID_PARAMETER) };
    // Field by field after the caller's `dwLength`, which stays unwritten.
    field!(m, MemoryStatusEx.memory_load).write(0);
    field!(m, MemoryStatusEx.total_phys).write(phys);
    field!(m, MemoryStatusEx.avail_phys).write(phys);
    field!(m, MemoryStatusEx.total_page_file).write(phys);
    field!(m, MemoryStatusEx.avail_page_file).write(phys);
    field!(m, MemoryStatusEx.total_virtual).write(virt);
    field!(m, MemoryStatusEx.avail_virtual).write(virt);
    field!(m, MemoryStatusEx.avail_extended_virtual).write(0);
    TRUE
}

/// `BOOL GetPhysicallyInstalledSystemMemory(PULONGLONG
/// TotalMemoryInKilobytes)` (M10, D780): the memory installed, in KiB.
/// Learn: Windows reads it from the SMBIOS tables, and it is at least
/// `GlobalMemoryStatusEx`'s `ullTotalPhys`; NULL is
/// `ERROR_INVALID_PARAMETER`. minwine has no SMBIOS tables (the host's are
/// readable only by root), so the answer is `ullTotalPhys` rounded up to a
/// whole GiB, as installed memory comes in whole GiB (inferred;
/// m10_witcher_imports observes Windows' relation).
#[unsafe(no_mangle)]
pub extern "system" fn GetPhysicallyInstalledSystemMemory(total: Ptr) -> u32 {
    let total = nt_types::wide(total);
    if total == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let Some((phys, _)) = memory() else { return fail(err::INVALID_PARAMETER) };
    const GIB: u64 = 1 << 30;
    GuestPtr::<u64>::new(total).write(phys.div_ceil(GIB) * GIB / 1024);
    TRUE
}

/// `void GlobalMemoryStatus(LPMEMORYSTATUS lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GlobalMemoryStatus(m: Ptr) {
    let m = nt_types::wide(m);
    let Some((phys, virt)) = memory() else { return };
    let m = GuestPtr::<MemoryStatus>::new(m);
    // 32-bit code has 32-bit fields (Learn): a 2 GB process is told of no
    // more than 2 GB, and one with a larger space -1 for what does not fit.
    let most = match usize::BITS {
        32 if virt < 1 << 31 => 0x7FFF_FFFF,
        32 => u64::from(u32::MAX),
        _ => u64::MAX,
    };
    let physical = nt_types::narrow(phys.min(most));
    // It sets `dwLength` itself.
    field!(m, MemoryStatus.length).write(size_of::<MemoryStatus>() as u32);
    field!(m, MemoryStatus.memory_load).write(0);
    field!(m, MemoryStatus.total_phys).write(physical);
    field!(m, MemoryStatus.avail_phys).write(physical);
    field!(m, MemoryStatus.total_page_file).write(physical);
    field!(m, MemoryStatus.avail_page_file).write(physical);
    field!(m, MemoryStatus.total_virtual).write(nt_types::narrow(virt));
    field!(m, MemoryStatus.avail_virtual).write(nt_types::narrow(virt));
}

// ------------------------------------------------------------ memory resource notifications (D907)

/// `SYNCHRONIZE | EVENT_QUERY_STATE`: the rights a notification handle has
/// (inferred: Windows' handle is to a kernel event the caller only waits
/// on and queries).
const NOTIFICATION_ACCESS: u32 = 0x0010_0001;

/// Is `kind`'s condition true? The levels are those Windows long
/// documented for `CreateMemoryResourceNotification` (no longer on its
/// Learn page, so inferred): low below about 32 MB per 4 GB of memory, at
/// most 64 MB; high at three times that. minwine's available memory is
/// all of it (`GlobalMemoryStatusEx`, D58), so it does not change while
/// the process runs.
fn memory_condition(kind: u32) -> Option<bool> {
    const MB: u64 = 1 << 20;
    let (phys, _) = memory()?;
    let low = (32 * MB * phys.div_ceil(4 << 30)).clamp(32 * MB, 64 * MB);
    let available = phys;
    Some(if kind == 0 { available < low } else { available >= 3 * low })
}

/// `HANDLE CreateMemoryResourceNotification(MEMORY_RESOURCE_NOTIFICATION_TYPE
/// NotificationType)` (D907): an event of this process, signaled while the
/// condition holds, waitable and queryable as Learn's object is. A type
/// other than `LowMemoryResourceNotification` (0) and
/// `HighMemoryResourceNotification` (1) is NULL with
/// `ERROR_INVALID_PARAMETER` (inferred). Windows' object is a system-wide
/// event; minwine's memory figures are fixed (`memory_condition`), so the
/// state set at creation is the state for the process's life (`limit
/// memory-notification`).
#[unsafe(no_mangle)]
pub extern "system" fn CreateMemoryResourceNotification(kind: u32) -> u64 {
    if kind > 1 {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let Some(signaled) = memory_condition(kind) else {
        fail(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    let mut h = 0u64;
    // A notification (manual-reset) event: a wait does not clear it.
    let s = imports::NtCreateEvent(addr_of(&mut h), NOTIFICATION_ACCESS, 0, 0, signaled as u8);
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    h
}

/// `BOOL QueryMemoryResourceNotification(HANDLE ResourceNotificationHandle,
/// PBOOL ResourceState)` (D907): the event's state (`NtQueryEvent`), as
/// Learn describes; a handle that is not an event fails with the query's
/// error, a NULL `ResourceState` is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn QueryMemoryResourceNotification(h: SPtr, state: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let state = nt_types::wide(state);
    if state == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut info = EventBasicInformation::default();
    let s = imports::NtQueryEvent(h, 0, addr_of(&mut info), size_of::<EventBasicInformation>() as u32, 0);
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    GuestPtr::<u32>::new(state).write((info.event_state != 0) as u32);
    TRUE
}

// ------------------------------------------------------------ IsBad*Ptr

/// Is every page of `[p, p + n)` committed with a protection in `ok`?
fn pages_ok(p: u64, n: u64, ok: &[u32]) -> bool {
    let Some(end) = p.checked_add(n) else { return false };
    let mut at = p & !0xFFF;
    while at < end {
        let mut mbi = MemoryBasicInformation::default();
        let (len, mut ret) = (size_of::<MemoryBasicInformation>() as u64, 0u64);
        if imports::NtQueryVirtualMemory(base::CURRENT_PROCESS, at, 0, addr_of(&mut mbi), len, addr_of(&mut ret)) != 0 {
            return false;
        }
        if mbi.state != MEM_COMMIT || !ok.contains(&(mbi.protect & 0xFF)) {
            return false;
        }
        at = nt_types::wide(mbi.base_address + mbi.region_size);
    }
    true
}

const READABLE: [u32; 6] =
    [PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY, PAGE_EXECUTE_READWRITE];
const WRITABLE: [u32; 4] = [PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY];
const EXECUTABLE: [u32; 4] = [PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY];

/// `BOOL IsBadReadPtr(const VOID *lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadReadPtr(p: Ptr, n: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let n = nt_types::wide(n);
    if n == 0 {
        return FALSE;
    }
    (p == 0 || !pages_ok(p, n, &READABLE)) as u32
}

/// `BOOL IsBadWritePtr(LPVOID lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadWritePtr(p: Ptr, n: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let n = nt_types::wide(n);
    if n == 0 {
        return FALSE;
    }
    (p == 0 || !pages_ok(p, n, &WRITABLE)) as u32
}

/// `BOOL IsBadHugeReadPtr(const VOID *lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadHugeReadPtr(p: Ptr, n: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let n = nt_types::wide(n);
    IsBadReadPtr(nt_types::narrow(p), nt_types::narrow(n))
}

/// `BOOL IsBadHugeWritePtr(LPVOID lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadHugeWritePtr(p: Ptr, n: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let n = nt_types::wide(n);
    IsBadWritePtr(nt_types::narrow(p), nt_types::narrow(n))
}

/// `BOOL IsBadCodePtr(FARPROC lpfn)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadCodePtr(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    (p == 0 || !pages_ok(p, 1, &EXECUTABLE)) as u32
}

/// Is a string of `unit`-byte characters readable up to its NUL or `max`
/// characters?
fn bad_string(p: u64, max: u64, unit: u64) -> u32 {
    if max == 0 {
        return FALSE;
    }
    if p == 0 {
        return TRUE;
    }
    let mut i = 0;
    while i < max {
        let at = p + unit * i;
        if (i == 0 || at & 0xFFF < unit) && !pages_ok(at, unit, &READABLE) {
            return TRUE;
        }
        let c = if unit == 1 { ptr::read_u8(at) as u16 } else { ptr::read_u16(at) };
        if c == 0 {
            return FALSE;
        }
        i += 1;
    }
    FALSE
}

/// `BOOL IsBadStringPtrA(LPCSTR lpsz, UINT_PTR ucchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadStringPtrA(p: Ptr, max: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let max = nt_types::wide(max);
    bad_string(p, max, 1)
}

/// `BOOL IsBadStringPtrW(LPCWSTR lpsz, UINT_PTR ucchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadStringPtrW(p: Ptr, max: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let max = nt_types::wide(max);
    bad_string(p, max, 2)
}
