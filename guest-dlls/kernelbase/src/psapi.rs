//! The process status functions (`psapi.h`, D771), kernelbase's as
//! `api-ms-win-core-psapi` hosts them, kernel32 forwarding: the modules of
//! the calling process from its loader list, read under the loader lock.
//!
//! minwine does not read another process's loader list: the module
//! functions given another process's handle fail with
//! `ERROR_NOT_SUPPORTED`. `K32EnumProcesses` lists the prefix's processes,
//! as toolhelp does (D832, D1220).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, write_ptr, write_u32};
use nt_types::abi::{LdrDataTableEntry, ModuleInfo, Peb, PebLdrData, UnicodeString};

use crate::base::{self, TRUE, err, fail};
use crate::imports;
use nt_types::{Ptr, SPtr};

/// The process `h` is the calling one: its pseudo handle, or a handle
/// whose process id is ours. `Err` is the Win32 error to fail with.
pub(crate) fn own(h: u64) -> Result<(), u32> {
    if h == u64::MAX {
        return Ok(());
    }
    match crate::create::GetProcessId(nt_types::narrow(h)) {
        0 => Err(crate::process::GetLastError()),
        id if id == crate::process::GetCurrentProcessId() => Ok(()),
        _ => Err(err::NOT_SUPPORTED),
    }
}

/// Call `f` with each module's loader entry, in load order, under the
/// loader lock, until it returns false.
fn each_module(mut f: impl FnMut(GuestPtr<LdrDataTableEntry>) -> bool) {
    let mut cookie = 0u64;
    let locked = imports::LdrLockLoaderLock(0, 0, addr_of(&mut cookie)) == 0;
    let ldr = GuestPtr::<PebLdrData>::new(nt_types::wide(field!(ptr::peb(), Peb.ldr).read()));
    let head = field!(ldr, PebLdrData.in_load_order_module_list).addr();
    let mut link = ptr::read_ptr(head);
    while link != head && link != 0 {
        if !f(GuestPtr::new(link)) {
            break;
        }
        link = ptr::read_ptr(link);
    }
    if locked {
        imports::LdrUnlockLoaderLock(0, cookie);
    }
}

/// The loader entry of `module` (NULL: the exe) in the calling process.
fn entry(module: u64) -> Option<GuestPtr<LdrDataTableEntry>> {
    let base = if module == 0 { field!(ptr::peb(), Peb.image_base_address).read() } else { nt_types::narrow(module) };
    let mut found = None;
    each_module(|e| {
        if field!(e, LdrDataTableEntry.dll_base).read() == base {
            found = Some(e);
            return false;
        }
        true
    });
    found
}

/// `BOOL K32EnumProcesses(DWORD *lpidProcess, DWORD cb, LPDWORD
/// lpcbNeeded)`: the ids of `SystemProcessInformation`'s list (D1220), as
/// many as fit; `*lpcbNeeded` is the bytes written (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumProcesses(ids: Ptr, cb: u32, needed: Ptr) -> u32 {
    use nt_types::abi::SystemProcessInformation;
    let ids = GuestPtr::<u32>::new(nt_types::wide(ids));
    let needed = nt_types::wide(needed);
    let Some(list) = process_list() else { return fail(err::NOT_ENOUGH_MEMORY) };
    let (mut at, mut count) = (list.addr(), 0);
    while count < cb / 4 {
        let p = GuestPtr::<SystemProcessInformation>::new(at).read();
        ids.add(count as usize).write(nt_types::wide_s(p.unique_process_id) as u32);
        count += 1;
        if p.next_entry_offset == 0 {
            break;
        }
        at += u64::from(p.next_entry_offset);
    }
    write_u32(needed, 4 * count);
    TRUE
}

/// `BOOL K32EnumProcessModules(HANDLE hProcess, HMODULE *lphModule, DWORD
/// cb, LPDWORD lpcbNeeded)`: the module handles that fit, in load order;
/// `*lpcbNeeded` is the bytes all of them need (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumProcessModules(h: SPtr, modules: Ptr, cb: u32, needed: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let modules = nt_types::wide(modules);
    let needed = nt_types::wide(needed);
    if let Err(e) = own(h) {
        return fail(e);
    }
    let (fit, mut n) = (u64::from(cb) / ptr::PTR_BYTES, 0u64);
    each_module(|e| {
        if n < fit {
            GuestPtr::<nt_types::Ptr>::new(modules).add(n as usize).write(field!(e, LdrDataTableEntry.dll_base).read());
        }
        n += 1;
        true
    });
    write_u32(needed, (ptr::PTR_BYTES * n) as u32);
    TRUE
}

/// Copy `name` into `out` (`size` units), truncated and NUL-terminated;
/// the units copied, the NUL excluded (Learn: "If the buffer is too small
/// ... the string is truncated").
fn copy_name(name: UnicodeString, out: u64, size: u32) -> u32 {
    if size == 0 {
        base::set_error(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    let n = (u32::from(name.length) / 2).min(size - 1);
    ptr::copy(out, name.buffer.addr(), 2 * u64::from(n));
    GuestPtr::<u16>::new(out).add(n as usize).write(0);
    n
}

/// `DWORD K32GetModuleBaseNameW(HANDLE hProcess, HMODULE hModule, LPWSTR
/// lpBaseName, DWORD nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleBaseNameW(h: SPtr, module: Ptr, out: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let module = nt_types::wide(module);
    let out = nt_types::wide(out);
    if let Err(e) = own(h) {
        return fail(e);
    }
    match entry(module) {
        Some(e) => copy_name(field!(e, LdrDataTableEntry.base_dll_name).read(), out, size),
        None => fail(err::INVALID_HANDLE),
    }
}

/// `DWORD K32GetModuleBaseNameA(HANDLE hProcess, HMODULE hModule, LPSTR
/// lpBaseName, DWORD nSize)`: the wide name in the ANSI code page,
/// truncated to the buffer, NUL-terminated. A name that does not fit
/// returns `nSize` (observed: 5 for `KERNEL32.DLL` into 5 characters,
/// native run 48516471360, D778).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleBaseNameA(h: SPtr, module: Ptr, out: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let module = nt_types::wide(module);
    let out = nt_types::wide(out);
    let mut w = [0u16; 261];
    let n = K32GetModuleBaseNameW(
        nt_types::narrow(h),
        nt_types::narrow(module),
        nt_types::narrow(addr_of(&mut w)),
        w.len() as u32,
    );
    if n == 0 {
        return 0;
    }
    if size == 0 {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let mut a = [0u8; 4 * 261];
    let len = base::to_ansi(addr_of(&mut w), n as usize, addr_of(&mut a), a.len());
    let copied = len.min(size as usize - 1);
    ptr::copy(out, addr_of(&mut a), copied as u64);
    GuestPtr::<u8>::new(out).add(copied).write(0);
    if len >= size as usize { size } else { copied as u32 }
}

/// `DWORD K32GetModuleFileNameExW(HANDLE hProcess, HMODULE hModule, LPWSTR
/// lpFilename, DWORD nSize)`: the module's full name, truncated to the
/// buffer.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleFileNameExW(h: SPtr, module: Ptr, out: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let module = nt_types::wide(module);
    let out = nt_types::wide(out);
    if let Err(e) = own(h) {
        return fail(e);
    }
    match entry(module) {
        Some(e) => copy_name(field!(e, LdrDataTableEntry.full_dll_name).read(), out, size),
        None => fail(err::INVALID_HANDLE),
    }
}

/// `BOOL K32GetModuleInformation(HANDLE hProcess, HMODULE hModule,
/// LPMODULEINFO lpmodinfo, DWORD cb)`: base, image size and entry point;
/// a `cb` short of `MODULEINFO` is `ERROR_INSUFFICIENT_BUFFER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleInformation(h: SPtr, module: Ptr, info: Ptr, cb: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let module = nt_types::wide(module);
    let info = nt_types::wide(info);
    if let Err(e) = own(h) {
        return fail(e);
    }
    if (cb as usize) < size_of::<ModuleInfo>() {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let Some(e) = entry(module) else { return fail(err::INVALID_HANDLE) };
    GuestPtr::<ModuleInfo>::new(info).write(ModuleInfo {
        base_of_dll: field!(e, LdrDataTableEntry.dll_base).read(),
        size_of_image: field!(e, LdrDataTableEntry.size_of_image).read(),
        _pad0: Default::default(),
        entry_point: field!(e, LdrDataTableEntry.entry_point).read(),
    });
    TRUE
}

/// The largest working set and commit a query has seen.
static PEAKS: guest_common::sync::SpinLock<(u64, u64)> = guest_common::sync::SpinLock::new((0, 0));

/// `BOOL K32GetProcessMemoryInfo(HANDLE Process, PPROCESS_MEMORY_COUNTERS
/// ppsmemCounters, DWORD cb)`: `PROCESS_MEMORY_COUNTERS` (72 bytes,
/// 40 in 32-bit code) or `_EX` (80, 44), from the calling process's address space as
/// `NtQueryVirtualMemory` walks it. minwine has no residency or page-fault
/// counts: `WorkingSetSize` is every committed byte, `PagefileUsage` and
/// `PrivateUsage` the committed private bytes, the peaks the largest
/// values a query has seen, and the fault and pool counts 0 (inferred, a
/// partial answer). A `cb` short of the first is `ERROR_INSUFFICIENT_BUFFER`.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetProcessMemoryInfo(h: SPtr, counters: Ptr, cb: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let counters = nt_types::wide(counters);
    use nt_types::abi::{MemoryBasicInformation, Plain, ProcessMemoryCountersEx};
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_PRIVATE: u32 = 0x2_0000;
    if let Err(e) = own(h) {
        return fail(e);
    }
    if (cb as usize) < core::mem::offset_of!(ProcessMemoryCountersEx, private_usage) {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let (mut committed, mut private, mut at) = (0u64, 0u64, 0u64);
    loop {
        let mut mbi = MemoryBasicInformation::default();
        let size = size_of::<MemoryBasicInformation>() as u64;
        if imports::NtQueryVirtualMemory(u64::MAX, at, 0, addr_of(&mut mbi), size, 0) != 0 || mbi.region_size == 0 {
            break;
        }
        if mbi.state == MEM_COMMIT {
            committed += nt_types::wide(mbi.region_size);
            if mbi.type_ == MEM_PRIVATE {
                private += nt_types::wide(mbi.region_size);
            }
        }
        match mbi.base_address.checked_add(mbi.region_size) {
            Some(next) if next > nt_types::narrow(at) => at = nt_types::wide(next),
            _ => break,
        }
    }
    let (peak_ws, peak_pf) = PEAKS.with(|p| {
        p.0 = p.0.max(committed);
        p.1 = p.1.max(private);
        *p
    });
    let filled = cb.min(size_of::<ProcessMemoryCountersEx>() as u32);
    let c = ProcessMemoryCountersEx {
        cb: filled,
        working_set_size: nt_types::narrow(committed),
        peak_working_set_size: nt_types::narrow(peak_ws),
        pagefile_usage: nt_types::narrow(private),
        peak_pagefile_usage: nt_types::narrow(peak_pf),
        private_usage: nt_types::narrow(private),
        ..Default::default()
    };
    if filled as usize == size_of::<ProcessMemoryCountersEx>() {
        GuestPtr::<ProcessMemoryCountersEx>::new(counters).write(c);
    } else {
        let mut bytes = [0u8; size_of::<ProcessMemoryCountersEx>()];
        c.write_to(&mut bytes);
        ptr::copy(counters, addr_of(&mut bytes), u64::from(filled));
    }
    TRUE
}

/// The readable bytes from `at`, up to `len`: committed pages whose
/// protection is neither `PAGE_NOACCESS` nor `PAGE_GUARD`, as
/// `NtQueryVirtualMemory` reports them.
fn readable(mut at: u64, len: u64) -> u64 {
    use nt_types::abi::MemoryBasicInformation;
    const MEM_COMMIT: u32 = 0x1000;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_GUARD: u32 = 0x100;
    let end = at.saturating_add(len);
    let start = at;
    while at < end {
        let mut mbi = MemoryBasicInformation::default();
        let size = size_of::<MemoryBasicInformation>() as u64;
        if imports::NtQueryVirtualMemory(u64::MAX, at, 0, addr_of(&mut mbi), size, 0) != 0
            || mbi.state != MEM_COMMIT
            || mbi.protect & (PAGE_NOACCESS | PAGE_GUARD) != 0
            || mbi.protect == 0
        {
            break;
        }
        match mbi.base_address.checked_add(mbi.region_size) {
            Some(next) if next > nt_types::narrow(at) => at = nt_types::wide(next),
            _ => break,
        }
    }
    at.min(end) - start
}

/// `BOOL ReadProcessMemory(HANDLE hProcess, LPCVOID lpBaseAddress, LPVOID
/// lpBuffer, SIZE_T nSize, SIZE_T *lpNumberOfBytesRead)` (D771): the
/// memory of the calling process or of one it debugs (D1326); any other
/// process's handle is `ERROR_NOT_SUPPORTED`. A range with a page that cannot be read copies
/// nothing and is `ERROR_PARTIAL_COPY`, 0 bytes read, for an unmapped
/// address and across a page's end alike (observed, native run
/// 48516471360, D778).
#[unsafe(no_mangle)]
pub extern "system" fn ReadProcessMemory(h: SPtr, base: Ptr, buffer: Ptr, size: Ptr, read: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let base = nt_types::wide(base);
    let buffer = nt_types::wide(buffer);
    let size = nt_types::wide(size);
    let read = nt_types::wide(read);
    const ERROR_PARTIAL_COPY: u32 = 299;
    if read != 0 {
        write_ptr(read, 0);
    }
    if own(h).is_err() {
        return base::bool_of(imports::NtReadVirtualMemory(h, base, buffer, size, read));
    }
    if readable(base, size) != size {
        return fail(ERROR_PARTIAL_COPY);
    }
    if size > 0 {
        ptr::copy(buffer, base, size);
    }
    if read != 0 {
        write_ptr(read, size);
    }
    TRUE
}

// ------------------------------------------------------------ M11 (D832)

/// `PROCESS_QUERY_INFORMATION` and `PROCESS_VM_READ`, which listing a
/// process's modules needs (Learn).
pub(crate) const PROCESS_QUERY_INFORMATION: u32 = 0x400;
pub(crate) const PROCESS_VM_READ: u32 = 0x10;
/// `ERROR_PARTIAL_COPY`.
const ERROR_PARTIAL_COPY: u32 = 299;
/// `LIST_MODULES_32BIT` and `LIST_MODULES_64BIT`.
const LIST_MODULES_32BIT: u32 = 0x1;
const LIST_MODULES_64BIT: u32 = 0x2;

/// The access handle `h` grants (`NtQueryObject(ObjectBasicInformation)`);
/// every right for the pseudo handle.
pub(crate) fn granted(h: u64) -> u32 {
    if h == u64::MAX {
        return u32::MAX;
    }
    let mut basic = [0u32; 14];
    let size = size_of_val(&basic) as u32;
    if imports::NtQueryObject(h, 0, addr_of(&mut basic), size, 0) != 0 {
        return 0;
    }
    basic[1]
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
pub extern "system" fn K32EnumProcessModulesEx(h: SPtr, modules: Ptr, cb: u32, needed: Ptr, filter: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let modules = nt_types::wide(modules);
    let needed = nt_types::wide(needed);
    if let Err(e) = own(h) {
        return fail(e);
    }
    let need = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ;
    if granted(h) & need != need {
        return fail(err::ACCESS_DENIED);
    }
    if filter & (LIST_MODULES_32BIT | LIST_MODULES_64BIT) == 0 && filter != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    if needed == 0 {
        return fail(err::NOACCESS);
    }
    if filter == 0 || filter & LIST_MODULES_64BIT != 0 {
        K32EnumProcessModules(nt_types::narrow(h), nt_types::narrow(modules), cb, nt_types::narrow(needed));
    } else {
        write_u32(needed, 0);
    }
    if filter & LIST_MODULES_32BIT != 0 {
        base::set_error(ERROR_PARTIAL_COPY);
    }
    TRUE
}

/// `DWORD K32GetModuleFileNameExA(HANDLE hProcess, HMODULE hModule, LPSTR
/// lpFilename, DWORD nSize)` (D832): the wide name in the ANSI code page.
/// Native run 48995863837: a buffer too short gets `nSize - 1` characters
/// and a NUL and returns `nSize - 1` (`psapi-name-ex-5-units 4`); 0 is
/// `ERROR_INSUFFICIENT_BUFFER` with the buffer untouched; a bad module or
/// process handle is `ERROR_INVALID_HANDLE`; a limited handle works.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetModuleFileNameExA(h: SPtr, module: Ptr, out: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let module = nt_types::wide(module);
    let out = nt_types::wide(out);
    let mut w = [0u16; 1024];
    let n = K32GetModuleFileNameExW(
        nt_types::narrow(h),
        nt_types::narrow(module),
        nt_types::narrow(addr_of(&mut w)),
        w.len() as u32,
    );
    if n == 0 {
        return 0;
    }
    if size == 0 {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let mut a = [0u8; 3 * 1024];
    let len = base::to_ansi(addr_of(&mut w), n as usize, addr_of(&mut a), a.len());
    let copied = len.min(size as usize - 1);
    ptr::copy(out, addr_of(&mut a), copied as u64);
    GuestPtr::<u8>::new(out).add(copied).write(0);
    copied as u32
}

/// The process list `NtQuerySystemInformation(SystemProcessInformation)`
/// gives (D832), in a heap block; `None` without memory.
pub(crate) fn process_list() -> Option<crate::imports::HeapBlock> {
    use nt_types::memory::SYSTEM_PROCESS_INFORMATION;
    let mut size = 0u32;
    imports::NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, 0, 0, addr_of(&mut size));
    // A few tries: the list can grow between the size query and the copy.
    for _ in 0..4 {
        let room = size.saturating_add(4096);
        let block = crate::imports::HeapBlock::new(u64::from(room))?;
        let s = imports::NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, block.addr(), room, addr_of(&mut size));
        if s == 0 {
            return Some(block);
        }
    }
    None
}

/// The process, thread and handle counts of [`process_list`]: each
/// process counts at least one thread (a process listed without its
/// threads still has one, inferred).
fn process_counts() -> (u32, u32, u32) {
    use nt_types::abi::SystemProcessInformation;
    let Some(list) = process_list() else { return (0, 0, 0) };
    let (mut processes, mut threads, mut handles) = (0u32, 0u32, 0u32);
    let mut at = list.addr();
    loop {
        let p = GuestPtr::<SystemProcessInformation>::new(at).read();
        processes += 1;
        threads += p.number_of_threads.max(1);
        handles += p.handle_count;
        if p.next_entry_offset == 0 {
            break;
        }
        at += u64::from(p.next_entry_offset);
    }
    (processes, threads, handles)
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
pub extern "system" fn K32GetPerformanceInfo(info: Ptr, cb: u32) -> u32 {
    let info = nt_types::wide(info);
    use nt_types::abi::PerformanceInformation;
    const ERROR_BAD_LENGTH: u32 = 24;
    if (cb as usize) < size_of::<PerformanceInformation>() {
        return fail(ERROR_BAD_LENGTH);
    }
    let page = nt_types::layout::PAGE_SIZE;
    let Some((phys, _)) = crate::memory::memory() else { return fail(err::INVALID_PARAMETER) };
    let (processes, threads, handles) = process_counts();
    GuestPtr::<PerformanceInformation>::new(info).write(PerformanceInformation {
        cb: size_of::<PerformanceInformation>() as u32,
        commit_total: 0,
        commit_limit: nt_types::narrow(phys / page),
        commit_peak: 0,
        physical_total: nt_types::narrow(phys / page),
        physical_available: nt_types::narrow(phys / page),
        page_size: nt_types::narrow(page),
        handle_count: handles,
        process_count: processes,
        thread_count: threads,
        ..Default::default()
    });
    TRUE
}

/// `BOOL GetProcessHandleCount(HANDLE hProcess, PDWORD pdwHandleCount)`
/// (D832): `NtQueryInformationProcess(ProcessHandleCount)`. Native run
/// 48995863837 (`handles-*`): it follows a handle created and closed; a
/// bad handle and a thread handle are `ERROR_INVALID_HANDLE`; a limited
/// handle works; a NULL count faults.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessHandleCount(h: SPtr, count: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let count = nt_types::wide(count);
    let mut n = 0u32;
    let s = imports::NtQueryInformationProcess(h, nt_types::memory::PROCESS_HANDLE_COUNT, addr_of(&mut n), 4, 0);
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    write_u32(count, n);
    TRUE
}
