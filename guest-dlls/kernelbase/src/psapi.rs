//! The process status functions (`psapi.h`, D771), kernelbase's as
//! `api-ms-win-core-psapi` hosts them, kernel32 forwarding: the modules of
//! the calling process from its loader list.
//!
//! minwine does not read another process's loader list: the module
//! functions given another process's handle fail with
//! `ERROR_NOT_SUPPORTED`. `K32EnumProcesses` lists the prefix's processes,
//! as toolhelp does (D832, D1220).

use alloc::vec::Vec;

use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::abi::{
    LdrDataTableEntry, MemoryBasicInformation, ModuleInfo, ObjectBasicInformation, Peb, PebLdrData,
    PerformanceInformation, ProcessMemoryCountersEx, SystemProcessInformation, UnicodeString,
};
use nt_types::{NtStatus, narrow, wide, wide_s};

use crate::answer::{BAD_LENGTH, NOACCESS, R, Win32, boolean, check, of_status, or_zero, set_last};
use crate::handle::{HModule, Handle};
use crate::imports::ProcessHeap;
use crate::module;
use crate::nt::{self, CURRENT_PROCESS, imports as ntdll};
use crate::process::of_this_process;
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};
use crate::text::{Text, narrowed, with_room, zeroed};

/// `ERROR_PARTIAL_COPY`.
const PARTIAL_COPY: Win32 = Win32(299);

/// Write `values` at `to`: `otherwise` where that cannot be written, which is
/// no fault in these functions (native run 52289337856).
fn hand<T: Pod>(to: GuestPtr<T>, values: &[T], otherwise: Win32) -> R<()> {
    let (from, size) = (ptr::start_of(values).cast(), size_of_val(values));
    if size == 0 {
        return Ok(());
    }
    let status = ntdll::NtWriteVirtualMemory(CURRENT_PROCESS, to.cast(), from, size, GuestPtr::null());
    if status == NtStatus::SUCCESS { Ok(()) } else { Err(otherwise) }
}

// ------------------------------------------------------------ modules

/// What the loader has of a module, copied: the entry itself goes with the
/// module, which another thread may unload.
pub(crate) struct Module {
    info: ModuleInfo,
    pub name: Text,
}

/// Which of a module's names.
#[derive(Clone, Copy)]
pub(crate) enum Name {
    Base,
    Full,
}

/// More than the loader ever has.
const MAX_MODULES: usize = 1 << 14;

/// The loader's entries in load order. This does not take the loader's lock, which a
/// `DllMain` that waits for the calling thread has. An entry's memory stays when its
/// module goes, but it is then another module's: so what is read here is read until it
/// is the same twice.
fn entries() -> impl Iterator<Item = GuestPtr<LdrDataTableEntry>> {
    let ldr = GuestPtr::<PebLdrData>::new(wide(field!(ptr::peb(), Peb.ldr).read()));
    let head = field!(ldr, PebLdrData.in_load_order_module_list).cast::<GuestPtr<LdrDataTableEntry>>();
    // An entry begins with its link, so the link's address is the entry's.
    let next = move |link: GuestPtr<GuestPtr<LdrDataTableEntry>>| {
        let entry = link.read();
        (!entry.is_null() && entry.addr() != head.addr()).then_some(entry)
    };
    core::iter::successors(next(head), move |entry| next(entry.cast())).take(MAX_MODULES)
}

impl Module {
    /// The loader's entry of `module` (NULL: the exe).
    fn entry(module: HModule) -> R<GuestPtr<LdrDataTableEntry>> {
        let base = if module.is_null() { module::exe() } else { module };
        let find = || {
            entries().find(|&entry| HModule::from_wide(wide(field!(entry, LdrDataTableEntry.dll_base).read())) == base)
        };
        // A list that changes may end early.
        find().or_else(find).ok_or(Win32::INVALID_HANDLE)
    }

    /// `Ok` if `module` is loaded.
    pub fn is_there(module: HModule) -> R<()> {
        Module::entry(module).map(|_| ())
    }

    /// What the entry of `module` has now.
    fn look(module: HModule, name: Name) -> R<Module> {
        let entry = Module::entry(module)?;
        let info = ModuleInfo {
            base_of_dll: field!(entry, LdrDataTableEntry.dll_base).read(),
            size_of_image: field!(entry, LdrDataTableEntry.size_of_image).read(),
            entry_point: field!(entry, LdrDataTableEntry.entry_point).read(),
            ..Default::default()
        };
        let name: UnicodeString = match name {
            Name::Base => field!(entry, LdrDataTableEntry.base_dll_name).read(),
            Name::Full => field!(entry, LdrDataTableEntry.full_dll_name).read(),
        };
        let units = GuestSlice::<u16>::new(name.buffer.into(), usize::from(name.length) / 2);
        Ok(Module { info, name: Text::counted(units)? })
    }

    fn is(&self, other: &Module) -> bool {
        let of = |module: &Module| (module.info.base_of_dll, module.info.size_of_image, module.info.entry_point);
        of(self) == of(other) && self.name.units() == other.name.units()
    }

    /// The module at `module` (NULL: the exe) of this process, with its name.
    pub fn find(module: HModule, name: Name) -> R<Module> {
        let mut before = Module::look(module, name)?;
        loop {
            let now = Module::look(module, name)?;
            if now.is(&before) {
                return Ok(now);
            }
            before = now;
        }
    }
}

/// The bases of all modules, in load order.
fn bases() -> R<Vec<HModule, ProcessHeap>> {
    let look = || -> R<Vec<HModule, ProcessHeap>> {
        let mut bases = with_room(64)?;
        for entry in entries() {
            bases.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            bases.push(HModule::from_wide(wide(field!(entry, LdrDataTableEntry.dll_base).read())));
        }
        Ok(bases)
    };
    let mut before = look()?;
    loop {
        let now = look()?;
        if now == before {
            return Ok(now);
        }
        before = now;
    }
}

fn give_modules(process: Handle, modules: GuestPtr<HModule>, size: u32, needed: GuestPtr<u32>) -> R<()> {
    of_this_process(process)?;
    let bases = bases()?;
    let fit = bases.len().min(size as usize / size_of::<HModule>());
    hand(modules, &bases[..fit], NOACCESS)?;
    hand(needed, &[size_of_val(&bases[..]) as u32], NOACCESS)
}

/// `BOOL K32EnumProcessModules(HANDLE hProcess, HMODULE *lphModule, DWORD
/// cb, LPDWORD lpcbNeeded)`: the module handles that fit, in load order;
/// `*lpcbNeeded` is the bytes all of them need (Learn). A place that cannot
/// be written is `ERROR_NOACCESS` (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumProcessModules(
    process: Handle,
    modules: GuestPtr<HModule>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    boolean(give_modules(process, modules, size, needed))
}

/// `text` to `out`, which has room for `size` characters, cut and with a NUL:
/// how many were copied, and `size` for a text that was cut, with no error
/// (native run 52289337856). A bad place is `ERROR_PARTIAL_COPY`.
fn give_text<T: Pod + Default>(text: &[T], out: GuestPtr<T>, size: u32) -> R<u32> {
    let n = text.len().min(size as usize - 1);
    let mut cut = with_room(n + 1)?;
    cut.extend_from_slice(&text[..n]);
    cut.push(T::default());
    hand(out, &cut, PARTIAL_COPY)?;
    Ok(if text.len() >= size as usize { size } else { n as u32 })
}

/// The name of `module`, which is given for a `size` that is not 0.
fn name_of(process: Handle, module: HModule, name: Name) -> R<Text> {
    of_this_process(process)?;
    Module::find(module, name).map(|module| module.name)
}

/// `DWORD K32GetModuleBaseNameW(HANDLE hProcess, HMODULE hModule, LPWSTR
/// lpBaseName, DWORD nSize)`: 0 characters are 0 with no error (native run
/// 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleBaseNameW(process: Handle, module: HModule, out: GuestPtr<u16>, size: u32) -> u32 {
    or_zero(name_of(process, module, Name::Base).and_then(|name| match size {
        0 => Ok(0),
        size => give_text(name.units(), out, size),
    }))
}

/// `DWORD K32GetModuleBaseNameA(HANDLE hProcess, HMODULE hModule, LPSTR
/// lpBaseName, DWORD nSize)`: the wide name in the ANSI code page,
/// truncated to the buffer, NUL-terminated. A name that does not fit
/// returns `nSize` (observed: 5 for `KERNEL32.DLL` into 5 characters,
/// native run 48516471360, D778); 0 characters are `ERROR_INVALID_PARAMETER`
/// (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleBaseNameA(process: Handle, module: HModule, out: GuestPtr<u8>, size: u32) -> u32 {
    or_zero(name_of(process, module, Name::Base).and_then(|name| match size {
        0 => Err(Win32::INVALID_PARAMETER),
        size => give_text(&narrowed(name.units())?, out, size),
    }))
}

/// As [`give_text`], but no room is `ERROR_INSUFFICIENT_BUFFER`, and a cut name
/// of the program itself, whose module is NULL, is counted without its NUL (native run
/// 49606840429, for the ANSI form).
fn give_file_name<T: Pod + Default>(module: HModule, name: &[T], out: GuestPtr<T>, size: u32) -> R<u32> {
    let most = if module.is_null() { size.checked_sub(1) } else { Some(size) };
    let most = most.filter(|_| size != 0).ok_or(Win32::INSUFFICIENT_BUFFER)?;
    give_text(name, out, size).map(|n| n.min(most))
}

/// `DWORD K32GetModuleFileNameExW(HANDLE hProcess, HMODULE hModule, LPWSTR
/// lpFilename, DWORD nSize)`: the module's full name, truncated to the
/// buffer, as [`give_file_name`] says.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleFileNameExW(process: Handle, module: HModule, out: GuestPtr<u16>, size: u32) -> u32 {
    or_zero(name_of(process, module, Name::Full).and_then(|name| give_file_name(module, name.units(), out, size)))
}

/// `DWORD K32GetModuleFileNameExA(HANDLE hProcess, HMODULE hModule, LPSTR
/// lpFilename, DWORD nSize)` (D832): the wide name in the ANSI code page. A
/// buffer too short gets `nSize - 1` characters and a NUL and returns `nSize`
/// (native run 52289337856, as the wide form; [`give_file_name`]); 0 is
/// `ERROR_INSUFFICIENT_BUFFER` with the buffer untouched; a bad module or
/// process handle is `ERROR_INVALID_HANDLE`; a limited handle works (native
/// run 48995863837).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleFileNameExA(process: Handle, module: HModule, out: GuestPtr<u8>, size: u32) -> u32 {
    or_zero(
        name_of(process, module, Name::Full)
            .and_then(|name| give_file_name(module, &narrowed(name.units())?, out, size)),
    )
}

/// `BOOL K32GetModuleInformation(HANDLE hProcess, HMODULE hModule,
/// LPMODULEINFO lpmodinfo, DWORD cb)`: base, image size and entry point;
/// a `cb` short of `MODULEINFO` is `ERROR_INSUFFICIENT_BUFFER` (native run 52289337856,
/// as is `ERROR_NOACCESS` for a bad place).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleInformation(
    process: Handle,
    module: HModule,
    info: GuestPtr<ModuleInfo>,
    size: u32,
) -> u32 {
    boolean(of_this_process(process).and_then(|()| {
        if (size as usize) < size_of::<ModuleInfo>() {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        hand(info, &[Module::find(module, Name::Base)?.info], NOACCESS)
    }))
}

// ------------------------------------------------------------ memory

/// The largest working set and commit a query has seen.
static PEAKS: SpinLock<(u64, u64)> = SpinLock::new((0, 0));

/// The memory counters of `process`, which is this one.
pub(crate) fn memory_info(process: Handle) -> R<ProcessMemoryCountersEx> {
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_PRIVATE: u32 = 0x2_0000;
    of_this_process(process)?;
    let (mut committed, mut private, mut at) = (0u64, 0u64, 0u64);
    loop {
        let mut region = MemoryBasicInformation::default();
        let (to, size) = (GuestPtr::of(&mut region).cast(), size_of::<MemoryBasicInformation>());
        let place = GuestPtr::new(at);
        let status = ntdll::NtQueryVirtualMemory(CURRENT_PROCESS, place, 0, to, size, GuestPtr::null());
        if status != NtStatus::SUCCESS || region.region_size == 0 {
            break;
        }
        if region.state == MEM_COMMIT {
            committed += wide(region.region_size);
            if region.type_ == MEM_PRIVATE {
                private += wide(region.region_size);
            }
        }
        match region.base_address.checked_add(region.region_size) {
            Some(next) if wide(next) > at => at = wide(next),
            _ => break,
        }
    }
    let (peak_working_set, peak_commit) = PEAKS.with(|peaks| {
        *peaks = (peaks.0.max(committed), peaks.1.max(private));
        *peaks
    });
    Ok(ProcessMemoryCountersEx {
        cb: size_of::<ProcessMemoryCountersEx>() as u32,
        working_set_size: narrow(committed),
        peak_working_set_size: narrow(peak_working_set),
        pagefile_usage: narrow(private),
        peak_pagefile_usage: narrow(peak_commit),
        private_usage: narrow(private),
        ..Default::default()
    })
}

/// `BOOL K32GetProcessMemoryInfo(HANDLE Process, PPROCESS_MEMORY_COUNTERS
/// ppsmemCounters, DWORD cb)`: `PROCESS_MEMORY_COUNTERS` (72 bytes,
/// 40 in 32-bit code) or `_EX` (80, 44), from the calling process's address space as
/// `NtQueryVirtualMemory` walks it. minwine has no residency or page-fault
/// counts: `WorkingSetSize` is every committed byte, `PagefileUsage` and
/// `PrivateUsage` the committed private bytes, the peaks the largest
/// values a query has seen, and the fault and pool counts 0 (inferred, a
/// partial answer). A `cb` short of the first is `ERROR_INSUFFICIENT_BUFFER`.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetProcessMemoryInfo(
    process: Handle,
    counters: GuestPtr<ProcessMemoryCountersEx>,
    size: u32,
) -> u32 {
    const SHORT: usize = core::mem::offset_of!(ProcessMemoryCountersEx, private_usage);
    boolean(memory_info(process).and_then(|mut info| {
        let filled = (size as usize).min(size_of::<ProcessMemoryCountersEx>());
        if filled < SHORT {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        info.cb = filled as u32;
        ptr::copy_places(counters.cast::<u8>(), GuestPtr::of(&mut info).cast(), filled as usize);
        Ok(())
    }))
}

/// `BOOL ReadProcessMemory(HANDLE hProcess, LPCVOID lpBaseAddress, LPVOID
/// lpBuffer, SIZE_T nSize, SIZE_T *lpNumberOfBytesRead)` (D771): the
/// memory of the calling process or of one it debugs (D1326); any other
/// process's handle is `ERROR_NOT_SUPPORTED`. A range with a page that cannot be read copies
/// nothing and is `ERROR_PARTIAL_COPY`, 0 bytes read, for an unmapped
/// address and across a page's end alike (observed, native run
/// 48516471360, D778). A buffer that cannot be written is no fault: it is
/// `ERROR_PARTIAL_COPY`, with the bytes before its first such page read and
/// counted (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn ReadProcessMemory(
    process: Handle,
    base: GuestPtr<u8>,
    buffer: GuestPtr<u8>,
    size: usize,
    read: GuestPtr<usize>,
) -> u32 {
    if !read.is_null() {
        read.write(0);
    }
    // The memory calls take a handle of another process only (D1326).
    let process = match of_this_process(process) {
        Ok(()) if granted(process) & PROCESS_VM_READ == 0 => return boolean(Err(Win32::ACCESS_DENIED)),
        Ok(()) => CURRENT_PROCESS,
        Err(_) => process,
    };
    boolean(check(ntdll::NtReadVirtualMemory(process, base, buffer, size, read)))
}

// ------------------------------------------------------------ M11 (D832)

/// `PROCESS_QUERY_INFORMATION` and `PROCESS_VM_READ`, which listing a
/// process's modules needs (Learn).
pub(crate) const PROCESS_QUERY_INFORMATION: u32 = 0x400;
pub(crate) const PROCESS_VM_READ: u32 = 0x10;
/// `LIST_MODULES_32BIT` and `LIST_MODULES_64BIT`.
const LIST_MODULES_32BIT: u32 = 0x1;
const LIST_MODULES_64BIT: u32 = 0x2;

/// The access that `h` grants, 0 for a handle of nothing; every right for the
/// pseudo handle.
pub(crate) fn granted(h: Handle) -> u32 {
    if h == CURRENT_PROCESS {
        return u32::MAX;
    }
    let mut basic = ObjectBasicInformation::default();
    let (at, size) = (GuestPtr::of(&mut basic).cast(), size_of::<ObjectBasicInformation>() as u32);
    match ntdll::NtQueryObject(h, 0, at, size, GuestPtr::null()) {
        NtStatus::SUCCESS => basic.granted_access,
        _ => 0,
    }
}

/// `BOOL K32EnumProcessModulesEx(HANDLE hProcess, HMODULE *lphModule, DWORD
/// cb, LPDWORD lpcbNeeded, DWORD dwFilterFlag)` (D832). Native run
/// 48995863837 (`psapi-ex-*`): `LIST_MODULES_DEFAULT` (0) and
/// `LIST_MODULES_64BIT` list as `K32EnumProcessModules`;
/// `LIST_MODULES_32BIT` alone lists nothing (needed 0) and succeeds with
/// `ERROR_PARTIAL_COPY` set, as `LIST_MODULES_ALL` (and 0xFF) does after
/// the full list; 4 is `ERROR_INVALID_PARAMETER`; a NULL `lpcbNeeded` is
/// `ERROR_NOACCESS`; a bad handle `ERROR_INVALID_HANDLE`; a handle without
/// `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` `ERROR_ACCESS_DENIED`. The
/// rule over the flag bits (inferred from those values): no bit of 3 set
/// but some other bit is invalid; bit 0x2, or 0, lists the 64-bit modules;
/// bit 0x1 sets `ERROR_PARTIAL_COPY`, this process having no 32-bit ones.
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumProcessModulesEx(
    process: Handle,
    modules: GuestPtr<HModule>,
    size: u32,
    needed: GuestPtr<u32>,
    filter: u32,
) -> u32 {
    const ACCESS: u32 = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ;
    let list = || {
        of_this_process(process)?;
        if granted(process) & ACCESS != ACCESS {
            return Err(Win32::ACCESS_DENIED);
        }
        // 32-bit code lists its modules whatever it says (Learn, and native
        // run 52289337856 for 4).
        if cfg!(target_pointer_width = "32") {
            return give_modules(process, modules, size, needed);
        }
        if filter & (LIST_MODULES_32BIT | LIST_MODULES_64BIT) == 0 && filter != 0 {
            return Err(Win32::INVALID_PARAMETER);
        }
        if filter == 0 || filter & LIST_MODULES_64BIT != 0 {
            give_modules(process, modules, size, needed)?;
        } else {
            hand(needed, &[0], NOACCESS)?;
        }
        if filter & LIST_MODULES_32BIT != 0 {
            set_last(PARTIAL_COPY);
        }
        Ok(())
    };
    boolean(list())
}

// ------------------------------------------------------------ the processes

/// The process list `NtQuerySystemInformation(SystemProcessInformation)`
/// gives (D832), a copy of our own.
struct Processes(Vec<u64, ProcessHeap>);

impl Processes {
    fn ask() -> R<Processes> {
        const CLASS: u32 = nt_types::memory::SYSTEM_PROCESS_INFORMATION;
        let mut size = 0;
        let mut status = ntdll::NtQuerySystemInformation(CLASS, GuestPtr::null(), 0, GuestPtr::of(&mut size));
        // A few tries: the list can grow between the size query and the copy.
        for _ in 0..4 {
            let room = size.saturating_add(4096).next_multiple_of(8);
            let mut list = zeroed::<u64>(room as usize / 8)?;
            let at = ptr::start_of_mut(&mut list).cast();
            status = ntdll::NtQuerySystemInformation(CLASS, at, room, GuestPtr::of(&mut size));
            if status == NtStatus::SUCCESS {
                return Ok(Processes(list));
            }
        }
        Err(of_status(status))
    }

    fn iter(&self) -> impl Iterator<Item = SystemProcessInformation> {
        let first = ptr::start_of(&self.0).cast::<SystemProcessInformation>();
        let entries = core::iter::successors(Some((first, first.read())), |(at, entry)| {
            let next = at.cast::<u8>().add(entry.next_entry_offset as usize).cast();
            (entry.next_entry_offset != 0).then(|| (next, GuestPtr::read(next)))
        });
        entries.map(|(_, entry)| entry)
    }
}

/// `BOOL K32EnumProcesses(DWORD *lpidProcess, DWORD cb, LPDWORD
/// lpcbNeeded)`: the ids of `SystemProcessInformation`'s list (D1220), as
/// many as fit; `*lpcbNeeded` is the bytes written (Learn). A place that cannot
/// be written is `ERROR_NOACCESS` (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumProcesses(ids: GuestPtr<u32>, size: u32, needed: GuestPtr<u32>) -> u32 {
    boolean(Processes::ask().and_then(|processes| {
        let fit = processes.iter().count().min(size as usize / size_of::<u32>());
        let mut list = with_room(fit)?;
        list.extend(processes.iter().take(fit).map(|process| wide_s(process.unique_process_id) as u32));
        hand(ids, &list, NOACCESS)?;
        hand(needed, &[size_of_val(&list[..]) as u32], NOACCESS)
    }))
}

/// `BOOL K32GetPerformanceInfo(PPERFORMANCE_INFORMATION
/// pPerformanceInformation, DWORD cb)` (D832). Native run 48995863837
/// (`perf-*`): a `cb` short of the 104-byte structure is `ERROR_BAD_LENGTH`
/// with nothing written; a larger one fills the 104 bytes; `cb` is written
/// back as 104; NULL faults. The page counts are `GlobalMemoryStatusEx`'s
/// in pages, as the run relates them: physical total and available,
/// commit limit the page file's total, commit total (and peak) its used
/// part (0 in minwine, which reports the page file as free). minwine has
/// no system cache or kernel pools (0). The counts are the process list's.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetPerformanceInfo(info: GuestPtr<PerformanceInformation>, size: u32) -> u32 {
    boolean(performance(size).map(|performance| info.write(performance)))
}

fn performance(size: u32) -> R<PerformanceInformation> {
    if (size as usize) < size_of::<PerformanceInformation>() {
        return Err(BAD_LENGTH);
    }
    let page = nt_types::layout::PAGE_SIZE;
    let memory = crate::memory::Memory::ask().map_err(|_| Win32::INVALID_PARAMETER)?.physical;
    // The counts of the process list. A process listed without its threads
    // still has one (inferred).
    let (mut processes, mut threads, mut handles) = (0, 0, 0);
    if let Ok(list) = Processes::ask() {
        for process in list.iter() {
            processes += 1;
            threads += process.number_of_threads.max(1);
            handles += process.handle_count;
        }
    }
    Ok(PerformanceInformation {
        cb: size_of::<PerformanceInformation>() as u32,
        commit_limit: narrow(memory / page),
        physical_total: narrow(memory / page),
        physical_available: narrow(memory / page),
        page_size: narrow(page),
        handle_count: handles,
        process_count: processes,
        thread_count: threads,
        ..Default::default()
    })
}

/// `BOOL GetProcessHandleCount(HANDLE hProcess, PDWORD pdwHandleCount)`
/// (D832): `NtQueryInformationProcess(ProcessHandleCount)`. Native run
/// 48995863837 (`handles-*`): it follows a handle created and closed; a
/// bad handle and a thread handle are `ERROR_INVALID_HANDLE`; a limited
/// handle works; a NULL count faults.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessHandleCount(process: Handle, count: GuestPtr<u32>) -> u32 {
    let handles = nt::process_information(process, nt_types::memory::PROCESS_HANDLE_COUNT).map_err(of_status);
    boolean(handles.map(|n| count.write(n)))
}
