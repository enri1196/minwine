//! Image headers and the loader's lists, read in guest memory (M4):
//! `RtlImageNtHeader` and friends, `RtlPcToFileHeader`,
//! `LdrFindEntryForAddress`, `LdrGetDllFullName`, `LdrGetDllHandleEx`,
//! `RtlFindExportedRoutineByName`.
//!
//! The runtime keeps the LDR lists (D55); here they are only read, as
//! Windows code reads them.

use core::ffi::c_void;
use core::mem::{offset_of, size_of};

use nt_types::NtStatus;
use nt_types::abi::{LdrDataTableEntry, ListEntry, Peb, PebLdrData, UnicodeString};
use nt_types::layout::PAGE_SIZE;

use guest_common::field;
use guest_common::handle::HModule;
use pe_core::image::{
    Format, IMAGE_DIRECTORY_ENTRY_EXPORT, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageDataDirectory, ImageDosHeader,
    ImageExportDirectory, ImageHeaders, ImageSectionHeader, Infallibly, OPTIONAL_HEADER, Section,
};

use crate::dllnotify::LoaderLock;
use crate::ptr::{self, FnPtr, GuestImage, GuestPtr, GuestSlice, LoadSize, try_load};
use crate::stubs;

/// Longest list followed (bounds a corrupt list).
const MAX_ENTRIES: usize = 1024;

pub(crate) type Entry = GuestPtr<LdrDataTableEntry>;

/// An `IMAGE_NT_HEADERS32` or `IMAGE_NT_HEADERS64`, read through [`headers`].
pub enum NtHeaders {}

// ------------------------------------------------------------ the modules

type Link = GuestPtr<ListEntry>;

/// One of the loader's lists: its head in the `PEB_LDR_DATA`, and where the links are in
/// an entry.
#[derive(Clone, Copy)]
struct List {
    head: Link,
    links: usize,
}

/// A walk lost its place: the entry that it stood on is no longer where it was.
struct Lost;

impl List {
    /// The list whose head is `head` bytes into the `PEB_LDR_DATA`; `None` before there is
    /// one.
    fn new(head: usize, links: usize) -> Option<List> {
        let ldr = field!(ptr::peb(), Peb.ldr).cast::<GuestPtr<u8>>().read();
        (!ldr.is_null()).then(|| List { head: ldr.add(head).cast(), links })
    }

    fn load_order() -> Option<List> {
        let head = offset_of!(PebLdrData, in_load_order_module_list);
        List::new(head, offset_of!(LdrDataTableEntry, in_load_order_links))
    }

    fn after(link: Link) -> Link {
        field!(link, ListEntry.flink).cast().read_once()
    }

    fn before(link: Link) -> Link {
        field!(link, ListEntry.blink).cast().read_once()
    }

    /// Its entries, for a caller that holds the lock.
    fn entries(self) -> impl Iterator<Item = Entry> {
        let more = move |link: &Link| *link != self.head && !link.is_null();
        core::iter::successors(Some(List::after(self.head)).filter(more), move |at| Some(List::after(*at)).filter(more))
            .take(MAX_ENTRIES)
            .map(move |link| self.entry(link))
    }

    fn entry(self, link: Link) -> Entry {
        link.cast::<u8>().sub(self.links).cast()
    }

    /// The first entry that `is` picks. With `checked`, each entry has to be behind the one
    /// that the walk came from once all of it is read.
    fn first(self, is: &impl Fn(Entry) -> bool, checked: bool) -> Result<Option<Entry>, Lost> {
        let (mut from, mut at) = (self.head, List::after(self.head));
        for _ in 0..MAX_ENTRIES {
            if at.is_null() || at == self.head {
                break;
            }
            let found = is(self.entry(at));
            let next = List::after(at);
            if checked && List::before(at) != from {
                return Err(Lost);
            }
            if found {
                return Ok(Some(self.entry(at)));
            }
            (from, at) = (at, next);
        }
        Ok(None)
    }
}

/// The entries in load order, which stay as they are while the loader's lock is held.
pub(crate) fn entries(_lock: &LoaderLock) -> impl Iterator<Item = Entry> {
    List::load_order().into_iter().flat_map(List::entries)
}

/// The modules in the order of their initialisation, which the program is not part of.
pub(crate) fn init_order(_lock: &LoaderLock) -> impl Iterator<Item = HModule> {
    let head = offset_of!(PebLdrData, in_initialization_order_module_list);
    let links = offset_of!(LdrDataTableEntry, in_initialization_order_links);
    List::new(head, links).into_iter().flat_map(List::entries).map(base_of)
}

/// The first entry in load order that `is` picks, without the loader's lock, which a
/// thread that `DllMain` waits for must not ask for. An entry's memory is never unmapped,
/// but the runtime uses that of an unloaded module for the next one, at the end of the list: a
/// walk that stood on it would miss what is between, so it begins again (D1428).
pub(crate) fn find(is: impl Fn(Entry) -> bool) -> Option<Entry> {
    /// After as many walks that lost their place, the list is one that the program
    /// changed: it is followed as it is.
    const WALKS: usize = 100;
    let list = List::load_order()?;
    (0..=WALKS).find_map(|n| list.first(&is, n < WALKS).ok()).flatten()
}

/// The module of the entry `e`.
pub(crate) fn base_of(e: Entry) -> HModule {
    field!(e, LdrDataTableEntry.dll_base).cast().read_once()
}

/// The entry of `module`, whose handle this is.
pub(crate) fn module_entry(module: HModule) -> Option<Entry> {
    find(|e| base_of(e) == module)
}

/// The LDR entry of the module containing `address`.
pub(crate) fn entry_for<T>(address: GuestPtr<T>) -> Option<Entry> {
    find(|e| {
        let size = field!(e, LdrDataTableEntry.size_of_image).read_once();
        address.addr().checked_sub(base_of(e).wide()).is_some_and(|offset| offset < u64::from(size)) // raw-address: an offset
    })
}

/// A reference to a module, given back on drop: the module stays.
pub(crate) struct ModuleRef(HModule);

impl ModuleRef {
    /// Of what is loaded at `module` now, if it is what `is` says: another DLL may have been
    /// loaded there since it was found, so it is asked once the reference keeps it. One that is
    /// unloaded, or about to be, is `STATUS_DLL_NOT_FOUND`: it is not asked for again, since the
    /// caller may be what it waits for, its own `DllMain`.
    pub(crate) fn take(module: HModule, is: impl FnOnce() -> bool) -> Result<Option<ModuleRef>, NtStatus> {
        let added = stubs::LdrAddRefDll(0, module);
        if added != NtStatus::SUCCESS {
            return Err(added);
        }
        let (own, same) = ptr::keeping(ModuleRef(module), |_| is());
        Ok(same.then_some(own))
    }

    /// The program's, at `out`.
    pub(crate) fn give(self, out: GuestPtr<HModule>) {
        let (own, ()) = ptr::keeping(self, |own| out.write(own.0));
        core::mem::forget(own);
    }
}

impl Drop for ModuleRef {
    fn drop(&mut self) {
        stubs::LdrUnloadDll(self.0);
    }
}

/// `NTSTATUS LdrFindEntryForAddress(PVOID Address, PLDR_DATA_TABLE_ENTRY *TableEntry)`:
/// `STATUS_DLL_NOT_FOUND` for an address in no module (run A35).
#[unsafe(no_mangle)]
pub extern "system" fn LdrFindEntryForAddress(address: GuestPtr<c_void>, entry: GuestPtr<Entry>) -> NtStatus {
    let Some(e) = entry_for(address) else { return NtStatus::DLL_NOT_FOUND };
    entry.write(e);
    NtStatus::SUCCESS
}

/// `PLDR_ENUM_CALLBACK`
type EnumCallback = extern "system" fn(entry: Entry, context: GuestPtr<c_void>, stop: GuestPtr<u8>);

/// `NTSTATUS LdrEnumerateLoadedModules(BOOLEAN ReservedFlag,
/// PLDR_ENUM_CALLBACK EnumProc, PVOID Context)` (D1010): `EnumProc(Entry,
/// Context, &Stop)` for each module in load order until it sets `Stop`, under the loader's
/// lock (D1428). A set reserved flag or a NULL callback is `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrEnumerateLoadedModules(
    reserved: u8,
    callback: FnPtr<EnumCallback>,
    context: GuestPtr<c_void>,
) -> NtStatus {
    let Some(callback) = callback.get().filter(|_| reserved == 0) else { return NtStatus::INVALID_PARAMETER };
    // A callback that raises lets the lock go.
    ptr::keeping(LoaderLock::take(), |lock| {
        let mut stop = 0u8;
        for e in entries(lock) {
            callback.call((e, context, GuestPtr::of(&mut stop)));
            if stop != 0 {
                break;
            }
        }
    });
    NtStatus::SUCCESS
}

/// `NTSTATUS LdrGetDllFullName(PVOID DllHandle, PUNICODE_STRING FullDllName)`:
/// NULL means the exe. As many bytes as there is room for, with
/// `STATUS_BUFFER_TOO_SMALL` if that is not the whole name; the NUL is written if it fits
/// too (run A35).
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllFullName(module: HModule, full: GuestPtr<UnicodeString>) -> NtStatus {
    let program = field!(ptr::peb(), Peb.image_base_address).cast();
    let Some(e) = module_entry(if module.is_null() { program.read() } else { module }) else {
        return NtStatus::DLL_NOT_FOUND;
    };
    let name = field!(e, LdrDataTableEntry.full_dll_name).read();
    let out = full.read();
    let to = GuestPtr::from(out.buffer).cast::<u8>();
    let n = name.length.min(out.maximum_length);
    // Bytes, which may be odd in number.
    let from = GuestSlice::new(GuestPtr::from(name.buffer).cast::<u8>(), n.into());
    from.iter().enumerate().for_each(|(i, b)| to.add(i).write(b));
    if out.maximum_length - n >= 2 {
        to.add(n.into()).cast::<u16>().write(0);
    }
    field!(full, UnicodeString.length).write(n);
    if n < name.length { NtStatus::BUFFER_TOO_SMALL } else { NtStatus::SUCCESS }
}

/// `NTSTATUS LdrGetDllHandleEx(ULONG Flags, PWSTR DllPath, PULONG DllCharacteristics,
/// PUNICODE_STRING DllName, PVOID *DllHandle)`: `UNCHANGED_REFCOUNT` (1) or
/// `PIN` (2), with which `DllHandle` may be NULL. Flag 4 changes nothing (run A35), and
/// phnt has no name for it.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllHandleEx(
    flags: u32,
    path: GuestPtr<u16>,
    characteristics: GuestPtr<u32>,
    name: GuestPtr<UnicodeString>,
    handle: GuestPtr<HModule>,
) -> NtStatus {
    /// `LDR_GET_DLL_HANDLE_EX_*`.
    const UNCHANGED_REFCOUNT: u32 = 1;
    const PIN: u32 = 2;
    /// `LDR_ADDREF_DLL_PIN`.
    const ADDREF_PIN: u32 = 1;
    const UNNAMED: u32 = 4;
    let (unchanged, pin) = (flags & UNCHANGED_REFCOUNT != 0, flags & PIN != 0);
    if flags & !(UNCHANGED_REFCOUNT | PIN | UNNAMED) != 0 || unchanged && pin || handle.is_null() && !pin {
        return NtStatus::INVALID_PARAMETER;
    }
    // Read here: a bad place is an exception.
    let mut name = name.read();
    let name = GuestPtr::of(&mut name);
    let ask = || {
        let mut module = HModule::NULL;
        let out = GuestPtr::of(&mut module);
        match stubs::LdrGetDllHandle(path, characteristics, name, out) {
            NtStatus::SUCCESS => Ok(module),
            status => Err(status),
        }
    };
    let get = || loop {
        let module = ask()?;
        if unchanged {
            handle.write(module);
            return Ok(());
        }
        let Some(own) = ModuleRef::take(module, || ask() == Ok(module))? else { continue };
        if pin {
            stubs::LdrAddRefDll(ADDREF_PIN, module);
        }
        if !handle.is_null() {
            own.give(handle);
        }
        return Ok(());
    };
    get().err().unwrap_or(NtStatus::SUCCESS)
}

// ------------------------------------------------------------ headers

/// The NT headers at `nt`, read in guest memory through
/// `pe_core::image`'s view (D688 rule 5).
pub(crate) fn headers(nt: GuestPtr<NtHeaders>) -> ImageHeaders<'static, GuestImage> {
    ImageHeaders::new(&GuestImage, nt.addr()) // raw-address: pe_core's view has numbers
}

/// What is `rva` bytes into the image mapped at `module`.
pub(crate) fn at<T>(module: HModule, rva: u32) -> GuestPtr<T> {
    GuestPtr::new(module.wide() + u64::from(rva)) // raw-address: a module starts at its handle
}

/// The NT headers of the image at `base`, if they are there and they and the DOS header
/// have the right signatures. What cannot be read is no image. With a `limit`, the image's
/// size, there has to be more than their file header before it (run A35: 0x99 bytes do for
/// headers at 0x80, 0x98 do not).
fn nt_headers(base: HModule, limit: Option<u64>) -> Option<GuestPtr<NtHeaders>> {
    /// Windows looks no further for them.
    const FURTHEST: u64 = 0x1000_0000;
    let start = at::<u8>(base, 0);
    let short = |bytes: u64| limit.is_some_and(|size| size < bytes);
    if base.is_null()
        || short(size_of::<ImageDosHeader>() as u64)
        || try_load(start, LoadSize::Two)? != u64::from(IMAGE_DOS_SIGNATURE)
    {
        return None;
    }
    let lfanew = try_load(start.add(offset_of!(ImageDosHeader, e_lfanew)), LoadSize::Four)?;
    if lfanew >= FURTHEST || short(lfanew + OPTIONAL_HEADER as u64 + 1) {
        return None;
    }
    let nt = start.add(lfanew as usize);
    (try_load(nt, LoadSize::Four)? == u64::from(IMAGE_NT_SIGNATURE)).then(|| nt.cast())
}

/// `PIMAGE_NT_HEADERS RtlImageNtHeader(PVOID Base)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageNtHeader(base: HModule) -> GuestPtr<NtHeaders> {
    nt_headers(base, None).unwrap_or(GuestPtr::null())
}

/// `NTSTATUS RtlImageNtHeaderEx(ULONG Flags, PVOID Base, ULONG64 Size,
/// PIMAGE_NT_HEADERS *OutHeaders)`: flag 1 skips the size check. Flag 2 changes nothing
/// here (run A35).
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageNtHeaderEx(
    flags: u32,
    base: HModule,
    size: u64,
    out: GuestPtr<GuestPtr<NtHeaders>>,
) -> NtStatus {
    /// `RTL_IMAGE_NT_HEADER_EX_FLAG_NO_RANGE_CHECK`.
    const NO_RANGE_CHECK: u32 = 1;
    const KNOWN: u32 = 3;
    if out.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    out.write(GuestPtr::null());
    if flags & !KNOWN != 0 || base.is_null() || base == HModule::from_wide(u64::MAX) {
        return NtStatus::INVALID_PARAMETER;
    }
    let Some(nt) = nt_headers(base, (flags & NO_RANGE_CHECK == 0).then_some(size)) else {
        return NtStatus::INVALID_IMAGE_FORMAT;
    };
    out.write(nt);
    NtStatus::SUCCESS
}

/// Can the headers at `nt` and the section table behind them be read? A file mapped flat may
/// end before they do.
pub(crate) fn headers_there(nt: GuestPtr<NtHeaders>) -> bool {
    /// The file header and a PE32+ optional header, the larger one.
    const FIXED: usize = OPTIONAL_HEADER + 240;
    let there = |from: GuestPtr<u8>, bytes: usize| {
        (0..bytes)
            .step_by(PAGE_SIZE as usize)
            .chain(bytes.checked_sub(1))
            .all(|i| try_load(from.add(i), LoadSize::One).is_some())
    };
    let start = nt.cast::<u8>();
    there(start, FIXED) && {
        let h = headers(nt);
        let table = OPTIONAL_HEADER + usize::from(h.size_of_optional_header().infallible());
        there(start, table + size_of::<ImageSectionHeader>() * usize::from(h.number_of_sections().infallible()).min(96))
    }
}

/// The sections, at most 96, of the NT headers at `nt`.
fn sections(nt: GuestPtr<NtHeaders>) -> impl Iterator<Item = Section<'static, GuestImage>> {
    let h = headers(nt);
    let count = u64::from(h.number_of_sections().infallible());
    let table = h.section_table(h.size_of_optional_header().infallible());
    (0..count.min(96)).map(move |i| h.section(table, i))
}

/// The section of a mapped image that holds `rva`: the first whose `VirtualAddress` and
/// the larger of `SizeOfRawData` and `VirtualSize` cover it.
pub(crate) fn section_of(nt: GuestPtr<NtHeaders>, rva: u32) -> Option<Section<'static, GuestImage>> {
    sections(nt).find(|s| {
        let size = s.size_of_raw_data().infallible().max(s.virtual_size().infallible());
        covers(s, size, rva)
    })
}

/// Is `rva` in the first `size` bytes of `section`?
fn covers(section: &Section<'static, GuestImage>, size: u32, rva: u32) -> bool {
    rva.checked_sub(section.virtual_address().infallible()).is_some_and(|offset| offset < size)
}

/// Does the file have a byte for `rva` in `section`?
fn in_file(section: &Section<'static, GuestImage>, rva: u32) -> bool {
    covers(section, section.size_of_raw_data().infallible(), rva)
}

/// Where the byte of `rva`, in `section`, is in the file mapped flat at `base`.
fn place(base: HModule, section: &Section<'static, GuestImage>, rva: u32) -> GuestPtr<c_void> {
    let raw = u64::from(section.pointer_to_raw_data().infallible());
    at::<u8>(base, rva - section.virtual_address().infallible()).add(raw as usize).cast()
}

/// `PIMAGE_SECTION_HEADER RtlImageRvaToSection(PIMAGE_NT_HEADERS NtHeaders, PVOID Base,
/// ULONG Rva)`: by `SizeOfRawData` alone (run A35), as the two after it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageRvaToSection(
    nt: GuestPtr<NtHeaders>,
    _base: HModule,
    rva: u32,
) -> GuestPtr<ImageSectionHeader> {
    sections(nt).find(|s| in_file(s, rva)).map_or(GuestPtr::null(), |s| GuestPtr::new(s.addr())) // raw-address: pe-core has numbers
}

/// `PVOID RtlAddressInSectionTable(PIMAGE_NT_HEADERS NtHeaders, PVOID
/// BaseOfImage, ULONG VirtualAddress)`: where the file mapped flat at
/// `BaseOfImage` has the bytes of an RVA, "using SizeOfRawData, not
/// VirtualSize, when deciding whether an RVA belongs to a section" (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddressInSectionTable(nt: GuestPtr<NtHeaders>, base: HModule, rva: u32) -> GuestPtr<c_void> {
    sections(nt).find(|s| in_file(s, rva)).map_or(GuestPtr::null(), |s| place(base, &s, rva))
}

/// `PVOID RtlImageRvaToVa(PIMAGE_NT_HEADERS NtHeaders, PVOID Base, ULONG Rva,
/// PIMAGE_SECTION_HEADER *LastRvaSection)`: for an image read as a file.
/// `LastRvaSection` gets the section, and stays as it is without one.
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageRvaToVa(
    nt: GuestPtr<NtHeaders>,
    base: HModule,
    rva: u32,
    last: GuestPtr<GuestPtr<ImageSectionHeader>>,
) -> GuestPtr<c_void> {
    let Some(s) = sections(nt).find(|s| in_file(s, rva)) else { return GuestPtr::null() };
    if !last.is_null() {
        last.write(GuestPtr::new(s.addr())); // raw-address: as above
    }
    place(base, &s, rva)
}

/// How a handle of `LoadLibraryEx` says that it is no loaded module, in its low bits.
const DATAFILE: u64 = 1;
const TAGS: u64 = 3;

/// Is `module` a file mapped flat (`LDR_IS_DATAFILE`)?
pub(crate) fn is_flat(module: HModule) -> bool {
    module.wide() & DATAFILE != 0 // raw-address: bits of the handle that are none of the address
}

/// Where a file mapped flat starts, and any other handle as it is.
pub(crate) fn without_flat(module: HModule) -> HModule {
    without(module, DATAFILE)
}

/// Where the image of the handle `module` starts.
pub(crate) fn untagged(module: HModule) -> HModule {
    without(module, TAGS)
}

fn without(module: HModule, tags: u64) -> HModule {
    HModule::from_wide(module.wide() & !tags) // raw-address: bits of the handle that are none of the address
}

/// `PVOID RtlImageDirectoryEntryToData(PVOID Base, BOOLEAN MappedAsImage,
/// USHORT DirectoryEntry, PULONG Size)`: a PE32+ or a PE32 image (an x86
/// image mapped as an image section or a file, D445). `Size` is written for a directory
/// that the image has, also if its file has no bytes of it (run A35).
#[unsafe(no_mangle)]
pub extern "system" fn RtlImageDirectoryEntryToData(
    base: HModule,
    mapped: u8,
    entry: u16,
    size: GuestPtr<u32>,
) -> GuestPtr<c_void> {
    let image = untagged(base);
    let Some((nt, dir)) = directory(image, entry) else { return GuestPtr::null() };
    size.write(dir.size);
    data_of(image, nt, &dir, mapped == 0 || is_flat(base))
}

/// Where the bytes of the directory `dir` are. The headers are at one place in a file and
/// in memory.
fn data_of(image: HModule, nt: GuestPtr<NtHeaders>, dir: &ImageDataDirectory, flat: bool) -> GuestPtr<c_void> {
    let rva = dir.virtual_address;
    if flat && rva >= headers(nt).size_of_headers().infallible() {
        RtlAddressInSectionTable(nt, image, rva)
    } else {
        at(image, rva)
    }
}

/// The NT headers of the image at `base` and what they say of its directory `entry`, if
/// it has it.
fn directory(base: HModule, entry: u16) -> Option<(GuestPtr<NtHeaders>, ImageDataDirectory)> {
    let nt = nt_headers(base, None)?;
    let h = headers(nt);
    // NumberOfRvaAndSizes and the directory array of each header format.
    let format = Format::of(h.magic().infallible())?;
    if u32::from(entry) >= h.number_of_rva_and_sizes(format).infallible() {
        return None;
    }
    let dir = h.data_directory(format, u32::from(entry)).infallible();
    (dir.virtual_address != 0).then_some((nt, dir))
}

/// `PVOID RtlFindExportedRoutineByName(PVOID DllBase, PCSTR RoutineName)`:
/// a binary search of the export names. NULL for a forwarded one (run A35), and for a file
/// mapped flat, whose RVAs lead elsewhere.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindExportedRoutineByName(base: HModule, name: GuestPtr<u8>) -> GuestPtr<c_void> {
    let image = untagged(base);
    if is_flat(base) {
        return GuestPtr::null();
    }
    let Some((_, entry)) = directory(image, IMAGE_DIRECTORY_ENTRY_EXPORT as u16) else { return GuestPtr::null() };
    let dir = at::<ImageExportDirectory>(image, entry.virtual_address);
    let count = field!(dir, ImageExportDirectory.number_of_names).read().min(65536) as usize;
    // The name RVAs (sorted) and their ordinals, `NumberOfNames` each; the
    // functions as far as a 16-bit ordinal reaches (NumberOfFunctions is
    // not read).
    let names = GuestSlice::<u32>::new(at(image, field!(dir, ImageExportDirectory.address_of_names).read()), count);
    let ordinals = at::<u16>(image, field!(dir, ImageExportDirectory.address_of_name_ordinals).read());
    let functions = at::<u32>(image, field!(dir, ImageExportDirectory.address_of_functions).read());
    let want = ptr::bytes(name.addr(), ptr::strlen(name.addr())); // raw-address: `ptr::bytes` has numbers
    let (mut low, mut high) = (0, count);
    while low < high {
        let mid = (low + high) / 2;
        let name = at::<u8>(image, names.get(mid)).addr(); // raw-address: read as bytes, by a number
        match ptr::bytes(name, ptr::strlen(name)).cmp(want) {
            core::cmp::Ordering::Less => low = mid + 1,
            core::cmp::Ordering::Greater => high = mid,
            core::cmp::Ordering::Equal => {
                let rva = functions.add(ordinals.add(mid).read().into()).read();
                let forwarded = rva.checked_sub(entry.virtual_address).is_some_and(|offset| offset < entry.size);
                return if forwarded { GuestPtr::null() } else { at(image, rva) };
            }
        }
    }
    GuestPtr::null()
}
