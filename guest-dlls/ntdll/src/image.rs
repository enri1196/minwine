//! Image headers and the loader's lists, read in guest memory (M4):
//! `RtlImageNtHeader` and friends, `RtlPcToFileHeader`,
//! `LdrFindEntryForAddress`, `LdrGetDllFullName`, `LdrGetDllHandleEx`,
//! `RtlFindExportedRoutineByName`.
//!
//! The runtime keeps the LDR lists (D55); here they are only read, as
//! Windows code reads them.

use core::mem::offset_of;

use nt_types::NtStatus;
use nt_types::abi::{LdrDataTableEntry, ListEntry, Peb, PebLdrData, UnicodeString};

use guest_common::field;
use pe_core::image::{
    Format, IMAGE_DIRECTORY_ENTRY_EXPORT, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageExportDirectory, ImageHeaders,
    Infallibly, OPTIONAL_HEADER, Section,
};

use crate::ptr::{self, GuestImage, GuestPtr, GuestSlice, addr_of, write_ptr};
use crate::strings::set;
use crate::stubs;
use nt_types::Ptr;

/// Longest list followed (bounds a corrupt list).
const MAX_ENTRIES: usize = 1024;

type Entry = GuestPtr<LdrDataTableEntry>;

/// The entries of the load-order list.
pub(crate) fn entries() -> impl Iterator<Item = Entry> {
    list(offset_of!(PebLdrData, in_load_order_module_list), offset_of!(LdrDataTableEntry, in_load_order_links))
}

/// The bases of the modules in the order of their initialisation, which the
/// program is not part of.
pub(crate) fn init_order() -> impl Iterator<Item = Ptr> {
    let (head, links) = (
        offset_of!(PebLdrData, in_initialization_order_module_list),
        offset_of!(LdrDataTableEntry, in_initialization_order_links),
    );
    list(head, links).map(|e| field!(e, LdrDataTableEntry.dll_base).read())
}

/// The entries of the list whose head is at `head` of the `PEB_LDR_DATA` and
/// whose links are at `links` of each entry.
fn list(head: usize, links: usize) -> impl Iterator<Item = Entry> {
    let ldr = GuestPtr::<PebLdrData>::new(nt_types::wide(field!(ptr::peb(), Peb.ldr).read()));
    let head = ldr.addr() + head as u64;
    let flink = |at: u64| nt_types::wide(field!(GuestPtr::<ListEntry>::new(at), ListEntry.flink).read());
    let mut link = if ldr.is_null() { head } else { flink(head) };
    let mut n = 0;
    core::iter::from_fn(move || {
        if ldr.is_null() || link == head || link == 0 || n >= MAX_ENTRIES {
            return None;
        }
        n += 1;
        let entry = Entry::new(link - links as u64);
        link = flink(link);
        Some(entry)
    })
}

/// The LDR entry of the module containing `addr`.
pub(crate) fn entry_for(addr: u64) -> Option<Entry> {
    entries().find(|&e| {
        let base = field!(e, LdrDataTableEntry.dll_base).read();
        let size = field!(e, LdrDataTableEntry.size_of_image).read() as u64;
        addr >= nt_types::wide(base) && addr - nt_types::wide(base) < size
    })
}

/// `NTSTATUS LdrFindEntryForAddress(PVOID Address, PLDR_DATA_TABLE_ENTRY *TableEntry)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindEntryForAddress(addr: Ptr, entry: Ptr) -> u32 {
    let addr = nt_types::wide(addr);
    let entry = nt_types::wide(entry);
    match entry_for(addr) {
        Some(e) => {
            write_ptr(entry, e.addr());
            NtStatus::SUCCESS.to_raw()
        }
        None => NtStatus::NO_MORE_ENTRIES.to_raw(),
    }
}

/// `NTSTATUS LdrEnumerateLoadedModules(BOOLEAN ReservedFlag,
/// PLDR_ENUM_CALLBACK EnumProc, PVOID Context)` (D1010): `EnumProc(Entry,
/// Context, &Stop)` for each module in load order until it sets `Stop`. A
/// set reserved flag or a NULL callback is `STATUS_INVALID_PARAMETER`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LdrEnumerateLoadedModules(reserved: u8, callback: Ptr, context: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    if reserved != 0 || callback == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let mut stop = 0u8;
    for e in entries() {
        ptr::call3(callback, e.addr(), context, addr_of(&mut stop));
        if stop != 0 {
            break;
        }
    }
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS LdrGetDllFullName(PVOID DllHandle, PUNICODE_STRING FullDllName)`:
/// NULL means the exe.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllFullName(module: Ptr, full: Ptr) -> u32 {
    let module = nt_types::wide(module);
    let full = GuestPtr::<UnicodeString>::new(nt_types::wide(full));
    let base = if module == 0 { field!(ptr::peb(), Peb.image_base_address).read() } else { nt_types::narrow(module) };
    let Some(e) = entries().find(|&e| field!(e, LdrDataTableEntry.dll_base).read() == base) else {
        return NtStatus::DLL_NOT_FOUND.to_raw();
    };
    let name = field!(e, LdrDataTableEntry.full_dll_name).read();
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
pub extern "system" fn LdrGetDllHandleEx(flags: u32, path: Ptr, chars: Ptr, name: Ptr, handle: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let chars = nt_types::wide(chars);
    let name = nt_types::wide(name);
    let handle = nt_types::wide(handle);
    if flags & !3 != 0 || flags == 3 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let mut h = 0u64;
    let s = stubs::LdrGetDllHandle(
        nt_types::narrow(path),
        nt_types::narrow(chars),
        nt_types::narrow(name),
        nt_types::narrow(addr_of(&mut h)),
    );
    if s != 0 {
        return s;
    }
    if flags & 1 == 0 {
        let s = stubs::LdrAddRefDll(if flags & 2 != 0 { 1 } else { 0 }, nt_types::narrow(h));
        if s != 0 {
            return s;
        }
    }
    write_ptr(handle, h);
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ headers

/// The NT headers at `nt`, read in guest memory through
/// `pe_core::image`'s view (D688 rule 5).
pub(crate) fn headers(nt: u64) -> ImageHeaders<'static, GuestImage> {
    ImageHeaders::new(&GuestImage, nt)
}

/// The NT headers of the image at `base`, if its DOS and PE signatures are
/// right and `e_lfanew` stays within `limit` bytes.
fn nt_headers(base: u64, limit: u64) -> Option<u64> {
    if base == 0 || ImageHeaders::dos_magic(&GuestImage, base).infallible() != IMAGE_DOS_SIGNATURE {
        return None;
    }
    let lfanew = u64::from(ImageHeaders::e_lfanew(&GuestImage, base).infallible());
    // The signature and the file header must fit.
    if lfanew >= limit || lfanew + OPTIONAL_HEADER as u64 > limit {
        return None;
    }
    let h = headers(base + lfanew);
    (h.signature().infallible() == IMAGE_NT_SIGNATURE).then_some(h.nt())
}

/// `PIMAGE_NT_HEADERS RtlImageNtHeader(PVOID Base)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageNtHeader(base: Ptr) -> u64 {
    let base = nt_types::wide(base);
    nt_headers(base, 0x1000_0000).unwrap_or(0)
}

/// `NTSTATUS RtlImageNtHeaderEx(ULONG Flags, PVOID Base, ULONG64 Size,
/// PIMAGE_NT_HEADERS *OutHeaders)`: flag 1 skips the size check.
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageNtHeaderEx(flags: u32, base: Ptr, size: u64, out: Ptr) -> u32 {
    let base = nt_types::wide(base);
    let out = nt_types::wide(out);
    if out == 0 || flags & !1 != 0 || base == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    write_ptr(out, 0);
    let limit = if flags & 1 != 0 { 0x1000_0000 } else { size };
    match nt_headers(base, limit) {
        Some(nt) => {
            write_ptr(out, nt);
            NtStatus::SUCCESS.to_raw()
        }
        None => NtStatus::INVALID_IMAGE_FORMAT.to_raw(),
    }
}

/// The sections, at most 96, of the NT headers at `nt`.
fn sections(nt: u64) -> impl Iterator<Item = Section<'static, GuestImage>> {
    let h = headers(nt);
    let count = u64::from(h.number_of_sections().infallible());
    let table = h.section_table(h.size_of_optional_header().infallible());
    (0..count.min(96)).map(move |i| h.section(table, i))
}

/// The section of the NT headers at `nt` holding `rva`: the first of at
/// most 96 whose `VirtualAddress` and the larger of `SizeOfRawData` and
/// `VirtualSize` cover it.
pub(crate) fn section_of(nt: u64, rva: u32) -> Option<Section<'static, GuestImage>> {
    sections(nt).find(|s| {
        let va = s.virtual_address().infallible();
        let size = s.size_of_raw_data().infallible().max(s.virtual_size().infallible());
        rva >= va && rva - va < size
    })
}

/// `PIMAGE_SECTION_HEADER RtlImageRvaToSection(PIMAGE_NT_HEADERS NtHeaders, PVOID Base,
/// ULONG Rva)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageRvaToSection(nt: Ptr, _base: Ptr, rva: u32) -> u64 {
    let nt = nt_types::wide(nt);
    let _base = nt_types::wide(_base);
    section_of(nt, rva).map_or(0, |s| s.addr())
}

/// `PVOID RtlAddressInSectionTable(PIMAGE_NT_HEADERS NtHeaders, PVOID
/// BaseOfImage, ULONG VirtualAddress)`: where the file mapped flat at
/// `BaseOfImage` has the bytes of an RVA, "using SizeOfRawData, not
/// VirtualSize, when deciding whether an RVA belongs to a section" (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddressInSectionTable(nt: Ptr, base: Ptr, rva: u32) -> Ptr {
    let raw_offset = |s: Section<'static, GuestImage>| {
        let offset = rva.checked_sub(s.virtual_address().infallible())?;
        let inside = offset < s.size_of_raw_data().infallible();
        inside.then(|| s.pointer_to_raw_data().infallible() + offset)
    };
    let found = sections(nt_types::wide(nt)).find_map(raw_offset);
    found.map_or(0, |at| nt_types::narrow(nt_types::wide(base) + u64::from(at)))
}

/// `PVOID RtlImageRvaToVa(PIMAGE_NT_HEADERS NtHeaders, PVOID Base, ULONG Rva,
/// PIMAGE_SECTION_HEADER *LastRvaSection)`: for an image read as a file.
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageRvaToVa(nt: Ptr, base: Ptr, rva: u32, last: Ptr) -> u64 {
    let nt = nt_types::wide(nt);
    let base = nt_types::wide(base);
    let last = nt_types::wide(last);
    let Some(s) = section_of(nt, rva) else { return 0 };
    if last != 0 {
        write_ptr(last, s.addr());
    }
    base + (rva - s.virtual_address().infallible()) as u64 + s.pointer_to_raw_data().infallible() as u64
}

/// `PVOID RtlImageDirectoryEntryToData(PVOID Base, BOOLEAN MappedAsImage,
/// USHORT DirectoryEntry, PULONG Size)`: a PE32+ or a PE32 image (an x86
/// image mapped as an image section or a file, D445).
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageDirectoryEntryToData(base: Ptr, mapped: u8, entry: u16, size: Ptr) -> u64 {
    let base = nt_types::wide(base);
    let size = nt_types::wide(size);
    // A data-file mapping has bit 0 of the base set.
    let b = base & !1;
    let Some(nt) = nt_headers(b, 0x1000_0000) else { return 0 };
    let h = headers(nt);
    // NumberOfRvaAndSizes and the directory array of each header format.
    let Some(format) = Format::of(h.magic().infallible()) else { return 0 };
    if u32::from(entry) >= h.number_of_rva_and_sizes(format).infallible() {
        return 0;
    }
    let dir = h.data_directory(format, u32::from(entry)).infallible();
    if dir.virtual_address == 0 {
        return 0;
    }
    if size != 0 {
        ptr::write_u32(size, dir.size);
    }
    let rva = dir.virtual_address;
    if mapped != 0 && base & 1 == 0 {
        b + rva as u64
    } else {
        RtlImageRvaToVa(nt_types::narrow(nt), nt_types::narrow(b), rva, 0)
    }
}

/// `PVOID RtlFindExportedRoutineByName(PVOID DllBase, PCSTR RoutineName)`:
/// a binary search of the export names; a forwarder's string is returned
/// as is.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindExportedRoutineByName(base: Ptr, name: Ptr) -> u64 {
    let base = nt_types::wide(base);
    let name = nt_types::wide(name);
    let mut size = 0u32;
    let dir = RtlImageDirectoryEntryToData(
        nt_types::narrow(base),
        1,
        IMAGE_DIRECTORY_ENTRY_EXPORT as u16,
        nt_types::narrow(addr_of(&mut size)),
    );
    if dir == 0 {
        return 0;
    }
    let dir = GuestPtr::<ImageExportDirectory>::new(dir);
    let count = field!(dir, ImageExportDirectory.number_of_names).read() as usize;
    let functions = field!(dir, ImageExportDirectory.address_of_functions).read();
    let names = field!(dir, ImageExportDirectory.address_of_names).read();
    let ordinals = field!(dir, ImageExportDirectory.address_of_name_ordinals).read();
    let rva = |r: u32| base + r as u64;
    let count = count.min(65536);
    // The name RVAs (sorted) and their ordinals, `NumberOfNames` each; the
    // functions as far as a 16-bit ordinal reaches (NumberOfFunctions is
    // not read).
    let names = GuestSlice::new(GuestPtr::<u32>::new(rva(names)), count);
    let ordinals = GuestSlice::new(GuestPtr::<u16>::new(rva(ordinals)), count);
    let functions = GuestSlice::new(GuestPtr::<u32>::new(rva(functions)), 1 << 16);
    let want = ptr::bytes(name, ptr::strlen(name));
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let at = rva(names.get(mid));
        let cand = ptr::bytes(at, ptr::strlen(at));
        match cand.cmp(want) {
            core::cmp::Ordering::Less => lo = mid + 1,
            core::cmp::Ordering::Greater => hi = mid,
            core::cmp::Ordering::Equal => {
                let ord = ordinals.get(mid);
                return rva(functions.get(usize::from(ord)));
            }
        }
    }
    0
}
