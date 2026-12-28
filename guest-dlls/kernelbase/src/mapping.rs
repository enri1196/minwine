//! File mappings (D170, D173, D1445) and image sections (D445). All backing and VA
//! operations go through ntdll.

use nt_types::NtStatus;
use nt_types::abi::{IoStatusBlock, ObjectBasicInformation, SecurityAttributes};
use nt_types::file::access::STANDARD_RIGHTS_REQUIRED;
use nt_types::memory::{
    MEM_LARGE_PAGES, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_NOACCESS, PAGE_READONLY,
    PAGE_READWRITE, PAGE_WRITECOPY,
};
use nt_types::section::{self, file_map, sec};

use crate::answer::{R, Win32, boolean, check, or, or_null};
use crate::cpu;
use crate::handle::{FileHandle, Handle};
use crate::nt::{CURRENT_PROCESS, imports as ntdll};
use crate::ptr::GuestPtr;
use crate::sync::{create_named, open_named};
use crate::text::Char;

/// `ERROR_INVALID_ADDRESS`.
const INVALID_ADDRESS: Win32 = Win32(487);

/// The number whose halves a function takes as two `DWORD`s.
fn joined(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

/// Make the section that a view of `file` (or of the paging file, for
/// `INVALID_HANDLE_VALUE`) is made of; `size` 0 is the file's.
fn create<T: Char>(
    file: FileHandle,
    security: GuestPtr<SecurityAttributes>,
    protect: u32,
    mut size: u64,
    name: GuestPtr<T>,
) -> R<Handle> {
    let protection = protect & !sec::KNOWN;
    let attributes = match protect & sec::KNOWN {
        0 => sec::COMMIT,
        attributes => attributes,
    };
    let mut access = STANDARD_RIGHTS_REQUIRED | section::QUERY | section::MAP_READ;
    access |= match protection {
        PAGE_READONLY | PAGE_WRITECOPY => 0,
        PAGE_READWRITE => section::MAP_WRITE,
        PAGE_EXECUTE_READ | PAGE_EXECUTE_WRITECOPY => section::MAP_EXECUTE,
        PAGE_EXECUTE_READWRITE => section::MAP_WRITE | section::MAP_EXECUTE,
        _ => return Err(Win32::INVALID_PARAMETER),
    };
    // D173 27: even an existing name cannot bypass a bogus file handle.
    // Native named-create ordering remains D170's unobserved rule.
    if !file.is_null() && !file.is_invalid() {
        let mut info = ObjectBasicInformation::default();
        let length = size_of::<ObjectBasicInformation>() as u32;
        check(ntdll::NtQueryObject(file.into(), 0, GuestPtr::of(&mut info).cast(), length, GuestPtr::null()))?;
    }
    let most = if size == 0 { GuestPtr::null() } else { GuestPtr::of(&mut size) };
    let file = if file.is_invalid() { FileHandle::NULL } else { file };
    create_named(name, security, |h, oa| ntdll::NtCreateSection(h, access, oa, most, protection, attributes, file))
}

/// `HANDLE CreateFileMappingW(HANDLE hFile, LPSECURITY_ATTRIBUTES
/// lpFileMappingAttributes, DWORD flProtect, DWORD dwMaximumSizeHigh, DWORD
/// dwMaximumSizeLow, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingW(
    file: FileHandle,
    security: GuestPtr<SecurityAttributes>,
    protect: u32,
    size_high: u32,
    size_low: u32,
    name: GuestPtr<u16>,
) -> Handle {
    or_null(create(file, security, protect, joined(size_high, size_low), name))
}

/// `HANDLE CreateFileMappingA(HANDLE hFile, LPSECURITY_ATTRIBUTES
/// lpFileMappingAttributes, DWORD flProtect, DWORD dwMaximumSizeHigh, DWORD
/// dwMaximumSizeLow, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingA(
    file: FileHandle,
    security: GuestPtr<SecurityAttributes>,
    protect: u32,
    size_high: u32,
    size_low: u32,
    name: GuestPtr<u8>,
) -> Handle {
    or_null(create(file, security, protect, joined(size_high, size_low), name))
}

fn open<T: Char>(access: u32, inherit: u32, name: GuestPtr<T>) -> R<Handle> {
    let access = if access == file_map::COPY { section::MAP_READ } else { access };
    let access =
        if access & file_map::EXECUTE != 0 { (access & !file_map::EXECUTE) | section::MAP_EXECUTE } else { access };
    open_named(name, inherit, |h, oa| ntdll::NtOpenSection(h, access, oa))
}

/// `HANDLE OpenFileMappingW(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenFileMappingW(access: u32, inherit: u32, name: GuestPtr<u16>) -> Handle {
    or_null(open(access, inherit, name))
}

/// `HANDLE OpenFileMappingA(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenFileMappingA(access: u32, inherit: u32, name: GuestPtr<u8>) -> Handle {
    or_null(open(access, inherit, name))
}

/// Map a view of `size` bytes, 0 for the rest, at `address`, if that is not NULL.
/// D173: WRITE wins over COPY; no data bits select a NOACCESS view.
fn map(section: Handle, access: u32, mut offset: u64, mut size: usize, address: GuestPtr<u8>) -> R<GuestPtr<u8>> {
    let protection = if access & file_map::WRITE != 0 {
        PAGE_READWRITE
    } else if access & file_map::COPY != 0 {
        PAGE_WRITECOPY
    } else if access & file_map::READ != 0 {
        PAGE_READONLY
    } else {
        PAGE_NOACCESS
    };
    let protection =
        if protection != PAGE_NOACCESS && access & file_map::EXECUTE != 0 { protection << 4 } else { protection };
    let allocation = if access & file_map::LARGE_PAGES != 0 { MEM_LARGE_PAGES } else { 0 };
    // TARGETS_INVALID is accepted and ignored: minwine has no CFG (D170).
    let mut base = address;
    // An image view's informational statuses (STATUS_IMAGE_NOT_AT_BASE,
    // STATUS_IMAGE_MACHINE_TYPE_MISMATCH) are successes: the view is mapped
    // (D445).
    check(ntdll::NtMapViewOfSection(
        section,
        CURRENT_PROCESS,
        GuestPtr::of(&mut base),
        0,
        0,
        GuestPtr::of(&mut offset),
        GuestPtr::of(&mut size),
        section::VIEW_SHARE,
        allocation,
        protection,
    ))?;
    Ok(base)
}

/// `LPVOID MapViewOfFileEx(HANDLE hFileMappingObject, DWORD dwDesiredAccess, DWORD
/// dwFileOffsetHigh, DWORD dwFileOffsetLow, SIZE_T dwNumberOfBytesToMap, LPVOID
/// lpBaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFileEx(
    section: Handle,
    access: u32,
    offset_high: u32,
    offset_low: u32,
    size: usize,
    address: GuestPtr<u8>,
) -> GuestPtr<u8> {
    or(map(section, access, joined(offset_high, offset_low), size, address), GuestPtr::null())
}

/// `LPVOID MapViewOfFile(HANDLE hFileMappingObject, DWORD dwDesiredAccess, DWORD
/// dwFileOffsetHigh, DWORD dwFileOffsetLow, SIZE_T dwNumberOfBytesToMap)`
#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFile(
    section: Handle,
    access: u32,
    offset_high: u32,
    offset_low: u32,
    size: usize,
) -> GuestPtr<u8> {
    MapViewOfFileEx(section, access, offset_high, offset_low, size, GuestPtr::null())
}

/// `BOOL UnmapViewOfFile(LPCVOID lpBaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn UnmapViewOfFile(address: GuestPtr<u8>) -> u32 {
    boolean(check(ntdll::NtUnmapViewOfSection(CURRENT_PROCESS, address)))
}

/// `BOOL FlushViewOfFile(LPCVOID lpBaseAddress, SIZE_T dwNumberOfBytesToFlush)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushViewOfFile(address: GuestPtr<u8>, size: usize) -> u32 {
    let (mut base, mut length, mut iosb) = (address, size, IoStatusBlock::default());
    let (base, length) = (GuestPtr::of(&mut base), GuestPtr::of(&mut length));
    let s = ntdll::NtFlushVirtualMemory(CURRENT_PROCESS, base, length, GuestPtr::of(&mut iosb));
    boolean(if s == NtStatus::NOT_MAPPED_DATA { Ok(()) } else { check(s) })
}

// ------------------------------------------------------------ M11 (D1111)

/// `NUMA_NO_PREFERRED_NODE`.
const NUMA_NO_PREFERRED_NODE: u32 = u32::MAX;
/// `UnmapViewOfFileEx`'s flags.
const MEM_UNMAP_WITH_TRANSIENT_BOOST: u32 = 1;
const MEM_PRESERVE_PLACEHOLDER: u32 = 2;

/// `Ok` if `node` is a preference the system can take. A node past the highest is
/// `ERROR_INVALID_PARAMETER` (inferred). The preference itself is a hint:
/// the host places the pages.
fn node_ok(node: u32) -> R<()> {
    let mut highest = 0u32;
    let known = node == NUMA_NO_PREFERRED_NODE
        || cpu::GetNumaHighestNodeNumber(GuestPtr::of(&mut highest).arg()) != 0 && node <= highest;
    if known { Ok(()) } else { Err(Win32::INVALID_PARAMETER) }
}

/// `HANDLE CreateFileMappingNumaW(HANDLE hFile, LPSECURITY_ATTRIBUTES
/// lpFileMappingAttributes, DWORD flProtect, DWORD dwMaximumSizeHigh, DWORD
/// dwMaximumSizeLow, LPCWSTR lpName, DWORD nndPreferred)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingNumaW(
    file: FileHandle,
    security: GuestPtr<SecurityAttributes>,
    protect: u32,
    size_high: u32,
    size_low: u32,
    name: GuestPtr<u16>,
    node: u32,
) -> Handle {
    or_null(node_ok(node).and_then(|()| create(file, security, protect, joined(size_high, size_low), name)))
}

/// `LPVOID MapViewOfFileExNuma(HANDLE hFileMappingObject, DWORD
/// dwDesiredAccess, DWORD dwFileOffsetHigh, DWORD dwFileOffsetLow, SIZE_T
/// dwNumberOfBytesToMap, LPVOID lpBaseAddress, DWORD nndPreferred)`.
#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFileExNuma(
    section: Handle,
    access: u32,
    offset_high: u32,
    offset_low: u32,
    size: usize,
    address: GuestPtr<u8>,
    node: u32,
) -> GuestPtr<u8> {
    let view = node_ok(node).and_then(|()| map(section, access, joined(offset_high, offset_low), size, address));
    or(view, GuestPtr::null())
}

/// `HANDLE CreateFileMappingFromApp(HANDLE hFile, PSECURITY_ATTRIBUTES
/// SecurityAttributes, ULONG PageProtection, ULONG64 MaximumSize, PCWSTR
/// Name)`: `CreateFileMappingW`. The protections Learn does not list for it,
/// the executable ones, are taken as well (native run 51620172278,
/// `from-app-execute-*`, D1156).
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingFromApp(
    file: FileHandle,
    security: GuestPtr<SecurityAttributes>,
    protect: u32,
    size: u64,
    name: GuestPtr<u16>,
) -> Handle {
    or_null(create(file, security, protect, size, name))
}

/// `PVOID MapViewOfFileFromApp(HANDLE hFileMappingObject, ULONG
/// DesiredAccess, ULONG64 FileOffset, SIZE_T NumberOfBytesToMap)`:
/// `MapViewOfFile`; an executable view is refused as that one refuses it
/// (observed for a section without execution: `ERROR_ACCESS_DENIED`).
#[unsafe(no_mangle)]
pub extern "system" fn MapViewOfFileFromApp(section: Handle, access: u32, offset: u64, size: usize) -> GuestPtr<u8> {
    or(map(section, access, offset, size, GuestPtr::null()), GuestPtr::null())
}

/// `BOOL UnmapViewOfFileEx(PVOID BaseAddress, ULONG UnmapFlags)`: the
/// transient boost is a hint about the pages' priority (Learn) and changes
/// nothing. minwine maps no view into a placeholder, and any other view
/// with `MEM_PRESERVE_PLACEHOLDER` is `ERROR_INVALID_ADDRESS`; another flag
/// is `ERROR_INVALID_PARAMETER` (both observed, D1156). The view stays
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UnmapViewOfFileEx(address: GuestPtr<u8>, flags: u32) -> u32 {
    match flags {
        0 | MEM_UNMAP_WITH_TRANSIENT_BOOST => UnmapViewOfFile(address),
        f if f & !(MEM_UNMAP_WITH_TRANSIENT_BOOST | MEM_PRESERVE_PLACEHOLDER) != 0 => {
            boolean(Err(Win32::INVALID_PARAMETER))
        }
        _ => boolean(Err(INVALID_ADDRESS)),
    }
}
