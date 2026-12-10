//! The process status functions (`psapi.h`, D771), kernelbase's as
//! `api-ms-win-core-psapi` hosts them, kernel32 forwarding: the modules of
//! the calling process from its loader list, read under the loader lock.
//!
//! minwine does not read another process's loader list and has no list of
//! the system's processes (the `toolhelp-system` limit, D738):
//! `K32EnumProcesses` lists the calling process only, and the module
//! functions given another process's handle fail with
//! `ERROR_NOT_SUPPORTED`.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, write_u32, write_u64};
use nt_types::abi::{LdrDataTableEntry, ModuleInfo, Peb, PebLdrData, UnicodeString};

use crate::base::{self, TRUE, err, fail};
use crate::imports;

/// The process `h` is the calling one: its pseudo handle, or a handle
/// whose process id is ours. `Err` is the Win32 error to fail with.
pub(crate) fn own(h: u64) -> Result<(), u32> {
    if h == u64::MAX {
        return Ok(());
    }
    match crate::create::GetProcessId(h) {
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
    let ldr = GuestPtr::<PebLdrData>::new(field!(ptr::peb(), Peb.ldr).read());
    let head = field!(ldr, PebLdrData.in_load_order_module_list).addr();
    let mut link = ptr::read_u64(head);
    while link != head && link != 0 {
        if !f(GuestPtr::new(link)) {
            break;
        }
        link = ptr::read_u64(link);
    }
    if locked {
        imports::LdrUnlockLoaderLock(0, cookie);
    }
}

/// The loader entry of `module` (NULL: the exe) in the calling process.
fn entry(module: u64) -> Option<GuestPtr<LdrDataTableEntry>> {
    let base = if module == 0 { field!(ptr::peb(), Peb.image_base_address).read() } else { module };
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
/// lpcbNeeded)`: the calling process's id, if it fits; `*lpcbNeeded` is
/// the bytes written (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumProcesses(ids: u64, cb: u32, needed: u64) -> u32 {
    let mut written = 0;
    if cb >= 4 {
        write_u32(ids, crate::process::GetCurrentProcessId());
        written = 4;
    }
    write_u32(needed, written);
    TRUE
}

/// `BOOL K32EnumProcessModules(HANDLE hProcess, HMODULE *lphModule, DWORD
/// cb, LPDWORD lpcbNeeded)`: the module handles that fit, in load order;
/// `*lpcbNeeded` is the bytes all of them need (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumProcessModules(h: u64, modules: u64, cb: u32, needed: u64) -> u32 {
    if let Err(e) = own(h) {
        return fail(e);
    }
    let (fit, mut n) = (u64::from(cb / 8), 0u64);
    each_module(|e| {
        if n < fit {
            GuestPtr::<u64>::new(modules).add(n as usize).write(field!(e, LdrDataTableEntry.dll_base).read());
        }
        n += 1;
        true
    });
    write_u32(needed, (8 * n) as u32);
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
pub extern "system" fn K32GetModuleBaseNameW(h: u64, module: u64, out: u64, size: u32) -> u32 {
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
pub extern "system" fn K32GetModuleBaseNameA(h: u64, module: u64, out: u64, size: u32) -> u32 {
    let mut w = [0u16; 261];
    let n = K32GetModuleBaseNameW(h, module, addr_of(&mut w), w.len() as u32);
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
pub extern "system" fn K32GetModuleFileNameExW(h: u64, module: u64, out: u64, size: u32) -> u32 {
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
pub extern "system" fn K32GetModuleInformation(h: u64, module: u64, info: u64, cb: u32) -> u32 {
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
        _pad0: 0,
        entry_point: field!(e, LdrDataTableEntry.entry_point).read(),
    });
    TRUE
}

/// The largest working set and commit a query has seen.
static PEAKS: guest_common::sync::SpinLock<(u64, u64)> = guest_common::sync::SpinLock::new((0, 0));

/// `BOOL K32GetProcessMemoryInfo(HANDLE Process, PPROCESS_MEMORY_COUNTERS
/// ppsmemCounters, DWORD cb)`: `PROCESS_MEMORY_COUNTERS` (72 bytes) or
/// `_EX` (80), from the calling process's address space as
/// `NtQueryVirtualMemory` walks it. minwine has no residency or page-fault
/// counts: `WorkingSetSize` is every committed byte, `PagefileUsage` and
/// `PrivateUsage` the committed private bytes, the peaks the largest
/// values a query has seen, and the fault and pool counts 0 (inferred, a
/// partial answer). A `cb` short of 72 is `ERROR_INSUFFICIENT_BUFFER`.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetProcessMemoryInfo(h: u64, counters: u64, cb: u32) -> u32 {
    use nt_types::abi::{MemoryBasicInformation, Plain, ProcessMemoryCountersEx};
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_PRIVATE: u32 = 0x2_0000;
    if let Err(e) = own(h) {
        return fail(e);
    }
    if cb < 72 {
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
            committed += mbi.region_size;
            if mbi.type_ == MEM_PRIVATE {
                private += mbi.region_size;
            }
        }
        match mbi.base_address.checked_add(mbi.region_size) {
            Some(next) if next > at => at = next,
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
        working_set_size: committed,
        peak_working_set_size: peak_ws,
        pagefile_usage: private,
        peak_pagefile_usage: peak_pf,
        private_usage: private,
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
            Some(next) if next > at => at = next,
            _ => break,
        }
    }
    at.min(end) - start
}

/// `BOOL ReadProcessMemory(HANDLE hProcess, LPCVOID lpBaseAddress, LPVOID
/// lpBuffer, SIZE_T nSize, SIZE_T *lpNumberOfBytesRead)` (D771): the
/// calling process's memory only (another process's handle is
/// `ERROR_NOT_SUPPORTED`). A range with a page that cannot be read copies
/// nothing and is `ERROR_PARTIAL_COPY`, 0 bytes read, for an unmapped
/// address and across a page's end alike (observed, native run
/// 48516471360, D778).
#[unsafe(no_mangle)]
pub extern "system" fn ReadProcessMemory(h: u64, base: u64, buffer: u64, size: u64, read: u64) -> u32 {
    const ERROR_PARTIAL_COPY: u32 = 299;
    if read != 0 {
        write_u64(read, 0);
    }
    if let Err(e) = own(h) {
        return fail(e);
    }
    if readable(base, size) != size {
        return fail(ERROR_PARTIAL_COPY);
    }
    if size > 0 {
        ptr::copy(buffer, base, size);
    }
    if read != 0 {
        write_u64(read, size);
    }
    TRUE
}
