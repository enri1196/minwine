//! Image headers and the loader's lists, read in guest memory (M4):
//! `RtlImageNtHeader` and friends, `RtlPcToFileHeader`,
//! `LdrFindEntryForAddress`, `LdrGetDllFullName`, `LdrGetDllHandleEx`,
//! `RtlFindExportedRoutineByName`.
//!
//! The runtime keeps the LDR lists (D55); here they are only read, as
//! Windows code reads them.

use nt_types::NtStatus;
use nt_types::abi::UnicodeString;
use nt_types::layout::{ldr_data_table_entry as le, peb as p, peb_ldr_data as pl};

use crate::peb;
use crate::ptr::{self, GuestPtr, addr_of, read_u16, read_u32, read_u64, write_u64};
use crate::strings::set;
use crate::stubs;

/// Longest list followed (bounds a corrupt list).
const MAX_ENTRIES: usize = 1024;

/// The entries of the load-order list.
fn entries() -> impl Iterator<Item = u64> {
    let ldr = read_u64(peb() + p::LDR as u64);
    let head = ldr + pl::IN_LOAD_ORDER_MODULE_LIST as u64;
    let mut link = if ldr == 0 { head } else { read_u64(head) };
    let mut n = 0;
    core::iter::from_fn(move || {
        if ldr == 0 || link == head || link == 0 || n >= MAX_ENTRIES {
            return None;
        }
        n += 1;
        let entry = link - le::IN_LOAD_ORDER_LINKS as u64;
        link = read_u64(link);
        Some(entry)
    })
}

/// The LDR entry of the module containing `addr`.
fn entry_for(addr: u64) -> Option<u64> {
    entries().find(|&e| {
        let base = read_u64(e + le::DLL_BASE as u64);
        let size = read_u32(e + le::SIZE_OF_IMAGE as u64) as u64;
        addr >= base && addr - base < size
    })
}

/// `NTSTATUS LdrFindEntryForAddress(PVOID Address, PLDR_DATA_TABLE_ENTRY *TableEntry)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindEntryForAddress(addr: u64, entry: u64) -> u32 {
    match entry_for(addr) {
        Some(e) => {
            write_u64(entry, e);
            NtStatus::SUCCESS.to_raw()
        }
        None => NtStatus::NO_MORE_ENTRIES.to_raw(),
    }
}

/// `NTSTATUS LdrGetDllFullName(PVOID DllHandle, PUNICODE_STRING FullDllName)`:
/// NULL means the exe.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllFullName(module: u64, full: GuestPtr<UnicodeString>) -> u32 {
    let base = if module == 0 { read_u64(peb() + p::IMAGE_BASE_ADDRESS as u64) } else { module };
    let Some(e) = entries().find(|&e| read_u64(e + le::DLL_BASE as u64) == base) else {
        return NtStatus::DLL_NOT_FOUND.to_raw();
    };
    let name = GuestPtr::<UnicodeString>::new(e + le::FULL_DLL_NAME as u64).read();
    let mut out = full.read();
    let n = name.length.min(out.maximum_length.saturating_sub(2));
    ptr::copy(out.buffer.addr(), name.buffer.addr(), n as u64);
    // `n` counts bytes, and may be odd.
    GuestPtr::<u8>::new(out.buffer.addr()).add(n as usize).cast::<u16>().write(0);
    out.length = n;
    set(full, out);
    if n < name.length { NtStatus::BUFFER_TOO_SMALL.to_raw() } else { NtStatus::SUCCESS.to_raw() }
}

/// `NTSTATUS LdrGetDllHandleEx(ULONG Flags, PWSTR DllPath, PULONG DllCharacteristics,
/// PUNICODE_STRING DllName, PVOID *DllHandle)`: `UNCHANGED_REFCOUNT` (1) or
/// `PIN` (2).
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllHandleEx(flags: u32, path: u64, chars: u64, name: u64, handle: u64) -> u32 {
    if flags & !3 != 0 || flags == 3 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let mut h = 0u64;
    let s = stubs::LdrGetDllHandle(path, chars, name, addr_of(&mut h));
    if s != 0 {
        return s;
    }
    if flags & 1 == 0 {
        let s = stubs::LdrAddRefDll(if flags & 2 != 0 { 1 } else { 0 }, h);
        if s != 0 {
            return s;
        }
    }
    write_u64(handle, h);
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ headers

/// The NT headers of the image at `base`, if its DOS and PE signatures are
/// right and `e_lfanew` stays within `limit` bytes.
fn nt_headers(base: u64, limit: u64) -> Option<u64> {
    if base == 0 || read_u16(base) != 0x5A4D {
        return None;
    }
    let lfanew = read_u32(base + 0x3C) as u64;
    if lfanew >= limit || lfanew + 4 + 20 > limit {
        return None;
    }
    let nt = base + lfanew;
    (read_u32(nt) == 0x0000_4550).then_some(nt)
}

/// `PIMAGE_NT_HEADERS RtlImageNtHeader(PVOID Base)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageNtHeader(base: u64) -> u64 {
    nt_headers(base, 0x1000_0000).unwrap_or(0)
}

/// `NTSTATUS RtlImageNtHeaderEx(ULONG Flags, PVOID Base, ULONG64 Size,
/// PIMAGE_NT_HEADERS *OutHeaders)`: flag 1 skips the size check.
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageNtHeaderEx(flags: u32, base: u64, size: u64, out: u64) -> u32 {
    if out == 0 || flags & !1 != 0 || base == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    write_u64(out, 0);
    let limit = if flags & 1 != 0 { 0x1000_0000 } else { size };
    match nt_headers(base, limit) {
        Some(nt) => {
            write_u64(out, nt);
            NtStatus::SUCCESS.to_raw()
        }
        None => NtStatus::INVALID_IMAGE_FORMAT.to_raw(),
    }
}

/// The sections: (first header, count).
fn sections(nt: u64) -> (u64, u64) {
    let count = read_u16(nt + 6) as u64;
    let opt_size = read_u16(nt + 20) as u64;
    (nt + 24 + opt_size, count)
}

/// `PIMAGE_SECTION_HEADER RtlImageRvaToSection(PIMAGE_NT_HEADERS NtHeaders, PVOID Base,
/// ULONG Rva)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageRvaToSection(nt: u64, _base: u64, rva: u32) -> u64 {
    let (first, count) = sections(nt);
    (0..count.min(96))
        .map(|i| first + 40 * i)
        .find(|&s| {
            let va = read_u32(s + 12);
            let size = read_u32(s + 16).max(read_u32(s + 8));
            rva >= va && rva - va < size
        })
        .unwrap_or(0)
}

/// `PVOID RtlImageRvaToVa(PIMAGE_NT_HEADERS NtHeaders, PVOID Base, ULONG Rva,
/// PIMAGE_SECTION_HEADER *LastRvaSection)`: for an image read as a file.
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageRvaToVa(nt: u64, base: u64, rva: u32, last: u64) -> u64 {
    let s = RtlImageRvaToSection(nt, base, rva);
    if s == 0 {
        return 0;
    }
    if last != 0 {
        write_u64(last, s);
    }
    base + (rva - read_u32(s + 12)) as u64 + read_u32(s + 20) as u64
}

/// `PVOID RtlImageDirectoryEntryToData(PVOID Base, BOOLEAN MappedAsImage,
/// USHORT DirectoryEntry, PULONG Size)`: a PE32+ or a PE32 image (an x86
/// image mapped as an image section or a file, D445).
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageDirectoryEntryToData(base: u64, mapped: u8, entry: u16, size: u64) -> u64 {
    // A data-file mapping has bit 0 of the base set.
    let b = base & !1;
    let Some(nt) = nt_headers(b, 0x1000_0000) else { return 0 };
    let opt = nt + 24;
    // NumberOfRvaAndSizes and the directory array of each header format.
    let (count_at, dirs_at) = match read_u16(opt) {
        0x20B => (108, 112),
        0x10B => (92, 96),
        _ => return 0,
    };
    if entry as u32 >= read_u32(opt + count_at) {
        return 0;
    }
    let dir = opt + dirs_at + 8 * entry as u64;
    let (rva, len) = (read_u32(dir), read_u32(dir + 4));
    if rva == 0 {
        return 0;
    }
    if size != 0 {
        ptr::write_u32(size, len);
    }
    if mapped != 0 && base & 1 == 0 { b + rva as u64 } else { RtlImageRvaToVa(nt, b, rva, 0) }
}

/// `PVOID RtlFindExportedRoutineByName(PVOID DllBase, PCSTR RoutineName)`:
/// a binary search of the export names; a forwarder's string is returned
/// as is.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindExportedRoutineByName(base: u64, name: u64) -> u64 {
    let mut size = 0u32;
    let dir = RtlImageDirectoryEntryToData(base, 1, 0, addr_of(&mut size));
    if dir == 0 {
        return 0;
    }
    let (count, functions, names, ordinals) =
        (read_u32(dir + 24) as u64, read_u32(dir + 28) as u64, read_u32(dir + 32) as u64, read_u32(dir + 36) as u64);
    let want = ptr::bytes(name, ptr::strlen(name));
    let (mut lo, mut hi) = (0u64, count.min(65536));
    while lo < hi {
        let mid = (lo + hi) / 2;
        let at = base + read_u32(base + names + 4 * mid) as u64;
        let cand = ptr::bytes(at, ptr::strlen(at));
        match cand.cmp(want) {
            core::cmp::Ordering::Less => lo = mid + 1,
            core::cmp::Ordering::Greater => hi = mid,
            core::cmp::Ordering::Equal => {
                let ord = read_u16(base + ordinals + 2 * mid) as u64;
                return base + read_u32(base + functions + 4 * ord) as u64;
            }
        }
    }
    0
}
