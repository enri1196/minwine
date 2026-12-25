//! Toolhelp snapshots (M9 Task 46 step 2, D738; processes and threads M11
//! slice 3a, D832), kernel32's own code as on Windows
//! (`api-ms-win-core-toolhelp` is hosted by kernel32). A snapshot is a
//! pagefile-backed section, as on Windows (inferred): a header (each list's
//! entry count and its enumeration's position), then the lists:
//! `MODULEENTRY32W`s of the process's modules in load order, copied under
//! the loader lock; `PROCESSENTRY32W`s and `THREADENTRY32`s from
//! `NtQuerySystemInformation(SystemProcessInformation)`. The snapshot
//! handle is the section's, so `CloseHandle` frees it.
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

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of};
use nt_types::abi::{
    HeapEntry32, HeapList32, LdrDataTableEntry, ModuleEntry32A, ModuleEntry32W, Peb, PebLdrData, ProcessEntry32A,
    ProcessEntry32W, ProcessHeapEntry, SecurityAttributes, SystemProcessInformation, SystemThreadInformation,
    ThreadEntry32, UnicodeString,
};

use crate::imports;
use crate::imports::HeapBlock;
use nt_types::{Ptr, SPtr};

const FALSE: u32 = 0;
const TRUE: u32 = 1;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;

fn fail(e: u32) -> u32 {
    imports::SetLastError(e);
    FALSE
}

const TH32CS_SNAPHEAPLIST: u32 = 0x1;
const TH32CS_SNAPPROCESS: u32 = 0x2;
const TH32CS_SNAPTHREAD: u32 = 0x4;
const TH32CS_SNAPMODULE: u32 = 0x8;
const TH32CS_INHERIT: u32 = 0x8000_0000;

/// `sizeof(MODULEENTRY32W)` on x64.
const ENTRY: u32 = size_of::<ModuleEntry32W>() as u32;
const PROCESS_ENTRY: u32 = size_of::<ProcessEntry32W>() as u32;
const PROCESS_ENTRY_A: u32 = size_of::<ProcessEntry32A>() as u32;
const THREAD_ENTRY: u32 = size_of::<ThreadEntry32>() as u32;

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// The snapshot section's header, followed by `heaps` heap handles,
    /// `count` [`ModuleEntry32W`]s, `processes` [`ProcessEntry32W`]s and `threads`
    /// [`ThreadEntry32`]s. Only kernel32 reads it, through the snapshot
    /// handle's view.
    #[repr(C)]
    struct Header {
        /// The number of module entries.
        count: u32 = 0,
        /// The index of the entry `Module32NextW` gives next.
        next: u32 = 4,
        processes: u32 = 8,
        next_process: u32 = 12,
        threads: u32 = 16,
        next_thread: u32 = 20,
        /// The number of heap handles.
        heaps: u32 = 24,
        next_heap: u32 = 28,
    }
}

const ENTRY_A: u32 = size_of::<ModuleEntry32A>() as u32;
const HEAP_LIST: u32 = size_of::<HeapList32>() as u32;
const HEAP_ENTRY: u32 = size_of::<HeapEntry32>() as u32;
/// `HF32_DEFAULT`; `LF32_FIXED`, `LF32_FREE`.
const HF32_DEFAULT: u32 = 1;
const LF32_FIXED: u32 = 1;
const LF32_FREE: u32 = 2;

const PAGE_READWRITE: u32 = 0x04;
const FILE_MAP_ALL_ACCESS: u32 = 0xF001F;
const ERROR_BAD_LENGTH: u32 = 24;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_NO_MORE_FILES: u32 = 18;

/// The process's loader list head and its first link.
fn load_order() -> (u64, u64) {
    let ldr = GuestPtr::<PebLdrData>::new(nt_types::wide(field!(ptr::peb(), Peb.ldr).read()));
    let list = field!(ldr, PebLdrData.in_load_order_module_list);
    (list.addr(), guest_common::ptr::read_ptr(list.addr()))
}

/// The next link after the entry at `link` (`InLoadOrderLinks.Flink`, the
/// entry's first field).
fn next(link: u64) -> u64 {
    guest_common::ptr::read_ptr(link)
}

/// `us`'s text into `dst`, truncated to leave room for a NUL.
fn copy_name(dst: &mut [u16], us: GuestPtr<UnicodeString>) {
    let name = us.read();
    let n = (usize::from(name.length) / 2).min(dst.len() - 1);
    GuestSlice::new(GuestPtr::<u16>::new(name.buffer.addr()), n).read_into(&mut dst[..n]);
    dst[n] = 0;
}

/// The snapshot's heap handles, after its header at `view`.
fn heap_ids(view: u64) -> GuestPtr<Ptr> {
    GuestPtr::new(view + size_of::<Header>() as u64)
}

/// The snapshot's module entries, after its heap handles.
fn entries(view: u64) -> GuestPtr<ModuleEntry32W> {
    let heaps = field!(GuestPtr::<Header>::new(view), Header.heaps).read();
    GuestPtr::new(heap_ids(view).add(heaps as usize).addr())
}

/// The snapshot's process entries, after its module entries.
fn process_entries(view: u64) -> GuestPtr<ProcessEntry32W> {
    let modules = field!(GuestPtr::<Header>::new(view), Header.count).read();
    GuestPtr::new(entries(view).add(modules as usize).addr())
}

/// The snapshot's thread entries, after its process entries.
fn thread_entries(view: u64) -> GuestPtr<ThreadEntry32> {
    let processes = field!(GuestPtr::<Header>::new(view), Header.processes).read();
    GuestPtr::new(process_entries(view).add(processes as usize).addr())
}

/// Write the process's modules after `view`'s header; the count.
fn fill(view: u64, pid: u32, max: u64) -> u64 {
    let (head, mut link) = load_order();
    let mut n = 0u64;
    while link != head && link != 0 && n < max {
        let e = GuestPtr::<LdrDataTableEntry>::new(link);
        let base = field!(e, LdrDataTableEntry.dll_base).read();
        let mut entry = ModuleEntry32W {
            size: ENTRY,
            module_id: 1, // "always set to one" (Learn)
            process_id: pid,
            glblcnt_usage: 0xFFFF, // "usually 0xFFFF" (Learn)
            proccnt_usage: 0xFFFF,
            mod_base_addr: base,
            mod_base_size: field!(e, LdrDataTableEntry.size_of_image).read(),
            h_module: base,
            module: [0; 256],
            exe_path: [0; 260],
        };
        copy_name(&mut entry.module, field!(e, LdrDataTableEntry.base_dll_name));
        copy_name(&mut entry.exe_path, field!(e, LdrDataTableEntry.full_dll_name));
        entries(view).add(n as usize).write(entry);
        n += 1;
        link = next(link);
    }
    n
}

/// `SystemProcessInformation`'s list in a heap block; `None` without
/// memory or on a failure.
fn process_list() -> Option<HeapBlock> {
    use nt_types::memory::SYSTEM_PROCESS_INFORMATION;
    let mut size = 0u32;
    imports::NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, 0, 0, addr_of(&mut size));
    // A few tries: the list can grow between the size query and the copy.
    for _ in 0..4 {
        let room = size.saturating_add(4096);
        let block = HeapBlock::new(u64::from(room))?;
        if imports::NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, block.addr(), room, addr_of(&mut size)) == 0 {
            return Some(block);
        }
    }
    None
}

/// Each record of the list at `at`, with its address.
fn each_process(at: u64, mut f: impl FnMut(u64, &SystemProcessInformation)) {
    let mut at = at;
    loop {
        let p = GuestPtr::<SystemProcessInformation>::new(at).read();
        f(at, &p);
        if p.next_entry_offset == 0 {
            return;
        }
        at += u64::from(p.next_entry_offset);
    }
}

/// Copy the processes and threads of the list at `list` after the module
/// entries at `view`, as many as the header counts.
fn fill_processes(view: u64, list: u64) {
    let header = GuestPtr::<Header>::new(view);
    let (mut np, mut nt) = (0usize, 0usize);
    let max_p = field!(header, Header.processes).read() as usize;
    each_process(list, |at, p| {
        if np < max_p {
            let mut exe = [0u16; 260];
            if p.unique_process_id == 0 {
                // The idle process has no image name; toolhelp names it.
                for (d, c) in exe.iter_mut().zip("[System Process]".encode_utf16()) {
                    *d = c;
                }
            } else {
                copy_name(
                    &mut exe,
                    field!(GuestPtr::<SystemProcessInformation>::new(at), SystemProcessInformation.image_name),
                );
            }
            process_entries(view).add(np).write(ProcessEntry32W {
                size: PROCESS_ENTRY,
                cnt_usage: 0,
                process_id: nt_types::wide_s(p.unique_process_id) as u32,
                _pad0: Default::default(),
                default_heap_id: 0,
                module_id: 0,
                cnt_threads: p.number_of_threads,
                parent_process_id: nt_types::wide_s(p.inherited_from_unique_process_id) as u32,
                pri_class_base: p.base_priority,
                flags: 0,
                exe_file: exe,
                _pad1: Default::default(),
            });
            np += 1;
        }
        let first = GuestPtr::<SystemThreadInformation>::new(at + size_of::<SystemProcessInformation>() as u64);
        for i in 0..p.number_of_threads as usize {
            let t = first.add(i).read();
            thread_entries(view).add(nt).write(ThreadEntry32 {
                size: THREAD_ENTRY,
                cnt_usage: 0,
                thread_id: t.client_id.unique_thread as u32,
                owner_process_id: t.client_id.unique_process as u32,
                base_pri: t.base_priority,
                delta_pri: 0,
                flags: 0,
            });
            nt += 1;
        }
    });
}

/// `HANDLE CreateToolhelp32Snapshot(DWORD dwFlags, DWORD th32ProcessID)`
/// (D738, D832): the current process's modules (`th32ProcessID` 0 or its
/// own id) and heaps, the system's processes, this process's threads.
#[unsafe(no_mangle)]
pub extern "system" fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> u64 {
    let saved = imports::GetLastError();
    let own = imports::GetCurrentProcessId();
    let modules = flags & TH32CS_SNAPMODULE != 0;
    // Either flag lists both processes and threads: native run 48995863837
    // (`toolhelp-thread-first-on-process-snapshot 1`,
    // `toolhelp-process-first-on-thread-snapshot 1`, D832).
    let lists = flags & (TH32CS_SNAPPROCESS | TH32CS_SNAPTHREAD) != 0;
    let heaps = flags & TH32CS_SNAPHEAPLIST != 0;
    let other = (modules || heaps) && pid != 0 && pid != own;
    let list = if lists || other { process_list() } else { None };
    if (lists || other) && list.is_none() {
        fail(ERROR_NOT_SUPPORTED);
        return INVALID_HANDLE_VALUE;
    }
    let (mut processes, mut threads, mut exists) = (0u64, 0u64, false);
    if let Some(l) = &list {
        each_process(l.addr(), |_, p| {
            processes += 1;
            threads += u64::from(p.number_of_threads);
            exists |= p.unique_process_id == pid as Ptr;
        });
    }
    if other {
        // Another live process's modules or heaps: not read (`limit toolhelp-system`).
        fail(if exists { ERROR_NOT_SUPPORTED } else { ERROR_INVALID_PARAMETER });
        return INVALID_HANDLE_VALUE;
    }
    let mut cookie = 0u64;
    if imports::LdrLockLoaderLock(0, 0, addr_of(&mut cookie)) != 0 {
        fail(ERROR_NOT_SUPPORTED);
        return INVALID_HANDLE_VALUE;
    }
    let count = if modules {
        let (head, mut link) = load_order();
        let mut n = 0u64;
        while link != head && link != 0 && n < 4096 {
            n += 1;
            link = next(link);
        }
        n
    } else {
        0
    };
    let heap_count = if heaps { imports::GetProcessHeaps(0, 0) } else { 0 };
    let size = size_of::<Header>() as u64
        + u64::from(heap_count) * size_of::<u64>() as u64
        + count * u64::from(ENTRY)
        + processes * u64::from(PROCESS_ENTRY)
        + threads * u64::from(THREAD_ENTRY);
    let mut sa = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        inherit_handle: u32::from(flags & TH32CS_INHERIT != 0),
        ..Default::default()
    };
    let h = imports::CreateFileMappingW(
        INVALID_HANDLE_VALUE,
        addr_of(&mut sa),
        PAGE_READWRITE,
        (size >> 32) as u32,
        size as u32,
        0,
    );
    let mut out = INVALID_HANDLE_VALUE;
    if h != 0 {
        let view = imports::MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, 0);
        if view != 0 {
            let header = GuestPtr::<Header>::new(view);
            // A heap destroyed since the count leaves a 0 handle at the end.
            field!(header, Header.heaps).write(heap_count);
            field!(header, Header.next_heap).write(0);
            if heaps {
                imports::GetProcessHeaps(heap_count, heap_ids(view).addr());
            }
            let n = if modules { fill(view, own, count) } else { 0 };
            field!(header, Header.count).write(n as u32);
            field!(header, Header.next).write(0);
            field!(header, Header.processes).write(processes as u32);
            field!(header, Header.next_process).write(0);
            field!(header, Header.threads).write(threads as u32);
            field!(header, Header.next_thread).write(0);
            if let Some(l) = &list {
                fill_processes(view, l.addr());
            }
            imports::UnmapViewOfFile(view);
            out = h;
        } else {
            imports::NtClose(h);
        }
    }
    imports::LdrUnlockLoaderLock(0, cookie);
    if out != INVALID_HANDLE_VALUE {
        imports::SetLastError(saved);
    }
    out
}

/// The next module entry of snapshot `h`, from the first when `first`,
/// given to `put`. `size` is the caller's `dwSize` (pointer `entry`), at
/// least `want`.
fn module_entry(h: u64, entry: u64, want: u32, first: bool, put: impl FnOnce(ModuleEntry32W)) -> u32 {
    if entry == 0 || GuestPtr::<u32>::new(entry).read() < want {
        return fail(ERROR_BAD_LENGTH);
    }
    let view = imports::MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    if view == 0 {
        return FALSE;
    }
    let header = GuestPtr::<Header>::new(view);
    let count = field!(header, Header.count).read();
    let index = if first { 0 } else { field!(header, Header.next).read() };
    let r = if index < count {
        put(entries(view).add(index as usize).read());
        field!(header, Header.next).write(index + 1);
        TRUE
    } else {
        field!(header, Header.next).write(count);
        imports::SetLastError(ERROR_NO_MORE_FILES);
        FALSE
    };
    imports::UnmapViewOfFile(view);
    r
}

/// Which list of a snapshot an enumeration walks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Processes,
    Threads,
    Heaps,
}

/// The `index`th entry of `list` in snapshot `h`'s view, from the first
/// when `first`, given to `put` with the view; FALSE with
/// `ERROR_NO_MORE_FILES` past the end. `size` is the caller's `dwSize`
/// (pointer `entry`), which must be `want` exactly (run 48995863837
/// `toolhelp-first-size-*`, `toolhelp-thread-first-size-*`).
fn list_entry(h: u64, entry: u64, want: u32, list: List, first: bool, put: impl FnOnce(u64, usize)) -> u32 {
    if entry == 0 || GuestPtr::<u32>::new(entry).read() != want {
        return fail(ERROR_BAD_LENGTH);
    }
    let view = imports::MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    if view == 0 {
        return FALSE;
    }
    let header = GuestPtr::<Header>::new(view);
    let (count, next) = match list {
        List::Processes => (field!(header, Header.processes), field!(header, Header.next_process)),
        List::Threads => (field!(header, Header.threads), field!(header, Header.next_thread)),
        List::Heaps => (field!(header, Header.heaps), field!(header, Header.next_heap)),
    };
    let count = count.read();
    let index = if first { 0 } else { next.read() };
    let r = if index < count {
        put(view, index as usize);
        next.write(index + 1);
        TRUE
    } else {
        next.write(count);
        imports::SetLastError(ERROR_NO_MORE_FILES);
        FALSE
    };
    imports::UnmapViewOfFile(view);
    r
}

fn process_w(h: u64, pe: u64, first: bool) -> u32 {
    list_entry(h, pe, PROCESS_ENTRY, List::Processes, first, |view, i| {
        GuestPtr::<ProcessEntry32W>::new(pe).write(process_entries(view).add(i).read());
    })
}

fn process_a(h: u64, pe: u64, first: bool) -> u32 {
    list_entry(h, pe, PROCESS_ENTRY_A, List::Processes, first, |view, i| {
        let mut w = process_entries(view).add(i).read();
        let mut exe = [0u8; 260];
        // CP_ACP, the name's NUL included; a name that does not fit is cut.
        imports::WideCharToMultiByte(0, 0, addr_of(&mut w.exe_file), -1, addr_of(&mut exe), 260, 0, 0);
        exe[259] = 0;
        GuestPtr::<ProcessEntry32A>::new(pe).write(ProcessEntry32A {
            size: PROCESS_ENTRY_A,
            cnt_usage: w.cnt_usage,
            process_id: w.process_id,
            _pad0: Default::default(),
            default_heap_id: w.default_heap_id,
            module_id: w.module_id,
            cnt_threads: w.cnt_threads,
            parent_process_id: w.parent_process_id,
            pri_class_base: w.pri_class_base,
            flags: w.flags,
            exe_file: exe,
        });
    })
}

fn thread(h: u64, te: u64, first: bool) -> u32 {
    list_entry(h, te, THREAD_ENTRY, List::Threads, first, |view, i| {
        GuestPtr::<ThreadEntry32>::new(te).write(thread_entries(view).add(i).read());
    })
}

fn module_w(h: u64, me: u64, first: bool) -> u32 {
    module_entry(h, me, ENTRY, first, |m| GuestPtr::<ModuleEntry32W>::new(me).write(m))
}

fn module_a(h: u64, me: u64, first: bool) -> u32 {
    module_entry(h, me, ENTRY_A, first, |mut m| {
        let (mut module, mut exe_path) = ([0u8; 256], [0u8; 260]);
        // CP_ACP, each name's NUL included; a name that does not fit is cut.
        imports::WideCharToMultiByte(0, 0, addr_of(&mut m.module), -1, addr_of(&mut module), 256, 0, 0);
        imports::WideCharToMultiByte(0, 0, addr_of(&mut m.exe_path), -1, addr_of(&mut exe_path), 260, 0, 0);
        (module[255], exe_path[259]) = (0, 0);
        GuestPtr::<ModuleEntry32A>::new(me).write(ModuleEntry32A {
            size: ENTRY_A,
            module_id: m.module_id,
            process_id: m.process_id,
            glblcnt_usage: m.glblcnt_usage,
            proccnt_usage: m.proccnt_usage,
            mod_base_addr: m.mod_base_addr,
            mod_base_size: m.mod_base_size,
            h_module: m.h_module,
            module,
            exe_path,
        });
    })
}

/// `BOOL Process32FirstW(HANDLE hSnapshot, LPPROCESSENTRY32W lppe)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Process32FirstW(h: SPtr, pe: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let pe = nt_types::wide(pe);
    process_w(h, pe, true)
}

/// `BOOL Process32NextW(HANDLE hSnapshot, LPPROCESSENTRY32W lppe)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Process32NextW(h: SPtr, pe: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let pe = nt_types::wide(pe);
    process_w(h, pe, false)
}

/// `BOOL Process32First(HANDLE hSnapshot, LPPROCESSENTRY32 lppe)` (D832):
/// the W entry with its name in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn Process32First(h: SPtr, pe: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let pe = nt_types::wide(pe);
    process_a(h, pe, true)
}

/// `BOOL Process32Next(HANDLE hSnapshot, LPPROCESSENTRY32 lppe)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Process32Next(h: SPtr, pe: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let pe = nt_types::wide(pe);
    process_a(h, pe, false)
}

/// `BOOL Thread32First(HANDLE hSnapshot, LPTHREADENTRY32 lpte)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Thread32First(h: SPtr, te: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let te = nt_types::wide(te);
    thread(h, te, true)
}

/// `BOOL Thread32Next(HANDLE hSnapshot, LPTHREADENTRY32 lpte)` (D832).
#[unsafe(no_mangle)]
pub extern "system" fn Thread32Next(h: SPtr, te: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let te = nt_types::wide(te);
    thread(h, te, false)
}

/// `BOOL Module32FirstW(HANDLE hSnapshot, LPMODULEENTRY32W lpme)`:
/// `dwSize` must be at least `sizeof(MODULEENTRY32W)` (Learn: it fails
/// otherwise; `ERROR_BAD_LENGTH` inferred).
#[unsafe(no_mangle)]
pub extern "system" fn Module32FirstW(h: SPtr, me: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let me = nt_types::wide(me);
    module_w(h, me, true)
}

/// `BOOL Module32NextW(HANDLE hSnapshot, LPMODULEENTRY32W lpme)`: FALSE
/// with `ERROR_NO_MORE_FILES` after the last.
#[unsafe(no_mangle)]
pub extern "system" fn Module32NextW(h: SPtr, me: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let me = nt_types::wide(me);
    module_w(h, me, false)
}

/// `BOOL Module32First(HANDLE hSnapshot, LPMODULEENTRY32 lpme)`: the W entry
/// with its names in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn Module32First(h: SPtr, me: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let me = nt_types::wide(me);
    module_a(h, me, true)
}

/// `BOOL Module32Next(HANDLE hSnapshot, LPMODULEENTRY32 lpme)`.
#[unsafe(no_mangle)]
pub extern "system" fn Module32Next(h: SPtr, me: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let me = nt_types::wide(me);
    module_a(h, me, false)
}

// ------------------------------------------------------------ heaps

fn heap_list(h: u64, hl: u64, first: bool) -> u32 {
    list_entry(h, hl, HEAP_LIST, List::Heaps, first, |view, i| {
        let heap_id = nt_types::wide(heap_ids(view).add(i).read());
        GuestPtr::<HeapList32>::new(hl).write(HeapList32 {
            size: HEAP_LIST as Ptr,
            process_id: imports::GetCurrentProcessId(),
            heap_id: nt_types::narrow(heap_id),
            flags: if heap_id == imports::GetProcessHeap() { HF32_DEFAULT } else { 0 },
        });
    })
}

/// `BOOL Heap32ListFirst(HANDLE hSnapshot, LPHEAPLIST32 lphl)`: a heap's id
/// is its handle (inferred). `dwSize` must be the structure's exactly, as
/// for the other lists (`ERROR_BAD_LENGTH`, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn Heap32ListFirst(h: SPtr, hl: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let hl = nt_types::wide(hl);
    heap_list(h, hl, true)
}

/// `BOOL Heap32ListNext(HANDLE hSnapshot, LPHEAPLIST32 lphl)`.
#[unsafe(no_mangle)]
pub extern "system" fn Heap32ListNext(h: SPtr, hl: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let hl = nt_types::wide(hl);
    heap_list(h, hl, false)
}

/// Move `e` to the next block of `heap`, over its regions and uncommitted
/// ranges; false with `HeapWalk`'s error.
fn next_block(heap: u64, e: &mut ProcessHeapEntry) -> bool {
    while imports::HeapWalk(heap, addr_of(e)) != 0 {
        if e.flags & (ProcessHeapEntry::REGION | ProcessHeapEntry::UNCOMMITTED_RANGE) == 0 {
            return true;
        }
    }
    false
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
pub extern "system" fn Heap32First(le: Ptr, pid: u32, heap: Ptr) -> u32 {
    let le = nt_types::wide(le);
    let heap = nt_types::wide(heap);
    if le == 0 || GuestPtr::<Ptr>::new(le).read() != HEAP_ENTRY as Ptr {
        return fail(ERROR_BAD_LENGTH);
    }
    if pid != imports::GetCurrentProcessId() {
        let mut exists = false;
        if let Some(l) = process_list() {
            each_process(l.addr(), |_, p| exists |= p.unique_process_id == pid as Ptr);
        }
        return fail(if exists { ERROR_NOT_SUPPORTED } else { ERROR_INVALID_PARAMETER });
    }
    const ERROR_NO_MORE_ITEMS: u32 = 259;
    let before = imports::GetLastError();
    let mut e = ProcessHeapEntry::default();
    if !next_block(heap, &mut e) {
        return fail(if imports::GetLastError() == ERROR_NO_MORE_ITEMS { ERROR_NO_MORE_FILES } else { before });
    }
    put_block(le, heap, &e, 0);
    TRUE
}

/// `BOOL Heap32Next(LPHEAPENTRY32 lphe)`: the block after `lphe`'s. When
/// that block is gone since, the walk goes on by its index, and is
/// `ERROR_INVALID_DATA` when the heap has fewer blocks now (Learn: a heap
/// changed so that the walk cannot continue).
#[unsafe(no_mangle)]
pub extern "system" fn Heap32Next(le: Ptr) -> u32 {
    let le = nt_types::wide(le);
    if le == 0 || GuestPtr::<Ptr>::new(le).read() != HEAP_ENTRY as Ptr {
        return fail(ERROR_BAD_LENGTH);
    }
    let from = GuestPtr::<HeapEntry32>::new(le).read();
    let index = from.reserved.wrapping_add(1);
    let mut e = ProcessHeapEntry { data: from.address, ..Default::default() };
    if !next_block(nt_types::wide(from.heap_id), &mut e) {
        if imports::GetLastError() != ERROR_INVALID_PARAMETER {
            return fail(ERROR_NO_MORE_FILES);
        }
        e = ProcessHeapEntry::default();
        for _ in 0..=index {
            if !next_block(nt_types::wide(from.heap_id), &mut e) {
                return fail(ERROR_INVALID_DATA);
            }
        }
    }
    put_block(le, nt_types::wide(from.heap_id), &e, index);
    TRUE
}

fn put_block(le: u64, heap: u64, e: &ProcessHeapEntry, index: u32) {
    GuestPtr::<HeapEntry32>::new(le).write(HeapEntry32 {
        size: HEAP_ENTRY as Ptr,
        handle: e.data,
        address: e.data,
        block_size: e.cb_data as Ptr,
        flags: if e.flags & ProcessHeapEntry::BUSY != 0 { LF32_FIXED } else { LF32_FREE },
        lock_count: 0,
        reserved: index,
        process_id: imports::GetCurrentProcessId(),
        heap_id: nt_types::narrow(heap),
    });
}

/// `BOOL Toolhelp32ReadProcessMemory(DWORD th32ProcessID, LPCVOID
/// lpBaseAddress, LPVOID lpBuffer, SIZE_T cbRead, SIZE_T
/// *lpNumberOfBytesRead)` (D1118): `ReadProcessMemory` on the process with
/// that id, 0 for this one (Learn), opened with `PROCESS_VM_READ`; its
/// errors are those of the two calls (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn Toolhelp32ReadProcessMemory(pid: u32, base: Ptr, buffer: Ptr, size: Ptr, read: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    let read = nt_types::wide(read);
    const PROCESS_VM_READ: u32 = 0x10;
    const CURRENT_PROCESS: u64 = u64::MAX;
    if pid == 0 {
        return imports::ReadProcessMemory(CURRENT_PROCESS, base, buffer, size, read);
    }
    // `ReadProcessMemory` asks the id of a handle, which takes the limited
    // right too.
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let h = imports::OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if h == 0 {
        return FALSE;
    }
    let ok = imports::ReadProcessMemory(h, base, buffer, size, read);
    let error = imports::GetLastError();
    imports::CloseHandle(h);
    if ok == FALSE {
        imports::SetLastError(error);
    }
    ok
}
