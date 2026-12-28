//! The loader's smaller questions (D1277): exports with flags, modules by
//! name or by mapping, known DLLs, the loader lock's callouts, relocation
//! blocks, checksums, and the table of files loaded as data.

use core::ffi::c_void;

use guest_common::field;
use guest_common::handle::{HModule, Handle};
use nt_types::abi::{AnsiString, BuffPtr, IoStatusBlock, LdrDataTableEntry, ObjectAttributes, UnicodeString};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::{NtStatus, Ptr};

use crate::image::{
    ModuleRef, RtlImageDirectoryEntryToData, RtlImageNtHeader, RtlImageRvaToVa, base_of, entry_for, find,
    headers_there, module_entry, without_flat,
};
use crate::mem::Guest;
use crate::ownhandle::OwnedHandle;
use crate::pathextra::status;
use crate::ptr::{self, FnPtr, GuestPtr, LoadSize, fast_fail, try_load};
use crate::resource::View;
use crate::shared_list::SharedList;
use crate::strings::RtlEqualUnicodeString;
use crate::stubs;
use crate::text::{self, Text};

// ------------------------------------------------------------ modules

/// `NTSTATUS LdrGetProcedureAddressEx(PVOID DllHandle, PCANSI_STRING
/// ProcedureName, ULONG ProcedureNumber, PVOID *ProcedureAddress, ULONG
/// Flags)`; a flag phnt does not have changes nothing (0x100, run 52106714478,
/// D1416).
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetProcedureAddressEx(
    module: HModule,
    name: GuestPtr<AnsiString>,
    ordinal: u32,
    address: GuestPtr<GuestPtr<c_void>>,
    _flags: u32,
) -> NtStatus {
    NtStatus(stubs::LdrGetProcedureAddress(module.arg(), name.arg(), ordinal, address.arg()))
}

/// `NTSTATUS LdrGetProcedureAddressForCaller(PVOID DllHandle, PCANSI_STRING
/// ProcedureName, ULONG ProcedureNumber, PVOID *ProcedureAddress, ULONG Flags,
/// PVOID CallerAddress)`: no policy here looks at the caller.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetProcedureAddressForCaller(
    module: HModule,
    name: GuestPtr<AnsiString>,
    ordinal: u32,
    address: GuestPtr<GuestPtr<c_void>>,
    flags: u32,
    _caller: GuestPtr<c_void>,
) -> NtStatus {
    LdrGetProcedureAddressEx(module, name, ordinal, address, flags)
}

/// Write the module that `pick` finds to `out`, with a reference of the caller's. One that
/// `is` does not know again once the reference keeps it is looked for anew, so `pick` may only
/// find what `is` knows.
fn referenced(
    pick: impl Fn() -> Option<HModule>,
    is: impl Fn(HModule) -> bool,
    out: GuestPtr<HModule>,
) -> Result<(), NtStatus> {
    loop {
        let module = pick().ok_or(NtStatus::DLL_NOT_FOUND)?;
        if let Some(own) = ModuleRef::take(module, || is(module))? {
            own.give(out);
            return Ok(());
        }
    }
}

/// `NTSTATUS LdrGetDllHandleByName(PCUNICODE_STRING BaseDllName,
/// PCUNICODE_STRING FullDllName, PVOID *DllHandle)`: the loaded module with
/// the names given, whatever their case, and a reference to it; without a
/// name `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllHandleByName(
    base_name: GuestPtr<UnicodeString>,
    full_name: GuestPtr<UnicodeString>,
    out: GuestPtr<HModule>,
) -> NtStatus {
    if base_name.is_null() && full_name.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let is = |name: GuestPtr<UnicodeString>, own: GuestPtr<UnicodeString>| {
        name.is_null() || RtlEqualUnicodeString(name.arg(), own.arg(), 1) != 0
    };
    let named = |e| {
        is(base_name, field!(e, LdrDataTableEntry.base_dll_name))
            && is(full_name, field!(e, LdrDataTableEntry.full_dll_name))
    };
    status(referenced(|| find(named).map(base_of), |module| module_entry(module).is_some_and(named), out))
}

/// `NTSTATUS LdrGetDllHandleByMapping(PVOID BaseAddress, PVOID *DllHandle)`:
/// the loaded module that is the image mapped at `BaseAddress`, and a
/// reference to it. The image is known by its headers: the time stamp, the
/// checksum, the size, the entry point (inferred). The handle of a file mapped flat is one,
/// that of a file mapped as an image for its resources is none (run A36).
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllHandleByMapping(mapping: HModule, out: GuestPtr<HModule>) -> NtStatus {
    if mapping.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let image = without_flat(mapping);
    let Some(like) = identity(image) else { return NtStatus::INVALID_IMAGE_FORMAT };
    let is = |module| identity(module) == Some(like);
    // Its own place first: only what `is` knows, or there would be no end to the search once
    // what was mapped there is another (D1428).
    let pick = || module_entry(image).map(base_of).filter(|m| is(*m)).or_else(|| find(|e| is(base_of(e))).map(base_of));
    status(referenced(pick, is, out))
}

/// `TimeDateStamp`, `AddressOfEntryPoint`, `SizeOfImage` and `CheckSum` of
/// the image at `module`, which may be unloaded meanwhile.
pub(crate) fn identity(module: HModule) -> Option<[u32; 4]> {
    // As u32s into the headers. Both optional headers have the last three at one offset.
    const AT: [usize; 4] = [2, 10, 20, 22];
    let nt = RtlImageNtHeader(module).cast::<u32>();
    if nt.is_null() {
        return None;
    }
    let mut identity = [0; 4];
    for (word, at) in identity.iter_mut().zip(AT) {
        *word = try_load(nt.add(at).cast(), LoadSize::Four)? as u32;
    }
    Some(identity)
}

/// `BOOLEAN LdrIsModuleSxsRedirected(PVOID DllHandle)`: the entry's
/// `Redirected` flag.
#[unsafe(no_mangle)]
pub extern "system" fn LdrIsModuleSxsRedirected(module: GuestPtr<c_void>) -> u8 {
    /// `LDRP_REDIRECTED`.
    const REDIRECTED: u32 = 0x1000_0000;
    entry_for(module).is_some_and(|e| field!(e, LdrDataTableEntry.flags).read() & REDIRECTED != 0).into()
}

/// `NTSTATUS LdrQueryModuleServiceTags(PVOID DllHandle, PULONG
/// ServiceTagBuffer, PULONG BufferSize)`: services tag the modules they load
/// (phnt), and minwine's have no tags: none for any module.
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryModuleServiceTags(
    module: HModule,
    _tags: GuestPtr<u32>,
    count: GuestPtr<u32>,
) -> NtStatus {
    if count.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    if module_entry(module).is_none() {
        return NtStatus::DLL_NOT_FOUND;
    }
    count.write(0);
    NtStatus::SUCCESS
}

/// `NTSTATUS LdrGetKnownDllSectionHandle(PCWSTR DllName, BOOLEAN KnownDlls32,
/// PHANDLE SectionHandle)`: the section `\KnownDlls\DllName` or
/// `\KnownDlls32\DllName`, with the access a mapping to read or run needs. No name is the
/// directory itself, which is no section; the longest one is a `UNICODE_STRING`'s with its
/// NUL (run A36).
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetKnownDllSectionHandle(
    name: GuestPtr<u16>,
    wow64: u8,
    section: GuestPtr<Handle>,
) -> NtStatus {
    /// `SECTION_QUERY`, `_MAP_READ`, `_MAP_EXECUTE`.
    const ACCESS: u32 = 0xD;
    const LONGEST: usize = u16::MAX as usize / 2;
    if name.is_null() {
        return NtStatus::OBJECT_TYPE_MISMATCH;
    }
    let dir = if wow64 != 0 { r"\KnownDlls32\" } else { r"\KnownDlls\" };
    let path = match text::collected(dir.encode_utf16().chain(ptr::wide_str(name).iter())) {
        Ok(path) if path.len() == dir.len() => return NtStatus::OBJECT_TYPE_MISMATCH,
        Ok(path) if path.len() - dir.len() >= LONGEST => return NtStatus::NAME_TOO_LONG,
        // Longer with its directory than any object's name.
        Ok(path) if path.len() > LONGEST => return NtStatus::OBJECT_NAME_NOT_FOUND,
        Ok(path) => path,
        Err(status) => return status,
    };
    let mut path = UnicodeString::counted(BuffPtr::of(&path), path.len());
    let mut attributes = ObjectAttributes::new(GuestPtr::of(&mut path).addr(), OBJ_CASE_INSENSITIVE); // raw-address: `ObjectAttributes::new` has a number
    NtStatus(stubs::NtOpenSection(section.arg(), ACCESS, GuestPtr::of(&mut attributes).arg()))
}

// ------------------------------------------------------------ callouts

/// `BOOLEAN RtlIsThreadWithinLoaderCallout(VOID)`: does the caller hold the
/// loader lock, which the loader has around every `DllMain` and TLS callback?
/// A thread that took it with `LdrLockLoaderLock` is counted too.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsThreadWithinLoaderCallout() -> u8 {
    /// `LDR_LOCK_LOADER_LOCK_FLAG_TRY_ONLY`, `_DISPOSITION_LOCK_ACQUIRED`.
    const TRY_ONLY: u32 = 2;
    const ACQUIRED: u32 = 1;
    let (mut disposition, mut cookie) = (0u32, 0 as Ptr);
    let (out, own) = (GuestPtr::of(&mut disposition).arg(), GuestPtr::of(&mut cookie).arg());
    let status = NtStatus(stubs::LdrLockLoaderLock(TRY_ONLY, out, own));
    if status != NtStatus::SUCCESS || disposition != ACQUIRED {
        return 0;
    }
    // The cookie's low 16 bits are the depth this call took (D1143).
    let nested = cookie & 0xFFFF > 1;
    stubs::LdrUnlockLoaderLock(0, cookie);
    nested.into()
}

/// `VOID LdrFastFailInLoaderCallout(VOID)`: "forcefully terminates the calling
/// program if it is invoked inside a loader callout" (Learn); the code is
/// inferred, `FAST_FAIL_FATAL_APP_EXIT`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrFastFailInLoaderCallout() {
    if RtlIsThreadWithinLoaderCallout() != 0 {
        fast_fail(7);
    }
}

/// `ULONG LdrControlFlowGuardEnforced(VOID)`: indirect calls are not checked.
#[unsafe(no_mangle)]
pub extern "system" fn LdrControlFlowGuardEnforced() -> u32 {
    0
}

/// `NTSTATUS LdrSetAppCompatDllRedirectionCallback(PVOID Callback)`: 10.0.26100
/// "ignores its arguments and returns STATUS_SUCCESS without registering
/// anything" (phnt), whose one argument is not the 12 bytes the SDK's x86
/// import library has.
#[unsafe(no_mangle)]
pub extern "system" fn LdrSetAppCompatDllRedirectionCallback(
    _flags: u32,
    _callback: FnPtr<extern "system" fn()>,
    _context: GuestPtr<c_void>,
) -> NtStatus {
    NtStatus::SUCCESS
}

// ------------------------------------------------------------ images

/// `PIMAGE_BASE_RELOCATION LdrProcessRelocationBlock(ULONG_PTR VA, ULONG
/// SizeOfBlock, PUSHORT NextOffset, LONG_PTR Diff)`: `SizeOfBlock` counts the
/// entries; NULL at an unknown type.
#[unsafe(no_mangle)]
pub extern "system" fn LdrProcessRelocationBlock(
    page: GuestPtr<u8>,
    count: u32,
    entries: GuestPtr<u16>,
    delta: isize,
) -> GuestPtr<u16> {
    let (page, entries) = (page.addr(), entries.addr()); // raw-address: `reloc::apply` has numbers
    rtl::reloc::apply(&mut Guest, page, count, entries, delta as u64).map_or(GuestPtr::null(), GuestPtr::new)
}

/// `PIMAGE_BASE_RELOCATION LdrProcessRelocationBlockEx(ULONG Machine, ULONG_PTR
/// VA, ULONG SizeOfBlock, PUSHORT NextOffset, LONG_PTR Diff)`: the machines
/// minwine runs programs of; NULL for another.
#[unsafe(no_mangle)]
pub extern "system" fn LdrProcessRelocationBlockEx(
    machine: u32,
    page: GuestPtr<u8>,
    count: u32,
    entries: GuestPtr<u16>,
    delta: isize,
) -> GuestPtr<u16> {
    if !matches!(machine, 0x8664 | 0x14C) {
        return GuestPtr::null();
    }
    LdrProcessRelocationBlock(page, count, entries, delta)
}

/// `PLDR_IMPORT_MODULE_CALLBACK`
type ImportCallback = extern "system" fn(parameter: GuestPtr<c_void>, name: GuestPtr<u8>);

/// Who is told the name of every DLL that an image imports.
#[derive(Clone, Copy)]
struct Told {
    callback: FnPtr<ImportCallback>,
    parameter: GuestPtr<c_void>,
}

/// Does the image file `file` have the checksum its header says, or does it say none (run
/// A35)? Its characteristics, after `told` had the name of every DLL it imports.
fn verify(file: Handle, told: Told) -> Result<u16, NtStatus> {
    let view = View::of_file(file)?;
    // A callback that raises lets the view go.
    ptr::keeping(view, |view| verify_view(view, file, told)).1
}

fn verify_view(view: &View, file: Handle, told: Told) -> Result<u16, NtStatus> {
    let words = view.bytes().ptr().cast::<u16>();
    // The view's bytes past the end of the file are 0. What the file grew by since is not
    // in it.
    let size = file_size(file).map_or(view.bytes().len() as u64, |size| size.min(view.bytes().len() as u64));
    let size = u32::try_from(size).map_err(|_| NtStatus::INVALID_IMAGE_FORMAT)?;
    let sums = rtl::image_sum::sums(size, |i| words.add(i as usize).read()).ok_or(NtStatus::INVALID_IMAGE_FORMAT)?;
    if sums.header != 0 && sums.header != sums.file {
        return Err(NtStatus::IMAGE_CHECKSUM_MISMATCH);
    }
    if let Some(callback) = told.callback.get() {
        // The status of any exception on Windows (run A35, of a callback that raises).
        imports(view.module(), |name| callback.call((told.parameter, name)))
            .ok_or(NtStatus::IMAGE_CHECKSUM_MISMATCH)?;
    }
    Ok(sums.characteristics)
}

/// Call `f` with the name of every DLL that the image at `flat`, a file, imports. `None` if
/// the file ends before its headers or a name does.
fn imports(flat: HModule, f: impl Fn(GuestPtr<u8>)) -> Option<()> {
    /// `IMAGE_DIRECTORY_ENTRY_IMPORT`.
    const IMPORTS: u16 = 1;
    /// The words of an `IMAGE_IMPORT_DESCRIPTOR`, and which is `Name`.
    const DESCRIPTOR: usize = 5;
    const NAME: usize = 3;
    let nt = RtlImageNtHeader(flat);
    if nt.is_null() || !headers_there(nt) {
        return None;
    }
    let mut len = 0u32;
    let first = RtlImageDirectoryEntryToData(flat, 0, IMPORTS, GuestPtr::of(&mut len)).cast::<u32>();
    if first.is_null() {
        return Some(());
    }
    for i in 0..len as usize / (4 * DESCRIPTOR) {
        let name = try_load(first.add(DESCRIPTOR * i + NAME).cast(), LoadSize::Four)? as u32;
        let at = if name == 0 { GuestPtr::null() } else { RtlImageRvaToVa(nt, flat, name, GuestPtr::null()) };
        if at.is_null() {
            break;
        }
        let name = at.cast::<u8>();
        // Up to its NUL.
        let mut units = 0;
        while try_load(name.add(units), LoadSize::One)? != 0 {
            units += 1;
        }
        f(name);
    }
    Some(())
}

/// `EndOfFile` of `file`.
fn file_size(file: Handle) -> Option<u64> {
    /// `FileStandardInformation`, whose second word `EndOfFile` is.
    const STANDARD: u32 = 5;
    let (mut iosb, mut standard) = (IoStatusBlock::default(), [0u64; 3]);
    let size = size_of_val(&standard) as u32;
    let (iosb, out) = (GuestPtr::of(&mut iosb).arg(), GuestPtr::of(&mut standard).arg());
    let done = NtStatus(stubs::NtQueryInformationFile(file.arg() as Ptr, iosb, out, size, STANDARD));
    (done == NtStatus::SUCCESS).then_some(standard[1])
}

/// `NTSTATUS LdrVerifyImageMatchesChecksum(HANDLE ImageFileHandle,
/// PLDR_IMPORT_MODULE_CALLBACK ImportCallbackRoutine, PVOID
/// ImportCallbackParameter, PUSHORT ImageCharacteristics)`: a wrong sum is
/// `STATUS_IMAGE_CHECKSUM_MISMATCH`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrVerifyImageMatchesChecksum(
    file: Handle,
    callback: FnPtr<ImportCallback>,
    parameter: GuestPtr<c_void>,
    characteristics: GuestPtr<u16>,
) -> NtStatus {
    status(verify(file, Told { callback, parameter }).map(|found| {
        if !characteristics.is_null() {
            characteristics.write(found);
        }
    }))
}

/// `LDR_VERIFY_IMAGE_INFO`.
#[repr(C)]
pub struct VerifyImageInfo {
    size: u32,
    flags: u32,
    told: Told,
    section: SectionInfo,
    characteristics: u16,
}

/// `LDR_SECTION_INFO`.
#[repr(C)]
struct SectionInfo {
    handle: Handle,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    protection: u32,
    allocation: u32,
}

const _: () = assert!(size_of::<VerifyImageInfo>() == nt_types::pick(64, 40));

/// `NTSTATUS LdrVerifyImageMatchesChecksumEx(HANDLE ImageFileHandle,
/// PLDR_VERIFY_IMAGE_INFO VerifyInfo)`: flag 1 uses the callback, 2 makes the
/// caller's section of the file, 4 returns the characteristics.
#[unsafe(no_mangle)]
pub extern "system" fn LdrVerifyImageMatchesChecksumEx(file: Handle, info: GuestPtr<VerifyImageInfo>) -> NtStatus {
    status(verify_ex(file, info))
}

fn verify_ex(file: Handle, info: GuestPtr<VerifyImageInfo>) -> Result<(), NtStatus> {
    const TELL: u32 = 1;
    const SECTION: u32 = 2;
    const CHARACTERISTICS: u32 = 4;
    let flags = field!(info, VerifyImageInfo.flags).read_once();
    if field!(info, VerifyImageInfo.size).read() as usize != size_of::<VerifyImageInfo>()
        || flags & !(TELL | SECTION | CHARACTERISTICS) != 0
    {
        return Err(NtStatus::INVALID_PARAMETER_2);
    }
    let told = field!(info, VerifyImageInfo.told);
    let callback = if flags & TELL != 0 { field!(told, Told.callback).read() } else { FnPtr::null() };
    let told = Told { callback, parameter: field!(told, Told.parameter).read() };
    let section = field!(info, VerifyImageInfo.section);
    // Before the callback is called (run A35).
    let own = if flags & SECTION != 0 { Some(section_of(file, section)?) } else { None };
    // Bad memory lets the section go.
    let (own, done) = ptr::keeping(own, |own| {
        let characteristics = verify(file, told)?;
        if flags & CHARACTERISTICS != 0 {
            field!(info, VerifyImageInfo.characteristics).write(characteristics);
        }
        if let Some(own) = own {
            field!(section, SectionInfo.handle).write(own.get());
        }
        Ok(())
    });
    done?;
    own.map(OwnedHandle::into_raw);
    Ok(())
}

/// The section of `file` that the caller wants.
fn section_of(file: Handle, section: GuestPtr<SectionInfo>) -> Result<OwnedHandle, NtStatus> {
    let access = field!(section, SectionInfo.access).read();
    let attributes = field!(section, SectionInfo.attributes).read().arg();
    let protection = field!(section, SectionInfo.protection).read();
    let allocation = field!(section, SectionInfo.allocation).read();
    OwnedHandle::made(|out| {
        stubs::NtCreateSection(out, access, attributes, 0, protection, allocation, file.arg() as Ptr)
    })
}

// ------------------------------------------------------------ data files

/// A file mapped as data.
struct DataFile {
    /// The view's address with the low bits `LoadLibraryEx` sets.
    handle: HModule,
    /// NUL-terminated.
    path: Text,
}

static DATA_FILES: SharedList<DataFile> = SharedList::new();

/// `NTSTATUS LdrAddLoadAsDataTable(PVOID DllHandle, PCWSTR FilePath, SIZE_T
/// FileSize, HANDLE FileHandle, PACTIVATION_CONTEXT ActCtx)`: a handle has one file, the
/// last one (run A35). The size, the file handle and the activation context are not kept:
/// nothing gives them back. Five arguments on Windows (run r1, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn LdrAddLoadAsDataTable(
    module: HModule,
    path: GuestPtr<u16>,
    _size: usize,
    _file: Handle,
    _context: GuestPtr<c_void>,
) -> NtStatus {
    let path = match text::copied(text::terminated(path)).and_then(|p| text::joined([&p, &[0]])) {
        Ok(path) => path,
        Err(status) => return status,
    };
    let Some(own) = DATA_FILES.add(DataFile { handle: module, path }) else { return NtStatus::NO_MEMORY };
    while DATA_FILES.take(|cookie, f| f.handle == module && cookie < own).is_some() {}
    NtStatus::SUCCESS
}

/// `NTSTATUS LdrGetFileNameFromLoadAsDataTable(PVOID DllHandle, PWSTR
/// *FileName)`: the table's own text, good until the file is removed. The statuses of this
/// one and the next are run A35's.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetFileNameFromLoadAsDataTable(module: HModule, out: GuestPtr<GuestPtr<u16>>) -> NtStatus {
    if out.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let path = DATA_FILES.find(|_, f| (f.handle == module).then(|| ptr::start_of(&f.path)));
    status(path.ok_or(NtStatus::UNSUCCESSFUL).map(|path| out.write(path)))
}

/// `NTSTATUS LdrRemoveLoadAsDataTable(PVOID DllHandle, PVOID *BaseModule,
/// PSIZE_T FileSize, ULONG Flags)`: Windows leaves both places as they are, bad ones
/// too, whatever the flags (run A36).
#[unsafe(no_mangle)]
pub extern "system" fn LdrRemoveLoadAsDataTable(
    module: HModule,
    _base: GuestPtr<HModule>,
    _size: GuestPtr<usize>,
    _flags: u32,
) -> NtStatus {
    let taken = DATA_FILES.take(|_, f| f.handle == module);
    if taken.is_some() { NtStatus::SUCCESS } else { NtStatus::ENTRYPOINT_NOT_FOUND }
}
