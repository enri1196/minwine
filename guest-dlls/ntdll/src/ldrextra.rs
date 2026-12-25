//! The loader's smaller questions (D1277): exports with flags, modules by
//! name or by mapping, known DLLs, the loader lock's callouts, relocation
//! blocks, checksums, and the table of files loaded as data.

use guest_common::field;
use nt_types::abi::{BuffPtr, LdrDataTableEntry, ObjectAttributes, UnicodeString};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};

use crate::image::{self, RtlImageDirectoryEntryToData, RtlImageNtHeader, RtlImageRvaToVa, entries};
use crate::mem::Guest;
use crate::path::{Scratch, copy_in, scratch};
use crate::ptr::{self, GuestPtr, addr_of, call2, fast_fail, write_ptr, write_u16, write_u32};
use crate::resource::map_whole;
use crate::shared_list::SharedList;
use crate::strings::{RtlEqualUnicodeString, units};
use crate::stubs;

const CURRENT_PROCESS: SPtr = SPtr::MAX;

// ------------------------------------------------------------ modules

/// `LDR_GET_PROCEDURE_ADDRESS_DONT_RECORD_FORWARDER`: nothing is recorded
/// here in any case.
const DONT_RECORD_FORWARDER: u32 = 1;

/// `NTSTATUS LdrGetProcedureAddressEx(PVOID DllHandle, PCANSI_STRING
/// ProcedureName, ULONG ProcedureNumber, PVOID *ProcedureAddress, ULONG
/// Flags)`; a flag phnt does not have is `STATUS_INVALID_PARAMETER`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetProcedureAddressEx(module: Ptr, name: Ptr, ordinal: u32, address: Ptr, flags: u32) -> u32 {
    if flags & !DONT_RECORD_FORWARDER != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    stubs::LdrGetProcedureAddress(module, name, ordinal, address)
}

/// `NTSTATUS LdrGetProcedureAddressForCaller(PVOID DllHandle, PCANSI_STRING
/// ProcedureName, ULONG ProcedureNumber, PVOID *ProcedureAddress, ULONG Flags,
/// PVOID CallerAddress)`: no policy here looks at the caller.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetProcedureAddressForCaller(
    module: Ptr,
    name: Ptr,
    ordinal: u32,
    address: Ptr,
    flags: u32,
    _caller: Ptr,
) -> u32 {
    LdrGetProcedureAddressEx(module, name, ordinal, address, flags)
}

/// Store the module at `base` at `out` with a reference of the caller's.
fn referenced(base: Ptr, out: Ptr) -> u32 {
    let s = stubs::LdrAddRefDll(0, base);
    if s == 0 {
        write_ptr(wide(out), wide(base));
    }
    s
}

/// `NTSTATUS LdrGetDllHandleByName(PCUNICODE_STRING BaseDllName,
/// PCUNICODE_STRING FullDllName, PVOID *DllHandle)`: the loaded module with
/// the names given, whatever their case, and a reference to it; without a
/// name `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllHandleByName(base_name: Ptr, full_name: Ptr, out: Ptr) -> u32 {
    if base_name == 0 && full_name == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let is = |name: Ptr, own: u64| name == 0 || RtlEqualUnicodeString(name, narrow(own), 1) != 0;
    let found = entries().find(|&e| {
        is(base_name, field!(e, LdrDataTableEntry.base_dll_name).addr())
            && is(full_name, field!(e, LdrDataTableEntry.full_dll_name).addr())
    });
    match found {
        Some(e) => referenced(field!(e, LdrDataTableEntry.dll_base).read(), out),
        None => NtStatus::DLL_NOT_FOUND.to_raw(),
    }
}

/// `NTSTATUS LdrGetDllHandleByMapping(PVOID BaseAddress, PVOID *DllHandle)`:
/// the loaded module that is the image mapped at `BaseAddress`, and a
/// reference to it. The image is known by its headers: the time stamp, the
/// checksum, the size, the entry point (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllHandleByMapping(mapping: Ptr, out: Ptr) -> u32 {
    let base = narrow(wide(mapping) & !3);
    if entries().any(|e| field!(e, LdrDataTableEntry.dll_base).read() == base) {
        return referenced(base, out);
    }
    let Some(like) = identity(base) else { return NtStatus::INVALID_IMAGE_FORMAT.to_raw() };
    let mut bases = entries().map(|e| field!(e, LdrDataTableEntry.dll_base).read());
    match bases.find(|&b| identity(b) == Some(like)) {
        Some(module) => referenced(module, out),
        None => NtStatus::DLL_NOT_FOUND.to_raw(),
    }
}

/// `TimeDateStamp`, `AddressOfEntryPoint`, `SizeOfImage` and `CheckSum` of
/// the image at `base`.
pub(crate) fn identity(base: Ptr) -> Option<[u32; 4]> {
    let nt = RtlImageNtHeader(base);
    // As u32s into the headers. Both optional headers have the last three at one offset.
    (nt != 0).then(|| [2, 10, 20, 22].map(|at| GuestPtr::<u32>::new(nt).add(at).read()))
}

/// `BOOLEAN LdrIsModuleSxsRedirected(PVOID DllHandle)`: the entry's
/// `Redirected` flag.
#[unsafe(no_mangle)]
pub extern "system" fn LdrIsModuleSxsRedirected(module: Ptr) -> u8 {
    /// `LDRP_REDIRECTED`.
    const REDIRECTED: u32 = 0x1000_0000;
    let e = image::entry_for(wide(module));
    e.is_some_and(|e| field!(e, LdrDataTableEntry.flags).read() & REDIRECTED != 0).into()
}

/// `NTSTATUS LdrQueryModuleServiceTags(PVOID DllHandle, PULONG
/// ServiceTagBuffer, PULONG BufferSize)`: services tag the modules they load
/// (phnt), and minwine's have no tags: none for any module.
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryModuleServiceTags(module: Ptr, _tags: Ptr, count: Ptr) -> u32 {
    if count == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    if !entries().any(|e| field!(e, LdrDataTableEntry.dll_base).read() == module) {
        return NtStatus::DLL_NOT_FOUND.to_raw();
    }
    write_u32(wide(count), 0);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS LdrGetKnownDllSectionHandle(PCWSTR DllName, BOOLEAN KnownDlls32,
/// PHANDLE SectionHandle)`: the section `\KnownDlls\DllName` or
/// `\KnownDlls32\DllName`, with the access a mapping needs (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetKnownDllSectionHandle(name: Ptr, wow64: u8, section: Ptr) -> u32 {
    /// `SECTION_QUERY`, `_MAP_WRITE`, `_MAP_READ`, `_MAP_EXECUTE`.
    const ACCESS: u32 = 0xF;
    let name = wide(name);
    let dir = if wow64 != 0 { r"\KnownDlls32\" } else { r"\KnownDlls\" };
    let n = ptr::wcslen(name);
    let Some(mut path) = scratch(dir.len() + n) else { return NtStatus::NO_MEMORY.to_raw() };
    for (o, u) in path.iter_mut().zip(dir.bytes().map(u16::from).chain(units(name, n))) {
        *o = u;
    }
    let mut path = UnicodeString::counted(BuffPtr::of(&path), path.len());
    let mut attributes = ObjectAttributes::new(addr_of(&mut path), OBJ_CASE_INSENSITIVE);
    stubs::NtOpenSection(section, ACCESS, narrow(addr_of(&mut attributes)))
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
    let (mut disposition, mut cookie) = (0u32, 0u64);
    let s = stubs::LdrLockLoaderLock(TRY_ONLY, narrow(addr_of(&mut disposition)), narrow(addr_of(&mut cookie)));
    if s != 0 || disposition != ACQUIRED {
        return 0;
    }
    // The cookie's low 16 bits are the depth this call took (D1143).
    let nested = cookie & 0xFFFF > 1;
    stubs::LdrUnlockLoaderLock(0, narrow(cookie));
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
pub extern "system" fn LdrSetAppCompatDllRedirectionCallback(_flags: u32, _callback: Ptr, _context: Ptr) -> u32 {
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ images

/// `PIMAGE_BASE_RELOCATION LdrProcessRelocationBlock(ULONG_PTR VA, ULONG
/// SizeOfBlock, PUSHORT NextOffset, LONG_PTR Diff)`: `SizeOfBlock` counts the
/// entries; NULL at an unknown type.
#[unsafe(no_mangle)]
pub extern "system" fn LdrProcessRelocationBlock(page: Ptr, count: u32, entries: Ptr, delta: SPtr) -> Ptr {
    rtl::reloc::apply(&mut Guest, wide(page), count, wide(entries), wide_s(delta)).map_or(0, narrow)
}

/// `PIMAGE_BASE_RELOCATION LdrProcessRelocationBlockEx(ULONG Machine, ULONG_PTR
/// VA, ULONG SizeOfBlock, PUSHORT NextOffset, LONG_PTR Diff)`: the machines
/// minwine runs programs of; NULL for another.
#[unsafe(no_mangle)]
pub extern "system" fn LdrProcessRelocationBlockEx(
    machine: u32,
    page: Ptr,
    count: u32,
    entries: Ptr,
    delta: SPtr,
) -> Ptr {
    if !matches!(machine, 0x8664 | 0x14C) {
        return 0;
    }
    LdrProcessRelocationBlock(page, count, entries, delta)
}

/// The view of a file, unmapped when dropped.
struct View(u64);

impl Drop for View {
    fn drop(&mut self) {
        stubs::NtUnmapViewOfSection(CURRENT_PROCESS, narrow(self.0));
    }
}

/// Does the image file `file` have the checksum its header says? Its
/// characteristics, after `import` had the name of every DLL it imports.
fn verify(file: u64, import: impl Fn(u64)) -> Result<u16, NtStatus> {
    let (view, size) = map_whole(file).map_err(NtStatus)?;
    let view = View(view);
    let words = GuestPtr::<u16>::new(view.0);
    // The view's bytes past the end of the file are 0.
    let size = file_size(file).unwrap_or(size);
    let size = u32::try_from(size).map_err(|_| NtStatus::INVALID_IMAGE_FORMAT)?;
    let sums = rtl::image_sum::sums(size, |i| words.add(i as usize).read()).ok_or(NtStatus::INVALID_IMAGE_FORMAT)?;
    if sums.header != sums.file {
        return Err(NtStatus::IMAGE_CHECKSUM_MISMATCH);
    }
    /// `IMAGE_DIRECTORY_ENTRY_IMPORT`.
    const IMPORTS: u16 = 1;
    /// The words of an `IMAGE_IMPORT_DESCRIPTOR`, and which is `Name`.
    const DESCRIPTOR: usize = 5;
    const NAME: usize = 3;
    let mut len = 0u32;
    let first = RtlImageDirectoryEntryToData(narrow(view.0), 0, IMPORTS, narrow(addr_of(&mut len)));
    let nt = RtlImageNtHeader(narrow(view.0));
    if first != 0 {
        for i in 0..len as usize / (4 * DESCRIPTOR) {
            let name = GuestPtr::<u32>::new(first).add(DESCRIPTOR * i + NAME).read();
            let at = if name == 0 { 0 } else { RtlImageRvaToVa(narrow(nt), narrow(view.0), name, 0) };
            if at == 0 {
                break;
            }
            import(at);
        }
    }
    Ok(sums.characteristics)
}

/// `EndOfFile` of `file`.
fn file_size(file: u64) -> Option<u64> {
    let (mut iosb, mut standard) = (nt_types::abi::IoStatusBlock::default(), [0u64; 3]);
    /// `FileStandardInformation`.
    const STANDARD: u32 = 5;
    let s = stubs::NtQueryInformationFile(
        narrow(file),
        narrow(addr_of(&mut iosb)),
        narrow(addr_of(&mut standard)),
        24,
        STANDARD,
    );
    (s == 0).then_some(standard[1])
}

/// `NTSTATUS LdrVerifyImageMatchesChecksum(HANDLE ImageFileHandle,
/// PLDR_IMPORT_MODULE_CALLBACK ImportCallbackRoutine, PVOID
/// ImportCallbackParameter, PUSHORT ImageCharacteristics)`: a wrong sum is
/// `STATUS_IMAGE_CHECKSUM_MISMATCH`.
#[unsafe(no_mangle)]
pub extern "system" fn LdrVerifyImageMatchesChecksum(
    file: SPtr,
    callback: Ptr,
    parameter: Ptr,
    characteristics: Ptr,
) -> u32 {
    let import = |name: u64| {
        if callback != 0 {
            call2(wide(callback), wide(parameter), name);
        }
    };
    match verify(wide_s(file), import) {
        Ok(c) => {
            if characteristics != 0 {
                write_u16(wide(characteristics), c);
            }
            NtStatus::SUCCESS.to_raw()
        }
        Err(s) => s.to_raw(),
    }
}

/// `LDR_VERIFY_IMAGE_INFO`.
#[repr(C)]
#[derive(Clone, Copy)]
struct VerifyImageInfo {
    size: u32,
    flags: u32,
    callback: Ptr,
    parameter: Ptr,
    section: SectionInfo,
    characteristics: u16,
}

/// `LDR_SECTION_INFO`.
#[repr(C)]
#[derive(Clone, Copy)]
struct SectionInfo {
    handle: Ptr,
    access: u32,
    attributes: Ptr,
    protection: u32,
    allocation: u32,
}

/// `NTSTATUS LdrVerifyImageMatchesChecksumEx(HANDLE ImageFileHandle,
/// PLDR_VERIFY_IMAGE_INFO VerifyInfo)`: flag 1 uses the callback, 2 makes the
/// caller's section of the file, 4 returns the characteristics.
#[unsafe(no_mangle)]
pub extern "system" fn LdrVerifyImageMatchesChecksumEx(file: SPtr, info: Ptr) -> u32 {
    let at = GuestPtr::<VerifyImageInfo>::new(wide(info));
    let flags = field!(at, VerifyImageInfo.flags).read();
    if field!(at, VerifyImageInfo.size).read() as usize != size_of::<VerifyImageInfo>() || flags & !7 != 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let mut characteristics = 0u16;
    let callback = if flags & 1 != 0 { field!(at, VerifyImageInfo.callback).read() } else { 0 };
    let parameter = field!(at, VerifyImageInfo.parameter).read();
    let s = LdrVerifyImageMatchesChecksum(file, callback, parameter, narrow(addr_of(&mut characteristics)));
    if s != 0 {
        return s;
    }
    if flags & 4 != 0 {
        field!(at, VerifyImageInfo.characteristics).write(characteristics);
    }
    if flags & 2 == 0 {
        return s;
    }
    let section = field!(at, VerifyImageInfo.section);
    let mut handle = 0u64;
    let s = stubs::NtCreateSection(
        narrow(addr_of(&mut handle)),
        field!(section, SectionInfo.access).read(),
        field!(section, SectionInfo.attributes).read(),
        0,
        field!(section, SectionInfo.protection).read(),
        field!(section, SectionInfo.allocation).read(),
        narrow(wide_s(file)),
    );
    if s == 0 {
        field!(section, SectionInfo.handle).write(narrow(handle));
    }
    s
}

// ------------------------------------------------------------ data files

/// A file mapped as data, by its handle: the view's address with the low bits
/// `LoadLibraryEx` sets.
struct DataFile {
    handle: u64,
    /// NUL-terminated.
    path: Scratch,
    size: u64,
}

static DATA_FILES: SharedList<DataFile> = SharedList::new();

/// `NTSTATUS LdrAddLoadAsDataTable(PVOID DllHandle, PCWSTR FilePath, SIZE_T
/// FileSize, HANDLE FileHandle, PACTIVATION_CONTEXT ActCtx)`: phnt has the
/// table and its arguments, not the statuses, which are inferred, here and
/// below. The file handle and the activation context are not kept: nothing
/// gives them back. The context is no parameter here: the SDK's x86 import
/// library has 16 bytes of arguments, without it.
#[unsafe(no_mangle)]
pub extern "system" fn LdrAddLoadAsDataTable(module: Ptr, path: Ptr, size: Ptr, _file: SPtr) -> u32 {
    let path = wide(path);
    let Some(mut copy) = copy_in(path, if path == 0 { 0 } else { ptr::wcslen(path) }) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    copy.push(0);
    match DATA_FILES.add(DataFile { handle: wide(module), path: copy, size: wide(size) }) {
        Some(_) => NtStatus::SUCCESS.to_raw(),
        None => NtStatus::NO_MEMORY.to_raw(),
    }
}

/// `NTSTATUS LdrGetFileNameFromLoadAsDataTable(PVOID DllHandle, PWSTR
/// *FileName)`: the table's own text, good until the file is removed.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetFileNameFromLoadAsDataTable(module: Ptr, out: Ptr) -> u32 {
    let mut at = 0;
    while let Some((cookie, found)) =
        DATA_FILES.after(at, |f| (f.handle == wide(module)).then_some(f.path.as_ptr() as u64))
    {
        if let Some(path) = found {
            write_ptr(wide(out), path);
            return NtStatus::SUCCESS.to_raw();
        }
        at = cookie;
    }
    NtStatus::NOT_FOUND.to_raw()
}

/// `NTSTATUS LdrRemoveLoadAsDataTable(PVOID DllHandle, PVOID *BaseModule,
/// PSIZE_T FileSize, ULONG Flags)`: the view's address, without the handle's
/// low bits.
#[unsafe(no_mangle)]
pub extern "system" fn LdrRemoveLoadAsDataTable(module: Ptr, base: Ptr, size: Ptr, _flags: u32) -> u32 {
    let Some(f) = DATA_FILES.take(|_, f| f.handle == wide(module)) else { return NtStatus::NOT_FOUND.to_raw() };
    if base != 0 {
        write_ptr(wide(base), f.handle & !3);
    }
    if size != 0 {
        write_ptr(wide(size), f.size);
    }
    NtStatus::SUCCESS.to_raw()
}
