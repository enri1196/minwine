//! Toolhelp snapshots (M9 Task 46 step 2, D738; processes and threads M11
//! slice 3a, D832), kernel32's own code as on Windows
//! (`api-ms-win-core-toolhelp` is hosted by kernel32). A snapshot is a
//! pagefile-backed section, as on Windows (inferred): a header (each list's
//! entry count and its enumeration's position), then the lists: the process's
//! heaps; `MODULEENTRY32W`s of its modules in load order, copied under
//! the loader lock; `PROCESSENTRY32W`s and `THREADENTRY32`s from
//! `NtQuerySystemInformation(SystemProcessInformation)`. The snapshot
//! handle is the section's, so `CloseHandle` frees it.
//!
//! Each list is gathered before the section is made, which so has room for it
//! whatever starts or ends meanwhile, and an entry is given to one caller only:
//! its enumeration's position goes on in one step (D1443).
//!
//! Native run 48995863837 (`toolhelp-*`): the process list starts with the
//! idle process (pid 0, `[System Process]`) and System (pid 4); the names
//! have no path; usage, heap, module id and flags are 0; `dwSize` must be
//! the structure's exactly (else `ERROR_BAD_LENGTH`, nothing written); the
//! end is `ERROR_NO_MORE_FILES`; any snapshot serves every enumeration (a
//! list it did not take is empty); flags 0 give a snapshot; a module
//! snapshot of a process that does not exist is `ERROR_INVALID_PARAMETER`,
//! and a process snapshot ignores the id; success leaves the last error.
//!
//! minwine does not read another process's loader list, heaps or threads:
//! a module or heap snapshot of another live process fails with
//! `ERROR_NOT_SUPPORTED` (`limit toolhelp-system`), and the thread list
//! holds this process's threads only (`limit process-list-other-threads`,
//! D832). A heap snapshot of this process lists its heaps; their blocks are
//! not part of a snapshot, as on Windows: `Heap32First` and `Heap32Next`
//! walk the live heap.

use alloc::vec::Vec;

use guest_common::field;
use nt_types::abi::{
    HeapEntry32, HeapList32, LdrDataTableEntry, ModuleEntry32A, ModuleEntry32W, Peb, PebLdrData, ProcessEntry32A,
    ProcessEntry32W, ProcessHeapEntry, SecurityAttributes, SystemProcessInformation, SystemThreadInformation,
    ThreadEntry32, UnicodeString,
};
use nt_types::{Ptr, narrow, wide, wide_s};

use crate::error::*;
use crate::handle::{FileHandle, Handle};
use crate::imports::{self, ProcessHeap};
use crate::nt::CURRENT_PROCESS;
use crate::owned::Owned;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};
use crate::text::{ACP, Bytes, empty, zeroed};

/// `TH32CS_SNAPHEAPLIST` and the other flags of a snapshot.
const SNAP_HEAPS: u32 = 0x1;
const SNAP_PROCESSES: u32 = 0x2;
const SNAP_THREADS: u32 = 0x4;
const SNAP_MODULES: u32 = 0x8;
const INHERIT: u32 = 0x8000_0000;

/// `INVALID_HANDLE_VALUE`, for no snapshot.
const NO_SNAPSHOT: Handle = Handle::from_wide(u64::MAX);

guest_common::handle_types! {
    /// A heap, by its handle: `th32HeapID`.
    HeapId;
}

/// The lists of a snapshot, in their order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Heaps,
    Modules,
    Processes,
    Threads,
}

/// What a snapshot's lists hold.
trait Entry: Pod {
    const LIST: List;
}

impl Entry for HeapId {
    const LIST: List = List::Heaps;
}
impl Entry for ModuleEntry32W {
    const LIST: List = List::Modules;
}
impl Entry for ProcessEntry32W {
    const LIST: List = List::Processes;
}
impl Entry for ThreadEntry32 {
    const LIST: List = List::Threads;
}

/// How long an entry of each list is.
const SIZES: [usize; 4] =
    [size_of::<HeapId>(), size_of::<ModuleEntry32W>(), size_of::<ProcessEntry32W>(), size_of::<ThreadEntry32>()];

/// The header: for each list how many entries it has, and which one an
/// enumeration gives next.
type Header = [[u32; 2]; SIZES.len()];

/// A snapshot's section, mapped until this drops.
struct View(GuestPtr<u8>);

impl Drop for View {
    fn drop(&mut self) {
        imports::UnmapViewOfFile(self.0);
    }
}

impl View {
    fn of(snapshot: Handle) -> R<View> {
        const FILE_MAP_ALL_ACCESS: u32 = 0xF001F;
        let at = imports::MapViewOfFile(snapshot, FILE_MAP_ALL_ACCESS, 0, 0, 0);
        if at.is_null() { Err(last()) } else { Ok(View(at)) }
    }

    /// A list's count, and the position of its enumeration.
    fn counters(&self, list: List) -> [GuestPtr<u32>; 2] {
        let at = self.0.cast::<u32>().add(2 * list as usize);
        [at, at.add(1)]
    }

    /// The entries of type `E`, after the lists before them.
    fn entries<E: Entry>(&self) -> GuestSlice<E> {
        let header: Header = self.0.cast().read();
        let before = &header[..E::LIST as usize];
        let at = before.iter().zip(SIZES).map(|(list, size)| list[0] as usize * size).sum::<usize>();
        GuestSlice::new(self.0.add(size_of::<Header>() + at).cast(), header[E::LIST as usize][0] as usize)
    }

    /// Put a list in, the ones before it being there.
    fn put<E: Entry>(&self, entries: &[E]) {
        let [count, next] = self.counters(E::LIST);
        count.write(entries.len() as u32);
        next.write(0);
        self.entries().copy_from(entries);
    }
}

/// The entry of `snapshot` that comes next, or the first one.
fn take<E: Entry>(snapshot: Handle, first: bool) -> R<E> {
    let view = View::of(snapshot)?;
    let entries = view.entries::<E>();
    let [_, next] = view.counters(E::LIST);
    loop {
        let index = if first { 0 } else { next.load() };
        if index as usize >= entries.len() {
            return Err(NO_MORE_FILES);
        }
        if first {
            next.store(1);
        } else if !next.compare_exchange(index, index + 1) {
            continue;
        }
        return Ok(entries.ptr().add(index as usize).read());
    }
}

/// The caller's structure, whose `dwSize` is right: ERROR_BAD_LENGTH if it is not.
/// It is written once nothing is held, and now probed, so that a bad one takes no
/// entry.
fn sized<T: Pod>(entry: GuestPtr<T>, right: impl FnOnce(GuestPtr<T>) -> bool) -> R<GuestPtr<T>> {
    if entry.is_null() || !right(entry) {
        return Err(BAD_LENGTH);
    }
    entry.probe_write();
    Ok(entry)
}

/// Is `dwSize`, a DWORD, the structure's exactly (run 48995863837
/// `toolhelp-first-size-*`, `toolhelp-thread-first-size-*`)?
fn exact<T>(entry: GuestPtr<T>) -> bool {
    entry.cast::<u32>().read() as usize == size_of::<T>()
}

/// As [`exact`], for the structures whose `dwSize` is a SIZE_T.
fn exact_size_t<T>(entry: GuestPtr<T>) -> bool {
    entry.cast::<Ptr>().read() == size_of::<T>() as Ptr
}

/// Is `dwSize` the structure's, or more?
fn enough<T>(entry: GuestPtr<T>) -> bool {
    entry.cast::<u32>().read() as usize >= size_of::<T>()
}

/// Give the caller the next entry, as `from` makes it of the snapshot's.
fn give<E: Entry, T: Pod>(snapshot: Handle, to: R<GuestPtr<T>>, first: bool, from: impl FnOnce(E) -> T) -> u32 {
    boolean(to.and_then(|to| {
        to.write(from(take(snapshot, first)?));
        Ok(())
    }))
}

// ------------------------------------------------------------ what there is

/// Append to a list; ERROR_NOT_ENOUGH_MEMORY when there is no memory.
fn push<E>(list: &mut Vec<E, ProcessHeap>, entry: E) -> R<()> {
    list.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    list.push(entry);
    Ok(())
}

/// `name`, cut to leave room for a NUL.
fn name<const N: usize>(name: UnicodeString) -> [u16; N] {
    let mut to = [0; N];
    let n = (usize::from(name.length) / 2).min(N - 1);
    GuestSlice::new(name.buffer.into(), n).read_into(&mut to[..n]);
    to
}

/// The loader lock, until this drops.
struct LoaderLock(Ptr); // raw-address: ntdll's cookie for the lock, a number

impl LoaderLock {
    fn new() -> R<LoaderLock> {
        let mut cookie = 0;
        let locked = imports::LdrLockLoaderLock(0, GuestPtr::null(), GuestPtr::of(&mut cookie));
        if locked.is_success() { Ok(LoaderLock(cookie)) } else { Err(Win32::NOT_SUPPORTED) }
    }
}

impl Drop for LoaderLock {
    fn drop(&mut self) {
        imports::LdrUnlockLoaderLock(0, wide(self.0));
    }
}

/// The modules of this process, whose id is `pid`, in load order.
fn modules(pid: u32) -> R<Vec<ModuleEntry32W, ProcessHeap>> {
    /// More are not listed.
    const MOST: usize = 4096;
    let mut modules = empty();
    let _lock = LoaderLock::new()?;
    let data = GuestPtr::<PebLdrData>::new(wide(field!(ptr::peb(), Peb.ldr).read()));
    // Each link's first word is the next link, and an entry begins with its link.
    let head = field!(data, PebLdrData.in_load_order_module_list).cast::<Ptr>();
    let mut link = head.read();
    while wide(link) != head.addr() && link != 0 && modules.len() < MOST {
        let entry = GuestPtr::<LdrDataTableEntry>::new(wide(link));
        let base = field!(entry, LdrDataTableEntry.dll_base).read();
        let found = ModuleEntry32W {
            size: size_of::<ModuleEntry32W>() as u32,
            module_id: 1, // "always set to one" (Learn)
            process_id: pid,
            glblcnt_usage: 0xFFFF, // "usually 0xFFFF" (Learn)
            proccnt_usage: 0xFFFF,
            mod_base_addr: base,
            mod_base_size: field!(entry, LdrDataTableEntry.size_of_image).read(),
            h_module: base,
            module: name(field!(entry, LdrDataTableEntry.base_dll_name).read()),
            exe_path: name(field!(entry, LdrDataTableEntry.full_dll_name).read()),
        };
        push(&mut modules, found)?;
        link = entry.cast::<Ptr>().read();
    }
    Ok(modules)
}

/// The heaps of this process, as many as there are at one moment.
fn heaps() -> R<Vec<HeapId, ProcessHeap>> {
    let mut room = 16;
    loop {
        let mut heaps = zeroed::<HeapId>(room)?;
        let n = imports::GetProcessHeaps(room as u32, ptr::start_of_mut(&mut heaps)) as usize;
        if n <= room {
            heaps.truncate(n);
            return Ok(heaps);
        }
        // Made since, and more may be.
        room = 2 * n;
    }
}

/// `SystemProcessInformation`'s list, as ntdll writes it.
struct ProcessList(Bytes);

impl ProcessList {
    /// ERROR_NOT_SUPPORTED without memory or on a failure.
    fn new() -> R<ProcessList> {
        use nt_types::memory::SYSTEM_PROCESS_INFORMATION;
        let mut size = 0u32;
        let query = |to: GuestSlice<u8>, size: &mut u32| {
            let (to, room, size) = (to.ptr(), to.len() as u32, GuestPtr::of(size));
            imports::NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, to, room, size)
        };
        query(GuestSlice::new(GuestPtr::null(), 0), &mut size);
        // A few tries: the list can grow between the size query and the copy.
        for _ in 0..4 {
            let mut list: Bytes = zeroed(size.saturating_add(4096) as usize).map_err(|_| Win32::NOT_SUPPORTED)?;
            let to = GuestSlice::new(ptr::start_of_mut(&mut list), list.len());
            if query(to, &mut size).is_success() {
                return Ok(ProcessList(list));
            }
        }
        Err(Win32::NOT_SUPPORTED)
    }

    /// Each process, with its threads.
    fn iter(&self) -> impl Iterator<Item = (SystemProcessInformation, GuestSlice<SystemThreadInformation>)> {
        const PROCESS: usize = size_of::<SystemProcessInformation>();
        let mut next = Some(0);
        core::iter::from_fn(move || {
            let at = next?;
            let left = self.0.get(at..).filter(|left| left.len() >= PROCESS)?;
            let process = ptr::start_of(left).cast::<SystemProcessInformation>().read();
            next = (process.next_entry_offset != 0).then(|| at + process.next_entry_offset as usize);
            let most = (left.len() - PROCESS) / size_of::<SystemThreadInformation>();
            let threads = most.min(process.number_of_threads as usize);
            Some((process, GuestSlice::new(ptr::start_of(left).add(PROCESS).cast(), threads)))
        })
    }

    /// Is there a process with the id `pid`?
    fn has(&self, pid: u32) -> bool {
        self.iter().any(|(process, _)| wide_s(process.unique_process_id) == pid.into())
    }

    fn processes(&self) -> R<Vec<ProcessEntry32W, ProcessHeap>> {
        let mut processes = empty();
        for (process, _) in self.iter() {
            let id = wide_s(process.unique_process_id) as u32;
            let mut exe = name(process.image_name);
            if id == 0 {
                // The idle process has no image name; toolhelp names it.
                exe.iter_mut().zip("[System Process]".encode_utf16()).for_each(|(to, unit)| *to = unit);
            }
            let found = ProcessEntry32W {
                size: size_of::<ProcessEntry32W>() as u32,
                cnt_usage: 0,
                process_id: id,
                _pad0: Default::default(),
                default_heap_id: 0,
                module_id: 0,
                cnt_threads: process.number_of_threads,
                parent_process_id: wide_s(process.inherited_from_unique_process_id) as u32,
                pri_class_base: process.base_priority,
                flags: 0,
                exe_file: exe,
                _pad1: Default::default(),
            };
            push(&mut processes, found)?;
        }
        Ok(processes)
    }

    fn threads(&self) -> R<Vec<ThreadEntry32, ProcessHeap>> {
        let mut threads = empty();
        for thread in self.iter().flat_map(|(_, threads)| threads.iter()) {
            let found = ThreadEntry32 {
                size: size_of::<ThreadEntry32>() as u32,
                cnt_usage: 0,
                thread_id: wide(thread.client_id.unique_thread) as u32,
                owner_process_id: wide(thread.client_id.unique_process) as u32,
                base_pri: thread.base_priority,
                delta_pri: 0,
                flags: 0,
            };
            push(&mut threads, found)?;
        }
        Ok(threads)
    }
}

/// The error for the heaps or modules of another process: a live one's are not
/// read (`limit toolhelp-system`).
fn another(pid: u32) -> Win32 {
    match ProcessList::new() {
        Ok(list) if !list.has(pid) => Win32::INVALID_PARAMETER,
        _ => Win32::NOT_SUPPORTED,
    }
}

fn snapshot(flags: u32, pid: u32) -> R<Handle> {
    const PAGE_READWRITE: u32 = 0x04;
    let own = imports::GetCurrentProcessId();
    // Either flag lists both processes and threads: native run 48995863837
    // (`toolhelp-thread-first-on-process-snapshot 1`,
    // `toolhelp-process-first-on-thread-snapshot 1`, D832).
    let lists = flags & (SNAP_PROCESSES | SNAP_THREADS) != 0;
    if flags & (SNAP_MODULES | SNAP_HEAPS) != 0 && pid != 0 && pid != own {
        return Err(another(pid));
    }
    let list = if lists { Some(ProcessList::new()?) } else { None };
    let heaps = if flags & SNAP_HEAPS != 0 { heaps()? } else { empty() };
    let modules = if flags & SNAP_MODULES != 0 { modules(own)? } else { empty() };
    let processes = list.as_ref().map_or(Ok(empty()), ProcessList::processes)?;
    let threads = list.as_ref().map_or(Ok(empty()), ProcessList::threads)?;
    let size = size_of::<Header>()
        + size_of_val(&heaps[..])
        + size_of_val(&modules[..])
        + size_of_val(&processes[..])
        + size_of_val(&threads[..]);
    let mut attributes = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        inherit_handle: u32::from(flags & INHERIT != 0),
        ..Default::default()
    };
    let (high, low) = ((size as u64 >> 32) as u32, size as u32);
    let attributes = GuestPtr::of(&mut attributes);
    let name = GuestPtr::null();
    let made = imports::CreateFileMappingW(FileHandle::INVALID, attributes, PAGE_READWRITE, high, low, name);
    let section = Owned::new(made)?;
    let view = View::of(section.handle())?;
    view.put(&heaps);
    view.put(&modules);
    view.put(&processes);
    view.put(&threads);
    Ok(section.into_handle())
}

/// `HANDLE CreateToolhelp32Snapshot(DWORD dwFlags, DWORD th32ProcessID)`
/// (D738, D832): the current process's modules (`th32ProcessID` 0 or its
/// own id) and heaps, the system's processes, this process's threads.
#[unsafe(no_mangle)]
pub extern "system" fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle {
    let before = last();
    let made = snapshot(flags, pid);
    if made.is_ok() {
        imports::SetLastError(before);
    }
    or(made, NO_SNAPSHOT)
}

/// `name` in the ANSI code page with its NUL; one that does not fit is cut.
fn ansi<const N: usize>(name: &[u16]) -> [u8; N] {
    let (mut to, null) = ([0; N], GuestPtr::null());
    let at = ptr::start_of_mut(&mut to);
    imports::WideCharToMultiByte(ACP, 0, ptr::start_of(name), -1, at, N as i32, null, GuestPtr::null());
    to[N - 1] = 0;
    to
}

fn process_a(snapshot: Handle, to: GuestPtr<ProcessEntry32A>, first: bool) -> u32 {
    give(snapshot, sized(to, exact), first, |w: ProcessEntry32W| ProcessEntry32A {
        size: size_of::<ProcessEntry32A>() as u32,
        cnt_usage: w.cnt_usage,
        process_id: w.process_id,
        _pad0: Default::default(),
        default_heap_id: w.default_heap_id,
        module_id: w.module_id,
        cnt_threads: w.cnt_threads,
        parent_process_id: w.parent_process_id,
        pri_class_base: w.pri_class_base,
        flags: w.flags,
        exe_file: ansi(&w.exe_file),
    })
}

fn module_a(snapshot: Handle, to: GuestPtr<ModuleEntry32A>, first: bool) -> u32 {
    give(snapshot, sized(to, enough), first, |w: ModuleEntry32W| ModuleEntry32A {
        size: size_of::<ModuleEntry32A>() as u32,
        module_id: w.module_id,
        process_id: w.process_id,
        glblcnt_usage: w.glblcnt_usage,
        proccnt_usage: w.proccnt_usage,
        mod_base_addr: w.mod_base_addr,
        mod_base_size: w.mod_base_size,
        h_module: w.h_module,
        module: ansi(&w.module),
        exe_path: ansi(&w.exe_path),
    })
}

/// `BOOL Process32FirstW(HANDLE hSnapshot, LPPROCESSENTRY32W lppe)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Process32FirstW(snapshot: Handle, entry: GuestPtr<ProcessEntry32W>) -> u32 {
    give(snapshot, sized(entry, exact), true, |found: ProcessEntry32W| found)
}

/// `BOOL Process32NextW(HANDLE hSnapshot, LPPROCESSENTRY32W lppe)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Process32NextW(snapshot: Handle, entry: GuestPtr<ProcessEntry32W>) -> u32 {
    give(snapshot, sized(entry, exact), false, |found: ProcessEntry32W| found)
}

/// `BOOL Process32First(HANDLE hSnapshot, LPPROCESSENTRY32 lppe)` (D832):
/// the W entry with its name in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn Process32First(snapshot: Handle, entry: GuestPtr<ProcessEntry32A>) -> u32 {
    process_a(snapshot, entry, true)
}

/// `BOOL Process32Next(HANDLE hSnapshot, LPPROCESSENTRY32 lppe)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Process32Next(snapshot: Handle, entry: GuestPtr<ProcessEntry32A>) -> u32 {
    process_a(snapshot, entry, false)
}

/// `BOOL Thread32First(HANDLE hSnapshot, LPTHREADENTRY32 lpte)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Thread32First(snapshot: Handle, entry: GuestPtr<ThreadEntry32>) -> u32 {
    give(snapshot, sized(entry, exact), true, |found: ThreadEntry32| found)
}

/// `BOOL Thread32Next(HANDLE hSnapshot, LPTHREADENTRY32 lpte)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Thread32Next(snapshot: Handle, entry: GuestPtr<ThreadEntry32>) -> u32 {
    give(snapshot, sized(entry, exact), false, |found: ThreadEntry32| found)
}

/// `BOOL Module32FirstW(HANDLE hSnapshot, LPMODULEENTRY32W lpme)`:
/// `dwSize` must be at least `sizeof(MODULEENTRY32W)` (Learn: it fails
/// otherwise; `ERROR_BAD_LENGTH` inferred).
#[unsafe(no_mangle)]
pub extern "system" fn Module32FirstW(snapshot: Handle, entry: GuestPtr<ModuleEntry32W>) -> u32 {
    give(snapshot, sized(entry, enough), true, |found: ModuleEntry32W| found)
}

/// `BOOL Module32NextW(HANDLE hSnapshot, LPMODULEENTRY32W lpme)`: FALSE
/// with `ERROR_NO_MORE_FILES` after the last.
#[unsafe(no_mangle)]
pub extern "system" fn Module32NextW(snapshot: Handle, entry: GuestPtr<ModuleEntry32W>) -> u32 {
    give(snapshot, sized(entry, enough), false, |found: ModuleEntry32W| found)
}

/// `BOOL Module32First(HANDLE hSnapshot, LPMODULEENTRY32 lpme)`: the W entry
/// with its names in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn Module32First(snapshot: Handle, entry: GuestPtr<ModuleEntry32A>) -> u32 {
    module_a(snapshot, entry, true)
}

/// `BOOL Module32Next(HANDLE hSnapshot, LPMODULEENTRY32 lpme)`.
#[unsafe(no_mangle)]
pub extern "system" fn Module32Next(snapshot: Handle, entry: GuestPtr<ModuleEntry32A>) -> u32 {
    module_a(snapshot, entry, false)
}

// ------------------------------------------------------------ heaps

fn heap_list(snapshot: Handle, to: GuestPtr<HeapList32>, first: bool) -> u32 {
    /// `HF32_DEFAULT`.
    const DEFAULT: u32 = 1;
    give(snapshot, sized(to, exact_size_t), first, |heap: HeapId| HeapList32 {
        size: size_of::<HeapList32>() as Ptr,
        process_id: imports::GetCurrentProcessId(),
        heap_id: narrow(heap.wide()),
        flags: if heap == imports::GetProcessHeap() { DEFAULT } else { 0 },
    })
}

/// `BOOL Heap32ListFirst(HANDLE hSnapshot, LPHEAPLIST32 lphl)`: a heap's id
/// is its handle (inferred). `dwSize` must be the structure's exactly, as
/// for the other lists (`ERROR_BAD_LENGTH`, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn Heap32ListFirst(snapshot: Handle, entry: GuestPtr<HeapList32>) -> u32 {
    heap_list(snapshot, entry, true)
}

/// `BOOL Heap32ListNext(HANDLE hSnapshot, LPHEAPLIST32 lphl)`.
#[unsafe(no_mangle)]
pub extern "system" fn Heap32ListNext(snapshot: Handle, entry: GuestPtr<HeapList32>) -> u32 {
    heap_list(snapshot, entry, false)
}

/// Move `block` to the next one of `heap`, over its regions and uncommitted
/// ranges, or fail with `HeapWalk`'s error.
fn next_block(heap: HeapId, block: &mut ProcessHeapEntry) -> R<()> {
    loop {
        done(imports::HeapWalk(heap, GuestPtr::of(block)))?;
        if block.flags & (ProcessHeapEntry::REGION | ProcessHeapEntry::UNCOMMITTED_RANGE) == 0 {
            return Ok(());
        }
    }
}

/// `BOOL Heap32First(LPHEAPENTRY32 lphe, DWORD th32ProcessID, ULONG_PTR
/// th32HeapID)`: `ERROR_NO_MORE_FILES` for an empty heap (Learn). An id that is
/// no heap is FALSE with the last error left alone (native run 51756426351,
/// `blocks-no-heap`, D1261; Learn has `ERROR_NO_MORE_FILES` there too).
/// Another process's heaps are not read: a live one's is
/// `ERROR_NOT_SUPPORTED`, one that does not exist `ERROR_INVALID_PARAMETER`
/// (inferred). A block's handle is its address, and a moveable block is
/// `LF32_FIXED` as any other, since `HeapWalk` does not tell it apart
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn Heap32First(entry: GuestPtr<HeapEntry32>, pid: u32, heap: HeapId) -> u32 {
    boolean(sized(entry, exact_size_t).and_then(|entry| {
        if pid != imports::GetCurrentProcessId() {
            return Err(another(pid));
        }
        let before = last();
        let mut block = ProcessHeapEntry::default();
        next_block(heap, &mut block).map_err(|e| if e == Win32::NO_MORE_ITEMS { NO_MORE_FILES } else { before })?;
        entry.write(described(heap, &block, 0));
        Ok(())
    }))
}

/// `BOOL Heap32Next(LPHEAPENTRY32 lphe)`: the block after `lphe`'s. When
/// that block is gone since, the walk goes on by its index, and is
/// `ERROR_INVALID_DATA` when the heap has fewer blocks now (Learn: a heap
/// changed so that the walk cannot continue).
#[unsafe(no_mangle)]
pub extern "system" fn Heap32Next(entry: GuestPtr<HeapEntry32>) -> u32 {
    boolean(sized(entry, exact_size_t).and_then(|entry| {
        let from = entry.read();
        let heap = HeapId::from_wide(wide(from.heap_id));
        let index = from.reserved.wrapping_add(1);
        let mut block = ProcessHeapEntry { data: from.address, ..Default::default() };
        match next_block(heap, &mut block) {
            Ok(()) => {}
            Err(Win32::INVALID_PARAMETER) => {
                block = ProcessHeapEntry::default();
                (0..=index).try_for_each(|_| next_block(heap, &mut block)).map_err(|_| Win32::INVALID_DATA)?;
            }
            Err(_) => return Err(NO_MORE_FILES),
        }
        entry.write(described(heap, &block, index));
        Ok(())
    }))
}

/// The `index`th block of `heap` as toolhelp describes it.
fn described(heap: HeapId, block: &ProcessHeapEntry, index: u32) -> HeapEntry32 {
    /// `LF32_FIXED` and `LF32_FREE`.
    const FIXED: u32 = 1;
    const FREE: u32 = 2;
    HeapEntry32 {
        size: size_of::<HeapEntry32>() as Ptr,
        handle: block.data,
        address: block.data,
        block_size: block.cb_data as Ptr,
        flags: if block.flags & ProcessHeapEntry::BUSY != 0 { FIXED } else { FREE },
        lock_count: 0,
        reserved: index,
        process_id: imports::GetCurrentProcessId(),
        heap_id: narrow(heap.wide()),
    }
}

/// `BOOL Toolhelp32ReadProcessMemory(DWORD th32ProcessID, LPCVOID
/// lpBaseAddress, LPVOID lpBuffer, SIZE_T cbRead, SIZE_T
/// *lpNumberOfBytesRead)` (D1118): `ReadProcessMemory` on the process with
/// that id, 0 for this one (Learn), opened with `PROCESS_VM_READ`; its
/// errors are those of the two calls (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn Toolhelp32ReadProcessMemory(
    pid: u32,
    base: GuestPtr<u8>,
    buffer: GuestPtr<u8>,
    size: usize,
    read: GuestPtr<usize>,
) -> u32 {
    const PROCESS_VM_READ: u32 = 0x10;
    // `ReadProcessMemory` asks the id of a handle, which takes the limited
    // right too.
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    if pid == 0 {
        return imports::ReadProcessMemory(CURRENT_PROCESS, base, buffer, size, read);
    }
    let access = PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION;
    boolean(
        Owned::new(imports::OpenProcess(access, 0, pid))
            .and_then(|process| done(imports::ReadProcessMemory(process.handle(), base, buffer, size, read))),
    )
}
