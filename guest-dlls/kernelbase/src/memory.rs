//! Memory (D1445): `Virtual*` over the virtual-memory calls, `Heap*` over the Rtl
//! heaps (`HeapAlloc`, `HeapReAlloc` and `HeapSize` are forwarders to
//! ntdll, as on Windows), the `Local*`/`Global*` compatibility functions,
//! `GlobalMemoryStatus(Ex)` and the `IsBad*Ptr` checks.
//!
//! `LMEM_MOVEABLE` memory is not moved: its handle is its address, which
//! `LocalLock` returns; a prefix keeps its lock count.

use core::mem::size_of;

use guest_common::field;
use guest_common::heap::{Block, Family};
use nt_types::abi::{
    EventBasicInformation, KuserSharedData, MemoryBasicInformation, MemoryStatus, MemoryStatusEx, ProcessHeapEntry,
    RtlHeapWalkEntry, SystemBasicInformation,
};
use nt_types::memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ,
    PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
};
use nt_types::{NtStatus, narrow, wide};

use crate::answer::{
    self, DISCARDED, N, NOACCESS, NOT_LOCKED, R, Win32, boolean, check, given, of_status, or, or_null,
};
use crate::base;
use crate::handle::Handle;
use crate::nt::{CURRENT_PROCESS, imports};
use crate::ptr::{self, GuestPtr, GuestSlice};

guest_common::handle_types! {
    /// A heap of `HeapCreate`, or the process's: its address.
    HeapHandle;
    /// An `HLOCAL` or `HGLOBAL`, which are one type in the SDK too. A fixed block's
    /// is the block's address, as on Windows; so is a moveable one's here.
    HLocal;
}

/// The heap `GetProcessHeap` returns.
fn process_heap() -> HeapHandle {
    HeapHandle::from_wide(base::process_heap())
}

/// `GetCurrentProcess()`.
const THIS_PROCESS: Handle = Handle::from_wide(base::CURRENT_PROCESS);

const PAGE: usize = nt_types::layout::PAGE_SIZE as usize;

// ------------------------------------------------------------ pages

/// Addresses or pages of a process, at `at` or, if that is NULL, where there is room.
fn allocate(process: Handle, at: GuestPtr<u8>, size: usize, kind: u32, protect: u32) -> N<GuestPtr<u8>> {
    let (mut base, mut size) = (at, size);
    let s =
        imports::NtAllocateVirtualMemory(process, GuestPtr::of(&mut base), 0, GuestPtr::of(&mut size), kind, protect);
    answer::success(s).map(|()| base)
}

fn release(process: Handle, at: GuestPtr<u8>, size: usize, kind: u32) -> N<()> {
    let (mut base, mut size) = (at, size);
    answer::success(imports::NtFreeVirtualMemory(process, GuestPtr::of(&mut base), GuestPtr::of(&mut size), kind))
}

/// The address, or NULL with the error set.
fn address(r: N<GuestPtr<u8>>) -> GuestPtr<u8> {
    or(r.map_err(of_status), GuestPtr::null())
}

/// `LPVOID VirtualAllocEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize,
/// DWORD flAllocationType, DWORD flProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAllocEx(
    process: Handle,
    at: GuestPtr<u8>,
    size: usize,
    kind: u32,
    protect: u32,
) -> GuestPtr<u8> {
    address(allocate(process, at, size, kind, protect))
}

/// `LPVOID VirtualAlloc(LPVOID lpAddress, SIZE_T dwSize, DWORD flAllocationType, DWORD flProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAlloc(at: GuestPtr<u8>, size: usize, kind: u32, protect: u32) -> GuestPtr<u8> {
    address(allocate(THIS_PROCESS, at, size, kind, protect))
}

/// `LPVOID VirtualAllocExNuma(..., DWORD nndPreferred)`: one node.
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAllocExNuma(
    process: Handle,
    at: GuestPtr<u8>,
    size: usize,
    kind: u32,
    protect: u32,
    _node: u32,
) -> GuestPtr<u8> {
    address(allocate(process, at, size, kind, protect))
}

/// `MEM_EXTENDED_PARAMETER`, which only the runtime reads.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct ExtendedParameter {
    kind: u64,
    value: u64,
}

/// `PVOID VirtualAlloc2(HANDLE Process, PVOID BaseAddress, SIZE_T Size,
/// ULONG AllocationType, ULONG PageProtection, MEM_EXTENDED_PARAMETER
/// *ExtendedParameters, ULONG ParameterCount)` (D838):
/// `NtAllocateVirtualMemoryEx`; a NULL process is the current one (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAlloc2(
    process: Handle,
    at: GuestPtr<u8>,
    size: usize,
    kind: u32,
    protect: u32,
    parameters: GuestPtr<ExtendedParameter>,
    count: u32,
) -> GuestPtr<u8> {
    let process = if process.is_null() { THIS_PROCESS } else { process };
    let (mut base, mut size) = (at, size);
    let s = imports::NtAllocateVirtualMemoryEx(
        process,
        GuestPtr::of(&mut base),
        GuestPtr::of(&mut size),
        kind,
        protect,
        parameters,
        count,
    );
    address(answer::success(s).map(|()| base))
}

/// `PVOID VirtualAlloc2FromApp(HANDLE Process, PVOID BaseAddress, SIZE_T
/// Size, ULONG AllocationType, ULONG PageProtection, MEM_EXTENDED_PARAMETER
/// *ExtendedParameters, ULONG ParameterCount)` (D838): `VirtualAlloc2`
/// without executable protections, which are `ERROR_INVALID_PARAMETER`
/// (Learn; native run 48995863837).
#[unsafe(no_mangle)]
pub extern "system" fn VirtualAlloc2FromApp(
    process: Handle,
    at: GuestPtr<u8>,
    size: usize,
    kind: u32,
    protect: u32,
    parameters: GuestPtr<ExtendedParameter>,
    count: u32,
) -> GuestPtr<u8> {
    const EXECUTE: u32 = PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    if protect & EXECUTE != 0 {
        answer::set_last(Win32::INVALID_PARAMETER);
        return GuestPtr::null();
    }
    VirtualAlloc2(process, at, size, kind, protect, parameters, count)
}

/// `BOOL VirtualFreeEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize, DWORD dwFreeType)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualFreeEx(process: Handle, at: GuestPtr<u8>, size: usize, kind: u32) -> u32 {
    if kind & MEM_RELEASE != 0 && size != 0 {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    boolean(release(process, at, size, kind).map_err(of_status))
}

/// `BOOL VirtualFree(LPVOID lpAddress, SIZE_T dwSize, DWORD dwFreeType)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualFree(at: GuestPtr<u8>, size: usize, kind: u32) -> u32 {
    VirtualFreeEx(THIS_PROCESS, at, size, kind)
}

/// A fiber's stack (fiber.rs, D795): addresses, all but the lowest page of
/// them committed read-write, as a thread's stack is. Released when dropped,
/// until [`into_base`](Stack::into_base).
pub(crate) struct Stack {
    base: GuestPtr<u8>,
    size: usize,
}

impl Stack {
    pub fn new(reserve: usize) -> R<Stack> {
        let base = allocate(THIS_PROCESS, GuestPtr::null(), reserve, MEM_RESERVE, PAGE_READWRITE).map_err(of_status)?;
        let stack = Stack { base, size: reserve };
        allocate(THIS_PROCESS, stack.limit(), reserve - PAGE, MEM_COMMIT, PAGE_READWRITE).map_err(of_status)?;
        Ok(stack)
    }

    /// The stack whose lowest address is `base`, taken back to be released.
    pub fn from_base(base: GuestPtr<u8>) -> Stack {
        Stack { base, size: 0 }
    }

    /// The lowest address that is committed.
    pub fn limit(&self) -> GuestPtr<u8> {
        self.base.add(PAGE)
    }

    /// The end, where the stack starts.
    pub fn top(&self) -> GuestPtr<u8> {
        self.base.add(self.size)
    }

    /// Leave the stack to who runs on it: its lowest address.
    pub fn into_base(self) -> GuestPtr<u8> {
        let base = self.base;
        core::mem::forget(self);
        base
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        let _ = release(THIS_PROCESS, self.base, 0, MEM_RELEASE);
    }
}

/// `BOOL VirtualProtectEx(HANDLE hProcess, LPVOID lpAddress, SIZE_T dwSize,
/// DWORD flNewProtect, PDWORD lpflOldProtect)`: no bytes are
/// `ERROR_INVALID_PARAMETER` (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn VirtualProtectEx(
    process: Handle,
    at: GuestPtr<u8>,
    size: usize,
    new: u32,
    old: GuestPtr<u32>,
) -> u32 {
    if old.is_null() {
        return boolean(Err(NOACCESS));
    }
    if size == 0 {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let (mut base, mut size) = (at, size);
    let s = imports::NtProtectVirtualMemory(process, GuestPtr::of(&mut base), GuestPtr::of(&mut size), new, old);
    boolean(check(s))
}

/// `BOOL VirtualProtect(LPVOID lpAddress, SIZE_T dwSize, DWORD flNewProtect, PDWORD lpflOldProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualProtect(at: GuestPtr<u8>, size: usize, new: u32, old: GuestPtr<u32>) -> u32 {
    VirtualProtectEx(THIS_PROCESS, at, size, new, old)
}

/// 0, or `(UINT)-1` with the last error from the status.
fn watched(s: NtStatus) -> u32 {
    or(check(s).map(|()| 0), u32::MAX)
}

/// `UINT GetWriteWatch(DWORD dwFlags, PVOID lpBaseAddress, SIZE_T
/// dwRegionSize, PVOID *lpAddresses, ULONG_PTR *lpdwCount, LPDWORD
/// lpdwGranularity)` (D730): 0, or `(UINT)-1` with the last error from the
/// status (87 for the parameter statuses, 998 for an access violation; r1
/// `gw-*`).
#[unsafe(no_mangle)]
pub extern "system" fn GetWriteWatch(
    flags: u32,
    base: GuestPtr<u8>,
    size: usize,
    addresses: GuestPtr<GuestPtr<u8>>,
    count: GuestPtr<usize>,
    granularity: GuestPtr<u32>,
) -> u32 {
    watched(imports::NtGetWriteWatch(THIS_PROCESS, flags, base, size, addresses, count, granularity))
}

/// `UINT ResetWriteWatch(LPVOID lpBaseAddress, SIZE_T dwRegionSize)`
/// (D730): 0, or `(UINT)-1` with the last error (r1 `rw-*`).
#[unsafe(no_mangle)]
pub extern "system" fn ResetWriteWatch(base: GuestPtr<u8>, size: usize) -> u32 {
    watched(imports::NtResetWriteWatch(THIS_PROCESS, base, size))
}

/// `SIZE_T VirtualQueryEx(HANDLE hProcess, LPCVOID lpAddress,
/// PMEMORY_BASIC_INFORMATION lpBuffer, SIZE_T dwLength)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualQueryEx(
    process: Handle,
    at: GuestPtr<u8>,
    info: GuestPtr<MemoryBasicInformation>,
    length: usize,
) -> usize {
    let mut written = 0usize;
    let s = imports::NtQueryVirtualMemory(
        process,
        at,
        MEMORY_BASIC_INFORMATION,
        info.cast(),
        length,
        GuestPtr::of(&mut written),
    );
    or(check(s).map(|()| written), 0)
}

/// `SIZE_T VirtualQuery(LPCVOID lpAddress, PMEMORY_BASIC_INFORMATION lpBuffer, SIZE_T dwLength)`
#[unsafe(no_mangle)]
pub extern "system" fn VirtualQuery(at: GuestPtr<u8>, info: GuestPtr<MemoryBasicInformation>, length: usize) -> usize {
    VirtualQueryEx(THIS_PROCESS, at, info, length)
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
pub extern "system" fn VirtualLock(at: GuestPtr<u8>, size: usize) -> u32 {
    boolean(crate::residency::lock(true, at, size))
}

/// `BOOL VirtualUnlock(LPVOID lpAddress, SIZE_T dwSize)` (D1111): one call
/// unlocks a page however often it was locked, and a range with a page that
/// is not locked is `ERROR_NOT_LOCKED` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn VirtualUnlock(at: GuestPtr<u8>, size: usize) -> u32 {
    boolean(crate::residency::lock(false, at, size))
}

// ------------------------------------------------------------ heaps

/// `HANDLE GetProcessHeap(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessHeap() -> HeapHandle {
    process_heap()
}

/// `BOOL FreeEnvironmentStringsW(LPWCH penv)`: the process-heap block
/// `GetEnvironmentStringsW` made.
#[unsafe(no_mangle)]
pub extern "system" fn FreeEnvironmentStringsW(block: GuestPtr<u16>) -> u32 {
    HeapFree(process_heap(), 0, block.cast())
}

/// `BOOL FreeEnvironmentStringsA(LPCH penv)`: as the W form.
#[unsafe(no_mangle)]
pub extern "system" fn FreeEnvironmentStringsA(block: GuestPtr<u8>) -> u32 {
    HeapFree(process_heap(), 0, block)
}

/// `DWORD GetProcessHeaps(DWORD NumberOfHeaps, PHANDLE ProcessHeaps)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessHeaps(room: u32, heaps: GuestPtr<HeapHandle>) -> u32 {
    imports::RtlGetProcessHeaps(room, heaps)
}

/// `HEAP_GROWABLE`, `HEAP_ZERO_MEMORY`, `HEAP_REALLOC_IN_PLACE_ONLY`.
const HEAP_GROWABLE: u32 = 0x2;
const HEAP_ZERO_MEMORY: u32 = 0x8;
const HEAP_REALLOC_IN_PLACE_ONLY: u32 = 0x10;

/// `HANDLE HeapCreate(DWORD flOptions, SIZE_T dwInitialSize, SIZE_T dwMaximumSize)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapCreate(flags: u32, initial: usize, most: usize) -> HeapHandle {
    let flags = flags | if most == 0 { HEAP_GROWABLE } else { 0 };
    let heap = imports::RtlCreateHeap(flags, GuestPtr::null(), most, initial, GuestPtr::null(), GuestPtr::null());
    if heap.is_null() {
        answer::set_last(Win32::NOT_ENOUGH_MEMORY);
    }
    heap
}

/// `BOOL HeapDestroy(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapDestroy(heap: HeapHandle) -> u32 {
    boolean(if imports::RtlDestroyHeap(heap).is_null() { Ok(()) } else { Err(Win32::INVALID_HANDLE) })
}

/// `BOOL HeapFree(HANDLE hHeap, DWORD dwFlags, LPVOID lpMem)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapFree(heap: HeapHandle, flags: u32, block: GuestPtr<u8>) -> u32 {
    boolean(if imports::RtlFreeHeap(heap, flags, block) != 0 { Ok(()) } else { Err(Win32::INVALID_PARAMETER) })
}

/// `BOOL HeapValidate(HANDLE hHeap, DWORD dwFlags, LPCVOID lpMem)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapValidate(heap: HeapHandle, flags: u32, block: GuestPtr<u8>) -> u32 {
    u32::from(imports::RtlValidateHeap(heap, flags, block))
}

/// `SIZE_T HeapCompact(HANDLE hHeap, DWORD dwFlags)`: the size of the largest
/// committed free block; nothing is coalesced (D48). A success leaves the last
/// error (D1416). 0 is a heap without one, with `ERROR_SUCCESS`, or a failure
/// (Learn): then `heap` is no heap, and the error says so (which error is
/// inferred: Windows raises an exception for NULL).
#[unsafe(no_mangle)]
pub extern "system" fn HeapCompact(heap: HeapHandle, flags: u32) -> usize {
    let largest = imports::RtlCompactHeap(heap, flags);
    if largest == 0 {
        let is_one = imports::RtlValidateHeap(heap, 0, GuestPtr::null()) != 0;
        answer::set_last(if is_one { Win32::SUCCESS } else { Win32::INVALID_HANDLE });
    }
    largest
}

/// `BOOL HeapLock(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapLock(heap: HeapHandle) -> u32 {
    u32::from(imports::RtlLockHeap(heap))
}

/// `BOOL HeapUnlock(HANDLE hHeap)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapUnlock(heap: HeapHandle) -> u32 {
    u32::from(imports::RtlUnlockHeap(heap))
}

/// A heap's lock, held by this thread until the value is dropped: no block of the
/// heap is freed or moved meanwhile. A thread may hold it twice.
struct HeldHeap(HeapHandle);

impl HeldHeap {
    /// `None` for what is no heap.
    fn new(heap: HeapHandle) -> Option<HeldHeap> {
        (imports::RtlLockHeap(heap) != 0).then(|| HeldHeap(heap))
    }
}

impl Drop for HeldHeap {
    fn drop(&mut self) {
        imports::RtlUnlockHeap(self.0);
    }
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
pub extern "system" fn HeapWalk(heap: HeapHandle, entry: GuestPtr<ProcessHeapEntry>) -> u32 {
    boolean(next_entry(heap, entry.read()).map(|next| next.tell(entry)).map_err(of_status))
}

/// An entry of a heap, and what of a block is a moveable one's prefix.
struct Walked {
    entry: RtlHeapWalkEntry,
    prefix: usize,
}

/// The entry after `from`.
fn next_entry(heap: HeapHandle, from: ProcessHeapEntry) -> N<Walked> {
    let mut entry = RtlHeapWalkEntry { data_address: from.data, ..Default::default() };
    if from.data != 0 {
        if from.flags & ProcessHeapEntry::REGION != 0 {
            entry.flags = RtlHeapWalkEntry::SEGMENT;
        } else if from.flags & ProcessHeapEntry::UNCOMMITTED_RANGE != 0 {
            entry.flags = RtlHeapWalkEntry::UNCOMMITTED_RANGE;
        }
    }
    let of_process = heap == process_heap();
    // Held over the looks at the blocks' prefixes.
    let _held = HeldHeap::new(heap);
    if entry.flags == 0
        && of_process
        && let Some(Local::Moveable(block)) = Local::find(HLocal::new(from.data))
    {
        entry.data_address = block.0.arg();
    }
    answer::success(imports::RtlWalkHeap(heap, GuestPtr::of(&mut entry)))?;
    let moveable = of_process
        && entry.flags == RtlHeapWalkEntry::BUSY
        && entry.data_size as usize >= PREFIX
        && Moveable(GuestPtr::new(wide(entry.data_address))).is_one();
    Ok(Walked { entry, prefix: if moveable { PREFIX } else { 0 } })
}

impl Walked {
    /// Write it as `HeapWalk` does.
    fn tell(&self, to: GuestPtr<ProcessHeapEntry>) {
        let e = &self.entry;
        let flags = match e.flags {
            RtlHeapWalkEntry::SEGMENT => ProcessHeapEntry::REGION,
            RtlHeapWalkEntry::UNCOMMITTED_RANGE => ProcessHeapEntry::UNCOMMITTED_RANGE,
            RtlHeapWalkEntry::BUSY => ProcessHeapEntry::BUSY,
            _ => 0,
        };
        let size = if flags == ProcessHeapEntry::REGION {
            (e.first_entry - e.data_address) as usize
        } else {
            e.data_size as usize - self.prefix
        };
        let of_blocks = flags & (ProcessHeapEntry::REGION | ProcessHeapEntry::UNCOMMITTED_RANGE) == 0;
        field!(to, ProcessHeapEntry.data).write(narrow(wide(e.data_address) + self.prefix as u64));
        // A DWORD: a larger block or range is 0xFFFFFFFF (inferred).
        field!(to, ProcessHeapEntry.cb_data).write(u32::try_from(size).unwrap_or(u32::MAX));
        field!(to, ProcessHeapEntry.cb_overhead).write(e.overhead_bytes.saturating_add(self.prefix as u8));
        field!(to, ProcessHeapEntry.region_index).write(if of_blocks { e.segment_index } else { 0 });
        field!(to, ProcessHeapEntry.flags).write(flags);
        if !of_blocks {
            field!(to, ProcessHeapEntry.committed_size).write(e.committed_size);
            field!(to, ProcessHeapEntry.uncommitted_size).write(e.uncommitted_size);
            field!(to, ProcessHeapEntry.first_block).write(e.first_entry);
            field!(to, ProcessHeapEntry.last_block).write(e.last_entry);
        } else if flags == ProcessHeapEntry::BUSY {
            // Block.dwReserved, the three DWORDs after hMem's pointer.
            let handle = field!(to, ProcessHeapEntry.committed_size).cast::<HLocal>();
            GuestSlice::new(handle.add(1).cast::<u32>(), 3).fill(0);
        }
    }
}

/// `BOOL HeapQueryInformation(HANDLE HeapHandle, HEAP_INFORMATION_CLASS HeapInformationClass,
/// PVOID HeapInformation, SIZE_T HeapInformationLength, PSIZE_T ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapQueryInformation(
    heap: HeapHandle,
    class: u32,
    info: GuestPtr<u8>,
    length: usize,
    needed: GuestPtr<usize>,
) -> u32 {
    boolean(check(imports::RtlQueryHeapInformation(heap, class, info, length, needed)))
}

/// `BOOL HeapSetInformation(HANDLE HeapHandle, HEAP_INFORMATION_CLASS HeapInformationClass,
/// PVOID HeapInformation, SIZE_T HeapInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn HeapSetInformation(heap: HeapHandle, class: u32, info: GuestPtr<u8>, length: usize) -> u32 {
    boolean(check(imports::RtlSetHeapInformation(heap, class, info, length)))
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
    /// `Local::find` finds it by address, so it stays an in-heap layout reached
    /// by field projections, not an owner.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct MoveablePrefix {
        magic: u64 = 0,
        locks: u32 = 8,
        /// `LMEM_DISCARDED` for a block of no bytes (it has one, a zero, so
        /// that no other block starts at its handle), and `GMEM_DISCARDABLE`.
        state: u32 = 12,
    }
}

const PREFIX: usize = size_of::<MoveablePrefix>();
const MOVEABLE_MAGIC: u64 = 0x4D57_4C4D_4F56_4531; // "MWLMOVE1"

impl HLocal {
    fn at(block: GuestPtr<u8>) -> HLocal {
        HLocal::new(block.arg())
    }

    fn address(self) -> GuestPtr<u8> {
        GuestPtr::new(self.wide())
    }
}

/// A moveable block, by its prefix. The process's heap is held while one is used.
#[derive(Clone, Copy)]
struct Moveable(GuestPtr<MoveablePrefix>);

impl Moveable {
    fn is_one(self) -> bool {
        field!(self.0, MoveablePrefix.magic).read() == MOVEABLE_MAGIC
    }

    fn handle(self) -> HLocal {
        HLocal::at(self.0.add(1).cast())
    }

    fn locks(self) -> u32 {
        field!(self.0, MoveablePrefix.locks).read()
    }

    fn set_locks(self, n: u32) {
        field!(self.0, MoveablePrefix.locks).write(n);
    }

    fn state(self) -> u32 {
        field!(self.0, MoveablePrefix.state).read()
    }

    fn set_state(self, state: u32) {
        field!(self.0, MoveablePrefix.state).write(state);
    }

    fn is_discarded(self) -> bool {
        self.state() & LMEM_DISCARDED != 0
    }

    /// The block has no bytes.
    fn discard(self) {
        self.handle().address().write(0);
        self.set_state(self.state() | LMEM_DISCARDED);
    }

    /// The block has some.
    fn fill(self) {
        self.set_state(self.state() & !LMEM_DISCARDED);
    }
}

/// What an `HLOCAL` is.
#[derive(Clone, Copy)]
enum Local {
    Fixed(GuestPtr<u8>),
    Moveable(Moveable),
}

/// The size of a block of the process's heap.
fn heap_size(block: GuestPtr<u8>) -> Option<usize> {
    let n = imports::RtlSizeHeap(process_heap(), 0, block);
    (n != usize::MAX).then_some(n)
}

impl Local {
    /// The block `h` names. The process's heap is held.
    fn find(h: HLocal) -> Option<Local> {
        if h.is_null() || !h.wide().is_multiple_of(8) {
            return None;
        }
        if heap_size(h.address()).is_some() {
            return Some(Local::Fixed(h.address()));
        }
        let block = GuestPtr::<u8>::new(h.wide().checked_sub(PREFIX as u64)?);
        let moveable = Moveable(block.cast());
        (heap_size(block).is_some_and(|n| n >= PREFIX) && moveable.is_one()).then_some(Local::Moveable(moveable))
    }

    /// The block, or `ERROR_INVALID_HANDLE`.
    fn of(h: HLocal) -> R<Local> {
        Local::find(h).ok_or(Win32::INVALID_HANDLE)
    }

    /// The heap's block, whose first bytes a prefix may be, and how many those are.
    fn block(self) -> (GuestPtr<u8>, usize) {
        match self {
            Local::Fixed(p) => (p, 0),
            Local::Moveable(m) => (m.0.cast(), PREFIX),
        }
    }
}

/// Is `at` in one of the regions of the process's heap, which is held? A region is an
/// allocation of its own, and the heap's walk goes on from one that is its, without a
/// look at the others' blocks.
fn in_heap(at: GuestPtr<u8>) -> bool {
    let mut m = MemoryBasicInformation::default();
    let (to, size) = (GuestPtr::of(&mut m).cast(), size_of::<MemoryBasicInformation>());
    if !imports::NtQueryVirtualMemory(CURRENT_PROCESS, at, 0, to, size, GuestPtr::null()).is_success() {
        return false;
    }
    let mut e =
        RtlHeapWalkEntry { data_address: m.allocation_base, flags: RtlHeapWalkEntry::SEGMENT, ..Default::default() };
    m.allocation_base != 0 && imports::RtlWalkHeap(process_heap(), GuestPtr::of(&mut e)).is_success()
}

/// The two families, where they differ (native runs r2 and 52289337856).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Local,
    Global,
}

impl Kind {
    /// The bytes a fixed block has at least.
    fn least(self, flags: u32) -> usize {
        if self == Kind::Global && flags & LMEM_MOVEABLE == 0 { 1 } else { 0 }
    }

    /// The flag that tells of a block that may be discarded.
    fn discardable(self) -> u32 {
        match self {
            Kind::Local => LMEM_DISCARDABLE,
            Kind::Global => GMEM_DISCARDABLE,
        }
    }

    /// What unlocking a block that has no lock count says.
    fn unlock_fixed(self) -> R<()> {
        match self {
            Kind::Local => Err(NOT_LOCKED),
            Kind::Global => Ok(()),
        }
    }
}

/// kernelbase's own way to the blocks that the program frees with `LocalFree`
/// (D682 item 1).
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalMem;

impl Family for LocalMem {
    const NAME: &'static str = "LocalBlock";
    const ZEROED: u32 = LMEM_ZEROINIT;
    fn allocate(flags: u32, len: u64) -> u64 {
        usize::try_from(len).map_or(0, |n| handle(allocate_local(flags, n)).wide())
    }
    fn reallocate(block: u64, flags: u32, len: u64) -> u64 {
        usize::try_from(len).map_or(0, |n| handle(resize(HLocal::from_wide(block), n, flags)).wide())
    }
    fn free(block: u64) {
        let _ = free(HLocal::from_wide(block));
    }
}

pub type LocalBlock = Block<LocalMem>;

/// The handle, or NULL with the error set.
fn handle(r: R<HLocal>) -> HLocal {
    or(r, HLocal::NULL)
}

/// `HEAP_ZERO_MEMORY` if the flags ask for it.
fn zeroed(flags: u32) -> u32 {
    if flags & LMEM_ZEROINIT != 0 { HEAP_ZERO_MEMORY } else { 0 }
}

/// A moveable block of no bytes is a discarded one (Learn; native run r2): its
/// size is 0 and it cannot be locked. A fixed one is a block of no bytes. The flag
/// 0x8000 is `ERROR_INVALID_PARAMETER` (`GlobalAlloc`: native run 52289337856;
/// `LocalAlloc`: inferred).
fn allocate_local(flags: u32, size: usize) -> R<HLocal> {
    if flags & LMEM_INVALID_HANDLE != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let moveable = flags & LMEM_MOVEABLE != 0;
    let bytes = if moveable { size.max(1).checked_add(PREFIX) } else { Some(size) };
    let block = bytes.map_or(GuestPtr::null(), |n| imports::RtlAllocateHeap(process_heap(), zeroed(flags), n));
    if block.is_null() {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    if !moveable {
        return Ok(HLocal::at(block));
    }
    let m = Moveable(block.cast());
    m.0.write(MoveablePrefix { magic: MOVEABLE_MAGIC, locks: 0, state: flags & GMEM_DISCARDABLE });
    if size == 0 {
        m.discard();
    }
    Ok(m.handle())
}

fn free(h: HLocal) -> R<()> {
    if h.is_null() {
        return Ok(());
    }
    let _held = HeldHeap::new(process_heap());
    let local = Local::of(h)?;
    if let Local::Moveable(m) = local {
        field!(m.0, MoveablePrefix.magic).write(0);
    }
    imports::RtlFreeHeap(process_heap(), 0, local.block().0);
    Ok(())
}

fn resize(h: HLocal, size: usize, flags: u32) -> R<HLocal> {
    // Over the look at the lock count and the move, so that no other thread locks a
    // block that then goes.
    let _held = HeldHeap::new(process_heap());
    let local = Local::of(h)?;
    if flags & LMEM_MODIFY != 0 {
        if let Local::Moveable(m) = local {
            m.set_state(m.state() & !GMEM_DISCARDABLE | flags & GMEM_DISCARDABLE);
        }
        return Ok(h);
    }
    let resized =
        |flags: u32, block: GuestPtr<u8>, n: usize| imports::RtlReAllocateHeap(process_heap(), flags, block, n);
    // GlobalDiscard and LocalDiscard: the handle stays (Learn). A locked block is not
    // discarded, and the last error does not say so (native run 52289337856).
    if let Local::Moveable(m) = local
        && size == 0
        && flags & LMEM_MOVEABLE != 0
    {
        if m.locks() != 0 {
            return Ok(HLocal::NULL);
        }
        // That the memory stays when it cannot be given back does no harm.
        resized(HEAP_REALLOC_IN_PLACE_ONLY, m.0.cast(), PREFIX + 1);
        m.discard();
        return Ok(h);
    }
    let in_place = flags & LMEM_MOVEABLE == 0
        && match local {
            Local::Fixed(_) => true,
            // A locked moveable block stays where it is.
            Local::Moveable(m) => m.locks() != 0,
        };
    let (block, extra) = local.block();
    let how = zeroed(flags) | if in_place { HEAP_REALLOC_IN_PLACE_ONLY } else { 0 };
    let block = size.max(1).checked_add(extra).map_or(GuestPtr::null(), |n| resized(how, block, n));
    if block.is_null() {
        return Err(Win32::NOT_ENOUGH_MEMORY);
    }
    if extra == 0 {
        return Ok(HLocal::at(block));
    }
    let m = Moveable(block.cast());
    m.fill();
    Ok(m.handle())
}

fn size_of_local(h: HLocal) -> R<usize> {
    let _held = HeldHeap::new(process_heap());
    Ok(match Local::of(h)? {
        Local::Fixed(p) => heap_size(p).unwrap_or(0),
        Local::Moveable(m) if m.is_discarded() => 0,
        Local::Moveable(m) => heap_size(m.0.cast()).map_or(0, |n| n - PREFIX),
    })
}

/// The block's address, which is its handle; so is every address that is none of the
/// heap's, the way Windows takes what is not a moveable block's handle for a fixed
/// block (native run 52289337856, also for NULL). Only what was a block and is freed
/// is an invalid handle.
fn lock(h: HLocal) -> R<GuestPtr<u8>> {
    if h.is_null() {
        return Ok(GuestPtr::null());
    }
    let _held = HeldHeap::new(process_heap());
    match Local::find(h) {
        Some(Local::Moveable(m)) if m.is_discarded() => return Err(DISCARDED),
        Some(Local::Moveable(m)) => m.set_locks((m.locks() + 1).min(LMEM_LOCKCOUNT)),
        Some(Local::Fixed(_)) => {}
        None if in_heap(h.address()) => return Err(Win32::INVALID_HANDLE),
        None => {}
    }
    Ok(h.address())
}

/// `Ok` while the block is still locked; `NO_ERROR` when the count reaches
/// 0, and `ERROR_NOT_LOCKED` when it was not locked.
fn unlock(h: HLocal, kind: Kind) -> R<()> {
    if h.is_null() {
        return kind.unlock_fixed();
    }
    let _held = HeldHeap::new(process_heap());
    match Local::find(h) {
        Some(Local::Moveable(m)) => match m.locks() {
            0 => Err(NOT_LOCKED),
            n => {
                m.set_locks(n - 1);
                if n > 1 { Ok(()) } else { Err(Win32::SUCCESS) }
            }
        },
        None if in_heap(h.address()) => Err(Win32::INVALID_HANDLE),
        Some(Local::Fixed(_)) | None => kind.unlock_fixed(),
    }
}

/// The lock count, and what the block is.
fn flags_of(h: HLocal, kind: Kind) -> R<u32> {
    if h.is_null() {
        return Err(NOACCESS);
    }
    let _held = HeldHeap::new(process_heap());
    Ok(match Local::of(h)? {
        Local::Fixed(_) => 0,
        Local::Moveable(m) => {
            let may = if m.state() & GMEM_DISCARDABLE != 0 { kind.discardable() } else { 0 };
            m.locks() | m.state() & LMEM_DISCARDED | may
        }
    })
}

macro_rules! local_family {
    ($kind:ident: $alloc:ident, $free:ident, $realloc:ident, $size:ident, $lock:ident, $unlock:ident, $flags:ident, $handle:ident) => {
        /// `HLOCAL LocalAlloc(UINT uFlags, SIZE_T uBytes)` (and the `Global`
        /// twin, whose fixed blocks have at least one byte: native run r2)
        #[unsafe(no_mangle)]
        pub extern "system" fn $alloc(flags: u32, size: usize) -> HLocal {
            handle(allocate_local(flags, size.max(Kind::$kind.least(flags))))
        }
        /// `HLOCAL LocalFree(HLOCAL hMem)`: NULL on success.
        #[unsafe(no_mangle)]
        pub extern "system" fn $free(h: HLocal) -> HLocal {
            or(free(h).map(|()| HLocal::NULL), h)
        }
        /// `HLOCAL LocalReAlloc(HLOCAL hMem, SIZE_T uBytes, UINT uFlags)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $realloc(h: HLocal, size: usize, flags: u32) -> HLocal {
            handle(resize(h, size, flags))
        }
        /// `SIZE_T LocalSize(HLOCAL hMem)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $size(h: HLocal) -> usize {
            or(size_of_local(h), 0)
        }
        /// `LPVOID LocalLock(HLOCAL hMem)`: the handle is the address.
        #[unsafe(no_mangle)]
        pub extern "system" fn $lock(h: HLocal) -> GuestPtr<u8> {
            or(lock(h), GuestPtr::null())
        }
        /// `BOOL LocalUnlock(HLOCAL hMem)`
        #[unsafe(no_mangle)]
        pub extern "system" fn $unlock(h: HLocal) -> u32 {
            boolean(unlock(h, Kind::$kind))
        }
        /// `UINT LocalFlags(HLOCAL hMem)`: the lock count, and whether the
        /// block is discarded or may be. Only a program discards one.
        #[unsafe(no_mangle)]
        pub extern "system" fn $flags(h: HLocal) -> u32 {
            or(flags_of(h, Kind::$kind), LMEM_INVALID_HANDLE)
        }
        /// `HLOCAL LocalHandle(LPCVOID pMem)`: the address is the handle.
        #[unsafe(no_mangle)]
        pub extern "system" fn $handle(p: GuestPtr<u8>) -> HLocal {
            let _held = HeldHeap::new(process_heap());
            handle(Local::of(HLocal::at(p)).map(|_| HLocal::at(p)))
        }
    };
}

local_family!(Local: LocalAlloc, LocalFree, LocalReAlloc, LocalSize, LocalLock, LocalUnlock, LocalFlags, LocalHandle);
local_family!(
    Global: GlobalAlloc,
    GlobalFree,
    GlobalReAlloc,
    GlobalSize,
    GlobalLock,
    GlobalUnlock,
    GlobalFlags,
    GlobalHandle
);

/// What the obsolete functions say is free.
const FREE: usize = 0x10_0000;

/// `SIZE_T LocalCompact(UINT uMinFree)`: obsolete; as if all were free.
#[unsafe(no_mangle)]
pub extern "system" fn LocalCompact(_least: u32) -> usize {
    FREE
}

/// `SIZE_T LocalShrink(HLOCAL hMem, UINT cbNewSize)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn LocalShrink(_h: HLocal, _size: u32) -> usize {
    FREE
}

/// `SIZE_T GlobalCompact(DWORD dwMinFree)`: obsolete.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalCompact(_least: u32) -> usize {
    FREE
}

/// `void GlobalFix(HGLOBAL hMem)`: obsolete, it counts as `GlobalLock` does (run B30).
#[unsafe(no_mangle)]
pub extern "system" fn GlobalFix(h: HLocal) {
    GlobalLock(h);
}

/// `void GlobalUnfix(HGLOBAL hMem)`: obsolete, `GlobalUnlock`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalUnfix(h: HLocal) {
    GlobalUnlock(h);
}

/// `LPVOID GlobalWire(HGLOBAL hMem)`: obsolete, `GlobalLock`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalWire(h: HLocal) -> GuestPtr<u8> {
    GlobalLock(h)
}

/// `BOOL GlobalUnWire(HGLOBAL hMem)`: obsolete, `GlobalUnlock`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalUnWire(h: HLocal) -> u32 {
    GlobalUnlock(h)
}

// ------------------------------------------------------------ how much memory there is

/// The machine's memory and a program's addresses, in bytes. The guest is the
/// machine's only user (D58), so all of it is available.
pub(crate) struct Memory {
    pub physical: u64,
    pub addresses: u64,
}

impl Memory {
    pub fn ask() -> N<Memory> {
        const SYSTEM_BASIC_INFORMATION: u32 = 0;
        let mut b = SystemBasicInformation::default();
        let length = size_of::<SystemBasicInformation>() as u32;
        answer::success(imports::NtQuerySystemInformation(
            SYSTEM_BASIC_INFORMATION,
            GuestPtr::of(&mut b).cast(),
            length,
            GuestPtr::null(),
        ))?;
        Ok(Memory {
            physical: u64::from(b.page_size) * u64::from(b.number_of_physical_pages),
            addresses: wide(b.maximum_user_mode_address - b.minimum_user_mode_address + 1),
        })
    }
}

/// `SIZE_T GetLargePageMinimum(void)`: `KUSER_SHARED_DATA.LargePageMinimum`,
/// widened. Windows' function reading that field is inferred (its
/// documented result is the field's meaning: 0 when large pages are not
/// supported); minwine keeps the field 0, having no large pages (D595), so
/// a caller does not ask for `MEM_LARGE_PAGES`.
#[unsafe(no_mangle)]
pub extern "system" fn GetLargePageMinimum() -> usize {
    field!(ptr::kuser_shared_data(), KuserSharedData.large_page_minimum).read() as usize
}

/// `BOOL GlobalMemoryStatusEx(LPMEMORYSTATUSEX lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GlobalMemoryStatusEx(to: GuestPtr<MemoryStatusEx>) -> u32 {
    if field!(to, MemoryStatusEx.length).read() != size_of::<MemoryStatusEx>() as u32 {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    boolean(Memory::ask().map_err(of_status).map(|m| {
        // Field by field after the caller's `dwLength`, which stays unwritten.
        field!(to, MemoryStatusEx.memory_load).write(0);
        field!(to, MemoryStatusEx.total_phys).write(m.physical);
        field!(to, MemoryStatusEx.avail_phys).write(m.physical);
        field!(to, MemoryStatusEx.total_page_file).write(m.physical);
        field!(to, MemoryStatusEx.avail_page_file).write(m.physical);
        field!(to, MemoryStatusEx.total_virtual).write(m.addresses);
        field!(to, MemoryStatusEx.avail_virtual).write(m.addresses);
        field!(to, MemoryStatusEx.avail_extended_virtual).write(0);
    }))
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
pub extern "system" fn GetPhysicallyInstalledSystemMemory(kilobytes: GuestPtr<u64>) -> u32 {
    const GIB: u64 = 1 << 30;
    boolean(given(kilobytes).and_then(|to| {
        let m = Memory::ask().map_err(of_status)?;
        to.write(m.physical.div_ceil(GIB) * GIB / 1024);
        Ok(())
    }))
}

/// `void GlobalMemoryStatus(LPMEMORYSTATUS lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GlobalMemoryStatus(to: GuestPtr<MemoryStatus>) {
    let Ok(m) = Memory::ask() else { return };
    // 32-bit code has 32-bit fields (Learn): a 2 GB process is told of no
    // more than 2 GB, and one with a larger space -1 for what does not fit.
    let most = match usize::BITS {
        32 if m.addresses < 1 << 31 => 0x7FFF_FFFF,
        32 => u64::from(u32::MAX),
        _ => u64::MAX,
    };
    let physical = narrow(m.physical.min(most));
    // It sets `dwLength` itself.
    field!(to, MemoryStatus.length).write(size_of::<MemoryStatus>() as u32);
    field!(to, MemoryStatus.memory_load).write(0);
    field!(to, MemoryStatus.total_phys).write(physical);
    field!(to, MemoryStatus.avail_phys).write(physical);
    field!(to, MemoryStatus.total_page_file).write(physical);
    field!(to, MemoryStatus.avail_page_file).write(physical);
    field!(to, MemoryStatus.total_virtual).write(narrow(m.addresses));
    field!(to, MemoryStatus.avail_virtual).write(narrow(m.addresses));
}

// ------------------------------------------------------------ memory resource notifications (D907)

/// `SYNCHRONIZE | EVENT_QUERY_STATE`: the rights a notification handle has
/// (inferred: Windows' handle is to a kernel event the caller only waits
/// on and queries).
const NOTIFICATION_ACCESS: u32 = 0x0010_0001;

/// `LowMemoryResourceNotification`, `HighMemoryResourceNotification`.
const LOW_MEMORY: u32 = 0;
const HIGH_MEMORY: u32 = 1;

/// Is there little memory, or for `HIGH_MEMORY` much? The levels are those Windows long
/// documented for `CreateMemoryResourceNotification` (no longer on its
/// Learn page, so inferred): low below about 32 MB per 4 GB of memory, at
/// most 64 MB; high at three times that. minwine's available memory is
/// all of it (`GlobalMemoryStatusEx`, D58), so it does not change while
/// the process runs.
fn memory_condition(kind: u32) -> N<bool> {
    const MB: u64 = 1 << 20;
    let available = Memory::ask()?.physical;
    let low = (32 * MB * available.div_ceil(4 << 30)).clamp(32 * MB, 64 * MB);
    Ok(if kind == LOW_MEMORY { available < low } else { available >= 3 * low })
}

/// `HANDLE CreateMemoryResourceNotification(MEMORY_RESOURCE_NOTIFICATION_TYPE
/// NotificationType)` (D907): an event of this process, signaled while the
/// condition holds, waitable and queryable as Learn's object is. A type
/// other than `LowMemoryResourceNotification` (0) and
/// `HighMemoryResourceNotification` (1) is NULL with
/// `ERROR_INVALID_PARAMETER` (native run 52289337856). Windows' object is a system-wide
/// event; minwine's memory figures are fixed (`memory_condition`), so the
/// state set at creation is the state for the process's life (`limit
/// memory-notification`).
#[unsafe(no_mangle)]
pub extern "system" fn CreateMemoryResourceNotification(kind: u32) -> Handle {
    /// A manual-reset event: a wait does not clear it.
    const NOTIFICATION_EVENT: u32 = 0;
    let create = || {
        let signaled = memory_condition(kind)?;
        let mut event = Handle::NULL;
        answer::success(imports::NtCreateEvent(
            GuestPtr::of(&mut event),
            NOTIFICATION_ACCESS,
            GuestPtr::null(),
            NOTIFICATION_EVENT,
            u8::from(signaled),
        ))?;
        Ok(event)
    };
    or_null(if kind > HIGH_MEMORY { Err(Win32::INVALID_PARAMETER) } else { create().map_err(of_status) })
}

/// `BOOL QueryMemoryResourceNotification(HANDLE ResourceNotificationHandle,
/// PBOOL ResourceState)` (D907): the event's state (`NtQueryEvent`), as
/// Learn describes; a handle that is not an event fails with the query's
/// error, a NULL handle or `ResourceState` is `ERROR_INVALID_PARAMETER` (native run
/// 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn QueryMemoryResourceNotification(event: Handle, state: GuestPtr<u32>) -> u32 {
    const EVENT_BASIC_INFORMATION: u32 = 0;
    if event.is_null() || state.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let mut info = EventBasicInformation::default();
    let length = size_of::<EventBasicInformation>() as u32;
    let to = GuestPtr::of(&mut info).cast();
    let s = imports::NtQueryEvent(event, EVENT_BASIC_INFORMATION, to, length, GuestPtr::null());
    boolean(check(s).map(|()| state.write(u32::from(info.event_state != 0))))
}

// ------------------------------------------------------------ IsBad*Ptr

const READABLE: [u32; 6] =
    [PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY, PAGE_EXECUTE_READWRITE];
const WRITABLE: [u32; 4] = [PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY];

/// Is a page among the `n` bytes at `p` not committed with a protection in `ok`, or a
/// guard page (native run 52289337856; minwine has none yet, D36)? No bytes are
/// never bad.
fn is_bad(p: GuestPtr<u8>, n: usize, ok: &[u32]) -> bool {
    if n == 0 {
        return false;
    }
    let first = p.arg() as usize;
    let Some(last) = first.checked_add(n - 1) else { return true };
    if p.is_null() {
        return true;
    }
    let mut at = first & !(PAGE - 1);
    loop {
        let mut m = MemoryBasicInformation::default();
        let asked = imports::NtQueryVirtualMemory(
            THIS_PROCESS,
            GuestPtr::new(at as u64),
            MEMORY_BASIC_INFORMATION,
            GuestPtr::of(&mut m).cast(),
            size_of::<MemoryBasicInformation>(),
            GuestPtr::null(),
        );
        if !asked.is_success()
            || m.state != MEM_COMMIT
            || m.protect & PAGE_GUARD != 0
            || !ok.contains(&(m.protect & 0xFF))
        {
            return true;
        }
        match (m.base_address as usize).checked_add(m.region_size as usize) {
            Some(next) if next <= last => at = next,
            _ => return false,
        }
    }
}

/// `BOOL IsBadReadPtr(const VOID *lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadReadPtr(p: GuestPtr<u8>, n: usize) -> u32 {
    u32::from(is_bad(p, n, &READABLE))
}

/// `BOOL IsBadWritePtr(LPVOID lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadWritePtr(p: GuestPtr<u8>, n: usize) -> u32 {
    u32::from(is_bad(p, n, &WRITABLE))
}

/// `BOOL IsBadHugeReadPtr(const VOID *lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadHugeReadPtr(p: GuestPtr<u8>, n: usize) -> u32 {
    IsBadReadPtr(p, n)
}

/// `BOOL IsBadHugeWritePtr(LPVOID lp, UINT_PTR ucb)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadHugeWritePtr(p: GuestPtr<u8>, n: usize) -> u32 {
    IsBadWritePtr(p, n)
}

/// `BOOL IsBadCodePtr(FARPROC lpfn)`: can it be read? Nothing more is asked (native run
/// 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn IsBadCodePtr(p: GuestPtr<u8>) -> u32 {
    IsBadReadPtr(p, 1)
}

/// Is a page met before the text's NUL or its `most` characters that cannot be read?
/// The text is copied out by a call that fails where a page cannot be read, so
/// it may go while it is looked at.
fn is_bad_text<T: ptr::Pod + PartialEq + Default>(text: GuestPtr<T>, most: usize) -> bool {
    const PART: usize = 256;
    let width = size_of::<T>();
    let mut at = text;
    let mut left = most;
    while left != 0 {
        // The characters that end in this page; a character over its end is asked for alone.
        let in_page = (PAGE - (at.arg() as usize & (PAGE - 1))) / width;
        let n = in_page.clamp(1, PART).min(left);
        let mut part = [T::default(); PART];
        let bytes = n * width;
        if is_bad(at.cast(), bytes, &READABLE) {
            return true;
        }
        let to = GuestPtr::of(&mut part).cast();
        if !imports::NtReadVirtualMemory(THIS_PROCESS, at.cast(), to, bytes, GuestPtr::null()).is_success() {
            return true;
        }
        if part[..n].contains(&T::default()) {
            return false;
        }
        at = at.add(n);
        left -= n;
    }
    false
}

/// `BOOL IsBadStringPtrA(LPCSTR lpsz, UINT_PTR ucchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadStringPtrA(text: GuestPtr<u8>, most: usize) -> u32 {
    u32::from(is_bad_text(text, most))
}

/// `BOOL IsBadStringPtrW(LPCWSTR lpsz, UINT_PTR ucchMax)`
#[unsafe(no_mangle)]
pub extern "system" fn IsBadStringPtrW(text: GuestPtr<u16>, most: usize) -> u32 {
    u32::from(is_bad_text(text, most))
}
