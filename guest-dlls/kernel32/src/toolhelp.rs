//! Toolhelp module snapshots (M9 Task 46 step 2, D738), kernel32's own
//! code as on Windows (`api-ms-win-core-toolhelp` is hosted by kernel32):
//! SumatraPDF lists its own modules at startup. A snapshot is a pagefile-backed section, as
//! on Windows (inferred): a header (the entry count and the enumeration's
//! position), then one `MODULEENTRY32W` per module of the process, in load
//! order, copied under the loader lock. The snapshot handle is the
//! section's, so `CloseHandle` frees it.
//!
//! minwine has no list of the system's processes and threads, and does not
//! read another process's loader list: snapshots of processes, threads,
//! heaps, or another process's modules fail with `ERROR_NOT_SUPPORTED`
//! (`limit toolhelp-system`).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of};
use nt_types::abi::{LdrDataTableEntry, ModuleEntry32W, Peb, PebLdrData, SecurityAttributes, UnicodeString};

use crate::imports;

const FALSE: u32 = 0;
const TRUE: u32 = 1;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const ERROR_NOT_SUPPORTED: u32 = 50;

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

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// The snapshot section's header, followed by `count` [`ModuleEntry32W`]s.
    /// Only kernel32 reads it, through the snapshot handle's view.
    #[repr(C)]
    struct Header {
        /// The number of entries.
        count: u32 = 0,
        /// The index of the entry `Module32NextW` gives next.
        next: u32 = 4,
        /// Zero.
        reserved: u64 = 8,
    }
}

const PAGE_READWRITE: u32 = 0x04;
const FILE_MAP_ALL_ACCESS: u32 = 0xF001F;
const ERROR_BAD_LENGTH: u32 = 24;
const ERROR_NO_MORE_FILES: u32 = 18;

/// The process's loader list head and its first link.
fn load_order() -> (u64, u64) {
    let ldr = GuestPtr::<PebLdrData>::new(field!(ptr::peb(), Peb.ldr).read());
    let list = field!(ldr, PebLdrData.in_load_order_module_list);
    (list.addr(), GuestPtr::<u64>::new(list.addr()).read())
}

/// The next link after the entry at `link` (`InLoadOrderLinks.Flink`, the
/// entry's first field).
fn next(link: u64) -> u64 {
    GuestPtr::<u64>::new(link).read()
}

/// `us`'s text into `dst`, truncated to leave room for a NUL.
fn copy_name(dst: &mut [u16], us: GuestPtr<UnicodeString>) {
    let name = us.read();
    let n = (usize::from(name.length) / 2).min(dst.len() - 1);
    GuestSlice::new(GuestPtr::<u16>::new(name.buffer.addr()), n).read_into(&mut dst[..n]);
    dst[n] = 0;
}

/// The snapshot's entries after its header at `view`.
fn entries(view: u64) -> GuestPtr<ModuleEntry32W> {
    GuestPtr::new(view + size_of::<Header>() as u64)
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

/// `HANDLE CreateToolhelp32Snapshot(DWORD dwFlags, DWORD th32ProcessID)`
/// (D738): the current process's modules (`th32ProcessID` 0 or its own
/// id); an empty snapshot without `TH32CS_SNAPMODULE`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> u64 {
    let own = imports::GetCurrentProcessId();
    let modules = flags & TH32CS_SNAPMODULE != 0;
    if flags & (TH32CS_SNAPHEAPLIST | TH32CS_SNAPPROCESS | TH32CS_SNAPTHREAD) != 0
        || (modules && pid != 0 && pid != own)
    {
        fail(ERROR_NOT_SUPPORTED);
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
    let size = size_of::<Header>() as u64 + count * u64::from(ENTRY);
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
            let n = if modules { fill(view, own, count) } else { 0 };
            let header = GuestPtr::<Header>::new(view);
            field!(header, Header.count).write(n as u32);
            field!(header, Header.next).write(0);
            imports::UnmapViewOfFile(view);
            out = h;
        } else {
            imports::NtClose(h);
        }
    }
    imports::LdrUnlockLoaderLock(0, cookie);
    out
}

/// The next module entry of snapshot `h` into `me`, from the first when
/// `first`.
fn module_entry(h: u64, me: u64, first: bool) -> u32 {
    let me = GuestPtr::<ModuleEntry32W>::new(me);
    if me.addr() == 0 || field!(me, ModuleEntry32W.size).read() < ENTRY {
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
        me.write(entries(view).add(index as usize).read());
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

/// `BOOL Module32FirstW(HANDLE hSnapshot, LPMODULEENTRY32W lpme)`:
/// `dwSize` must be at least `sizeof(MODULEENTRY32W)` (Learn: it fails
/// otherwise; `ERROR_BAD_LENGTH` inferred).
#[unsafe(no_mangle)]
pub extern "system" fn Module32FirstW(h: u64, me: u64) -> u32 {
    module_entry(h, me, true)
}

/// `BOOL Module32NextW(HANDLE hSnapshot, LPMODULEENTRY32W lpme)`: FALSE
/// with `ERROR_NO_MORE_FILES` after the last.
#[unsafe(no_mangle)]
pub extern "system" fn Module32NextW(h: u64, me: u64) -> u32 {
    module_entry(h, me, false)
}
