//! Memory: `Virtual*` over the virtual-memory calls, `Heap*` over the Rtl
//! heaps (`HeapAlloc`, `HeapReAlloc` and `HeapSize` are forwarders to
//! ntdll, as on Windows), the `Local*`/`Global*` compatibility functions,
//! `GlobalMemoryStatus(Ex)` and the `IsBad*Ptr` checks.
//!
//! `LMEM_MOVEABLE` memory is not moved: its handle is its address, which
//! `LocalLock` returns; a prefix keeps its lock count.

use guest_common::ptr::{self, addr_of, read_u32, read_u64, write_u32, write_u64};
use nt_types::layout::system_basic_information as sbi;
use nt_types::memory::{
    MEM_COMMIT, MEM_RELEASE, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY,
    PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
};

use crate::base::{self, FALSE, TRUE, bool_of, err, fail};
use crate::imports;

/// `LPVOID VirtualAllocEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize,
/// DWORD flAllocationType, DWORD flProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAllocEx(process: u64, addr: u64, size: u64, kind: u32, protect: u32) -> u64 {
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
pub extern "system" fn VirtualAlloc(addr: u64, size: u64, kind: u32, protect: u32) -> u64 {
    VirtualAllocEx(base::CURRENT_PROCESS, addr, size, kind, protect)
}

/// `LPVOID VirtualAllocExNuma(..., DWORD nndPreferred)`: one node.
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAllocExNuma(
    process: u64,
    addr: u64,
    size: u64,
    kind: u32,
    protect: u32,
    _node: u32,
) -> u64 {
    VirtualAllocEx(process, addr, size, kind, protect)
}

/// `BOOL VirtualFreeEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize, DWORD dwFreeType)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualFreeEx(process: u64, addr: u64, size: u64, kind: u32) -> u32 {
    if kind & MEM_RELEASE != 0 && size != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let (mut base, mut sz) = (addr, size);
    bool_of(imports::NtFreeVirtualMemory(process, addr_of(&mut base), addr_of(&mut sz), kind))
}

/// `BOOL VirtualFree(LPVOID lpAddress, SIZE_T dwSize, DWORD dwFreeType)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualFree(addr: u64, size: u64, kind: u32) -> u32 {
    VirtualFreeEx(base::CURRENT_PROCESS, addr, size, kind)
}

/// `BOOL VirtualProtectEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize,
/// DWORD flNewProtect, PDWORD lpflOldProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualProtectEx(process: u64, addr: u64, size: u64, new: u32, old: u64) -> u32 {
    if old == 0 {
        return fail(err::NOACCESS);
    }
    let (mut base, mut sz) = (addr, size);
    bool_of(imports::NtProtectVirtualMemory(process, addr_of(&mut base), addr_of(&mut sz), new, old))
}

/// `BOOL VirtualProtect(LPVOID lpAddress, SIZE_T dwSize, DWORD flNewProtect, PDWORD lpflOldProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualProtect(addr: u64, size: u64, new: u32, old: u64) -> u32 {
    VirtualProtectEx(base::CURRENT_PROCESS, addr, size, new, old)
}

/// `SIZE_T VirtualQueryEx(HANDLE hProcess, LPCVOID lpAddress,
/// PMEMORY_BASIC_INFORMATION lpBuffer, SIZE_T dwLength)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualQueryEx(process: u64, addr: u64, info: u64, len: u64) -> u64 {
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
pub extern "system" fn VirtualQuery(addr: u64, info: u64, len: u64) -> u64 {
    VirtualQueryEx(base::CURRENT_PROCESS, addr, info, len)
}

/// `BOOL VirtualLock(LPVOID lpAddress, SIZE_T dwSize)`: pages cannot be
/// pinned in memory; fails closed.
#[unsafe(no_mangle)]
pub extern "system" fn VirtualLock(_addr: u64, _size: u64) -> u32 {
    fail(err::NOT_SUPPORTED)
}

/// `BOOL VirtualUnlock(LPVOID lpAddress, SIZE_T dwSize)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualUnlock(_addr: u64, _size: u64) -> u32 {
    fail(err::NOT_SUPPORTED)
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
pub extern "system" fn FreeEnvironmentStringsW(p: u64) -> u32 {
    HeapFree(base::process_heap(), 0, p)
}

/// `BOOL FreeEnvironmentStringsA(LPCH penv)`: as the W form.
#[unsafe(no_mangle)]
pub extern "system" fn FreeEnvironmentStringsA(p: u64) -> u32 {
    HeapFree(base::process_heap(), 0, p)
}

/// `DWORD GetProcessHeaps(DWORD NumberOfHeaps, PHANDLE ProcessHeaps)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessHeaps(n: u32, heaps: u64) -> u32 {
    imports::RtlGetProcessHeaps(n, heaps)
}

/// `HEAP_GROWABLE`, `HEAP_ZERO_MEMORY`, `HEAP_REALLOC_IN_PLACE_ONLY`.
const HEAP_GROWABLE: u32 = 0x2;
const HEAP_ZERO_MEMORY: u32 = 0x8;
const HEAP_REALLOC_IN_PLACE_ONLY: u32 = 0x10;

/// `HANDLE HeapCreate(DWORD flOptions, SIZE_T dwInitialSize, SIZE_T dwMaximumSize)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapCreate(flags: u32, initial: u64, max: u64) -> u64 {
    let flags = flags | if max == 0 { HEAP_GROWABLE } else { 0 };
    let h = imports::RtlCreateHeap(flags, 0, max, initial, 0, 0);
    if h == 0 {
        base::set_error(err::NOT_ENOUGH_MEMORY);
    }
    h
}

/// `BOOL HeapDestroy(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapDestroy(h: u64) -> u32 {
    if imports::RtlDestroyHeap(h) == 0 { TRUE } else { fail(err::INVALID_HANDLE) }
}

/// `BOOL HeapFree(HANDLE hHeap, DWORD dwFlags, LPVOID lpMem)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapFree(h: u64, flags: u32, p: u64) -> u32 {
    if imports::RtlFreeHeap(h, flags, p) != 0 { TRUE } else { fail(err::INVALID_PARAMETER) }
}

/// `BOOL HeapValidate(HANDLE hHeap, DWORD dwFlags, LPCVOID lpMem)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapValidate(h: u64, flags: u32, p: u64) -> u32 {
    imports::RtlValidateHeap(h, flags, p) as u32
}

/// `SIZE_T HeapCompact(HANDLE hHeap, DWORD dwFlags)`: nothing is coalesced
/// (D48), so there is no largest free block to report.
#[unsafe(no_mangle)]
pub extern "system" fn HeapCompact(_h: u64, _flags: u32) -> u64 {
    base::set_error(err::SUCCESS);
    0
}

/// `BOOL HeapLock(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapLock(h: u64) -> u32 {
    imports::RtlLockHeap(h) as u32
}

/// `BOOL HeapUnlock(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapUnlock(h: u64) -> u32 {
    imports::RtlUnlockHeap(h) as u32
}

/// `BOOL HeapQueryInformation(HANDLE HeapHandle, HEAP_INFORMATION_CLASS HeapInformationClass,
/// PVOID HeapInformation, SIZE_T HeapInformationLength, PSIZE_T ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapQueryInformation(h: u64, class: u32, info: u64, len: u64, ret: u64) -> u32 {
    bool_of(imports::RtlQueryHeapInformation(h, class, info, len, ret))
}

/// `BOOL HeapSetInformation(HANDLE HeapHandle, HEAP_INFORMATION_CLASS HeapInformationClass,
/// PVOID HeapInformation, SIZE_T HeapInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapSetInformation(h: u64, class: u32, info: u64, len: u64) -> u32 {
    bool_of(imports::RtlSetHeapInformation(h, class, info, len))
}

// ------------------------------------------------------------ Local, Global

/// `LMEM_MOVEABLE`, `LMEM_ZEROINIT`, `LMEM_MODIFY`, `LMEM_INVALID_HANDLE`,
/// `LMEM_LOCKCOUNT`.
const LMEM_MOVEABLE: u32 = 0x2;
const LMEM_ZEROINIT: u32 = 0x40;
const LMEM_MODIFY: u32 = 0x80;
const LMEM_INVALID_HANDLE: u32 = 0x8000;
const LMEM_LOCKCOUNT: u32 = 0xFF;

/// A moveable block is a process-heap block with this prefix: the magic,
/// then the lock count. Its handle (and address) is just after it. Fixed
/// blocks are plain process-heap blocks, as on Windows.
const PREFIX: u64 = 16;
const MOVEABLE_MAGIC: u64 = 0x4D57_4C4D_4F56_4531; // "MWLMOVE1"

/// What a `HLOCAL` is.
#[derive(Clone, Copy)]
enum Local {
    Fixed(u64),
    /// The heap block holding the prefix.
    Moveable(u64),
}

fn heap_size(p: u64) -> Option<u64> {
    let n = imports::RtlSizeHeap(base::process_heap(), 0, p);
    (n != u64::MAX).then_some(n)
}

fn classify(h: u64) -> Option<Local> {
    if h == 0 || !h.is_multiple_of(8) {
        return None;
    }
    if heap_size(h).is_some() {
        return Some(Local::Fixed(h));
    }
    let block = h.checked_sub(PREFIX)?;
    (heap_size(block).is_some_and(|n| n >= PREFIX) && read_u64(block) == MOVEABLE_MAGIC)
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
    read_u32(block + 8)
}

// The blocks kernelbase itself hands out to be freed with `LocalFree`
// (`LocalBlock`, D674 item 1).
guest_common::local_mem!(local_alloc, local_realloc, local_free);

fn local_alloc(flags: u32, size: u64) -> u64 {
    let zero = if flags & LMEM_ZEROINIT != 0 { HEAP_ZERO_MEMORY } else { 0 };
    let moveable = flags & LMEM_MOVEABLE != 0;
    let extra = if moveable { PREFIX } else { 0 };
    let p = imports::RtlAllocateHeap(base::process_heap(), zero, size.max(1).saturating_add(extra));
    if p == 0 {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    }
    if moveable {
        write_u64(p, MOVEABLE_MAGIC);
        write_u64(p + 8, 0);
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
            write_u64(b, 0);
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
        return h;
    }
    let zero = if flags & LMEM_ZEROINIT != 0 { HEAP_ZERO_MEMORY } else { 0 };
    let (block, extra, in_place) = match l {
        Local::Fixed(p) => (p, 0, flags & LMEM_MOVEABLE == 0),
        // A locked moveable block stays where it is.
        Local::Moveable(b) => (b, PREFIX, lock_count(b) != 0 && flags & LMEM_MOVEABLE == 0),
    };
    let f = zero | if in_place { HEAP_REALLOC_IN_PLACE_ONLY } else { 0 };
    let p = imports::RtlReAllocateHeap(base::process_heap(), f, block, size.max(1).saturating_add(extra));
    if p == 0 {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    }
    p + extra
}

fn local_size(h: u64) -> u64 {
    match local_of(h) {
        Some(Local::Fixed(p)) => heap_size(p).unwrap_or(0),
        Some(Local::Moveable(b)) => heap_size(b).map_or(0, |n| n - PREFIX),
        None => 0,
    }
}

fn local_lock(h: u64) -> u64 {
    match local_of(h) {
        Some(Local::Fixed(p)) => p,
        Some(Local::Moveable(b)) => {
            let n = lock_count(b);
            if n < LMEM_LOCKCOUNT {
                write_u32(b + 8, n + 1);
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
            write_u32(b + 8, n);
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

fn local_flags(h: u64) -> u32 {
    match classify(h) {
        Some(Local::Fixed(_)) => 0,
        Some(Local::Moveable(b)) => lock_count(b),
        None => {
            base::set_error(err::INVALID_HANDLE);
            LMEM_INVALID_HANDLE
        }
    }
}

macro_rules! local_family {
    ($alloc:ident, $free:ident, $realloc:ident, $size:ident, $lock:ident, $unlock:ident, $flags:ident, $handle:ident) => {
        /// `HLOCAL LocalAlloc(UINT uFlags, SIZE_T uBytes)` (and the `Global` twin)
        #[unsafe(no_mangle)]
        pub extern "system" fn $alloc(flags: u32, size: u64) -> u64 {
            local_alloc(flags, size)
        }
        /// `HLOCAL LocalFree(HLOCAL hMem)`: NULL on success.
        #[unsafe(no_mangle)]
        pub extern "system" fn $free(h: u64) -> u64 {
            local_free(h)
        }
        /// `HLOCAL LocalReAlloc(HLOCAL hMem, SIZE_T uBytes, UINT uFlags)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $realloc(h: u64, size: u64, flags: u32) -> u64 {
            local_realloc(h, size, flags)
        }
        /// `SIZE_T LocalSize(HLOCAL hMem)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $size(h: u64) -> u64 {
            local_size(h)
        }
        /// `LPVOID LocalLock(HLOCAL hMem)`: the handle is the address.
        #[unsafe(no_mangle)]
        pub extern "system" fn $lock(h: u64) -> u64 {
            local_lock(h)
        }
        /// `BOOL LocalUnlock(HLOCAL hMem)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $unlock(h: u64) -> u32 {
            local_unlock(h)
        }
        /// `UINT LocalFlags(HLOCAL hMem)`: the lock count; nothing is ever
        /// discarded.
        #[unsafe(no_mangle)]
        pub extern "system" fn $flags(h: u64) -> u32 {
            local_flags(h)
        }
        /// `HLOCAL LocalHandle(LPCVOID pMem)`: the address is the handle.
        #[unsafe(no_mangle)]
        pub extern "system" fn $handle(p: u64) -> u64 {
            if local_of(p).is_some() { p } else { 0 }
        }
    };
}

local_family!(LocalAlloc, LocalFree, LocalReAlloc, LocalSize, LocalLock, LocalUnlock, LocalFlags, LocalHandle);
local_family!(GlobalAlloc, GlobalFree, GlobalReAlloc, GlobalSize, GlobalLock, GlobalUnlock, GlobalFlags, GlobalHandle);

/// `SIZE_T LocalCompact(UINT uMinFree)`: obsolete; as if all were free.
#[unsafe(no_mangle)]
pub extern "system" fn LocalCompact(_min: u32) -> u64 {
    0x10_0000
}

/// `SIZE_T LocalShrink(HLOCAL hMem, UINT cbNewSize)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn LocalShrink(_h: u64, _size: u32) -> u64 {
    0x10_0000
}

/// `SIZE_T GlobalCompact(DWORD dwMinFree)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalCompact(_min: u32) -> u64 {
    0x10_0000
}

/// `void GlobalFix(HGLOBAL hMem)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalFix(_h: u64) {}

/// `void GlobalUnfix(HGLOBAL hMem)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalUnfix(_h: u64) {}

/// `LPVOID GlobalWire(HGLOBAL hMem)`: obsolete, `GlobalLock`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalWire(h: u64) -> u64 {
    h
}

/// `BOOL GlobalUnWire(HGLOBAL hMem)`: obsolete, `GlobalUnlock`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalUnWire(h: u64) -> u32 {
    GlobalUnlock(h)
}

/// `SYSTEM_BASIC_INFORMATION`.
fn basic_info() -> Option<[u64; 8]> {
    let mut b = [0u64; 8];
    let s = imports::NtQuerySystemInformation(0, addr_of(&mut b), sbi::SIZE as u32, 0);
    (s == 0).then_some(b)
}

/// The sandbox's memory, in bytes: (physical, user address space). The
/// guest is the machine's only user (D58), so all of it is available.
fn memory() -> Option<(u64, u64)> {
    let mut b = basic_info()?;
    let a = addr_of(&mut b);
    let page = read_u32(a + sbi::PAGE_SIZE as u64) as u64;
    let pages = read_u32(a + sbi::NUMBER_OF_PHYSICAL_PAGES as u64) as u64;
    let lo = read_u64(a + sbi::MINIMUM_USER_MODE_ADDRESS as u64);
    let hi = read_u64(a + sbi::MAXIMUM_USER_MODE_ADDRESS as u64);
    Some((page * pages, hi - lo + 1))
}

/// `BOOL GlobalMemoryStatusEx(LPMEMORYSTATUSEX lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GlobalMemoryStatusEx(m: u64) -> u32 {
    if read_u32(m) != 64 {
        return fail(err::INVALID_PARAMETER);
    }
    let Some((phys, virt)) = memory() else { return fail(err::INVALID_PARAMETER) };
    write_u32(m + 4, 0);
    for (off, v) in [(8, phys), (16, phys), (24, phys), (32, phys), (40, virt), (48, virt), (56, 0)] {
        write_u64(m + off, v);
    }
    TRUE
}

/// `void GlobalMemoryStatus(LPMEMORYSTATUS lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GlobalMemoryStatus(m: u64) {
    let Some((phys, virt)) = memory() else { return };
    write_u32(m, 56);
    write_u32(m + 4, 0);
    for (off, v) in [(8, phys), (16, phys), (24, phys), (32, phys), (40, virt), (48, virt)] {
        write_u64(m + off, v);
    }
}

// ------------------------------------------------------------ IsBad*Ptr

/// Is every page of `[p, p + n)` committed with a protection in `ok`?
fn pages_ok(p: u64, n: u64, ok: &[u32]) -> bool {
    let Some(end) = p.checked_add(n) else { return false };
    let mut at = p & !0xFFF;
    while at < end {
        let mut mbi = [0u64; 6];
        let mut ret = 0u64;
        if imports::NtQueryVirtualMemory(base::CURRENT_PROCESS, at, 0, addr_of(&mut mbi), 48, addr_of(&mut ret)) != 0 {
            return false;
        }
        let a = addr_of(&mut mbi);
        let (region_end, state, protect) = (read_u64(a) + read_u64(a + 24), read_u32(a + 32), read_u32(a + 36));
        if state != MEM_COMMIT || !ok.contains(&(protect & 0xFF)) {
            return false;
        }
        at = region_end;
    }
    true
}

const READABLE: [u32; 6] =
    [PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY, PAGE_EXECUTE_READWRITE];
const WRITABLE: [u32; 4] = [PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY];
const EXECUTABLE: [u32; 4] = [PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY];

/// `BOOL IsBadReadPtr(const VOID *lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadReadPtr(p: u64, n: u64) -> u32 {
    if n == 0 {
        return FALSE;
    }
    (p == 0 || !pages_ok(p, n, &READABLE)) as u32
}

/// `BOOL IsBadWritePtr(LPVOID lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadWritePtr(p: u64, n: u64) -> u32 {
    if n == 0 {
        return FALSE;
    }
    (p == 0 || !pages_ok(p, n, &WRITABLE)) as u32
}

/// `BOOL IsBadHugeReadPtr(const VOID *lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadHugeReadPtr(p: u64, n: u64) -> u32 {
    IsBadReadPtr(p, n)
}

/// `BOOL IsBadHugeWritePtr(LPVOID lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadHugeWritePtr(p: u64, n: u64) -> u32 {
    IsBadWritePtr(p, n)
}

/// `BOOL IsBadCodePtr(FARPROC lpfn)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadCodePtr(p: u64) -> u32 {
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
pub extern "system" fn IsBadStringPtrA(p: u64, max: u64) -> u32 {
    bad_string(p, max, 1)
}

/// `BOOL IsBadStringPtrW(LPCWSTR lpsz, UINT_PTR ucchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadStringPtrW(p: u64, max: u64) -> u32 {
    bad_string(p, max, 2)
}
