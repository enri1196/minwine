//! `psapi.h`'s working-set, mapped-file, image-name, driver and page-file
//! functions (D1118), over `NtQueryVirtualMemory` and
//! `NtQueryInformationProcess`. As in [`crate::psapi`], another process's
//! memory is `ERROR_NOT_SUPPORTED`.
//!
//! The errors are Learn's where it names one; the others are inferred, and
//! each function says so.

use nt_types::NtStatus;
use nt_types::abi::UnicodeString;
use nt_types::memory::{
    MEMORY_MAPPED_FILENAME_INFORMATION, MEMORY_WORKING_SET_EX_INFORMATION, MEMORY_WORKING_SET_INFORMATION,
    PROCESS_IMAGE_FILE_NAME,
};

use crate::answer::{GEN_FAILURE, R, Win32, boolean, check, or_zero, set_last};
use crate::handle::Handle;
use crate::nt::{CURRENT_PROCESS, imports as ntdll};
use crate::process::of_this_process;
use crate::psapi::{PROCESS_QUERY_INFORMATION, PROCESS_VM_READ, granted};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, Pod};
use crate::text::{Text, narrowed, put, room_at, touch_room, zeroed};

const PROCESS_SET_QUOTA: u32 = 0x100;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
/// Room for the longest `UNICODE_STRING` with its text and a NUL.
const NAME_ROOM: usize = 16 + 0x1_0000;

/// Is `process` this one, and does the handle have every right of `need`?
fn own_with(process: Handle, need: u32) -> R<()> {
    of_this_process(process)?;
    if granted(process) & need == need { Ok(()) } else { Err(Win32::ACCESS_DENIED) }
}

/// `NtQueryVirtualMemory` of this process's memory, straight to the program.
fn query(class: u32, info: GuestPtr<u8>, size: u32) -> R<()> {
    let (all, none) = (GuestPtr::null(), GuestPtr::null());
    check(ntdll::NtQueryVirtualMemory(CURRENT_PROCESS, all, class, info, size as usize, none))
}

/// `BOOL K32QueryWorkingSet(HANDLE hProcess, PVOID pv, DWORD cb)`: a
/// `PSAPI_WORKING_SET_INFORMATION` of the pages in memory. A buffer too
/// small is `ERROR_BAD_LENGTH` with `NumberOfEntries` set (Learn). The
/// handle needs `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` (Learn).
/// `ShareCount` is 2 for a page others map too, however many they are.
#[unsafe(no_mangle)]
pub extern "system" fn K32QueryWorkingSet(process: Handle, info: GuestPtr<u8>, size: u32) -> u32 {
    boolean(
        own_with(process, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)
            .and_then(|()| query(MEMORY_WORKING_SET_INFORMATION, info, size)),
    )
}

/// `BOOL K32QueryWorkingSetEx(HANDLE hProcess, PVOID pv, DWORD cb)`: the
/// attributes of the page at each `PSAPI_WORKING_SET_EX_INFORMATION`'s
/// address; 0 for one not in memory. The handle needs
/// `PROCESS_QUERY_INFORMATION` (Learn); a `cb` short of one entry is
/// `ERROR_BAD_LENGTH`, and a part of one after the last is left alone
/// (D1159). `Locked` is set for a page
/// `VirtualLock` holds (D1111); `Node` and `LargePage` stay 0.
#[unsafe(no_mangle)]
pub extern "system" fn K32QueryWorkingSetEx(process: Handle, info: GuestPtr<u8>, size: u32) -> u32 {
    boolean(
        own_with(process, PROCESS_QUERY_INFORMATION)
            .and_then(|()| query(MEMORY_WORKING_SET_EX_INFORMATION, info, size)),
    )
}

/// `BOOL K32EmptyWorkingSet(HANDLE hProcess)`: "removes as many pages as
/// possible" (Learn), which here is none: the host's kernel decides what
/// stays in memory. The handle needs `PROCESS_SET_QUOTA` and
/// `PROCESS_QUERY_INFORMATION` or `PROCESS_QUERY_LIMITED_INFORMATION`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn K32EmptyWorkingSet(process: Handle) -> u32 {
    const QUERY: u32 = PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
    boolean(
        own_with(process, PROCESS_SET_QUOTA)
            .and_then(|()| if granted(process) & QUERY == 0 { Err(Win32::ACCESS_DENIED) } else { Ok(()) }),
    )
}

/// `BOOL K32InitializeProcessForWsWatch(HANDLE hProcess)`: minwine records
/// no page faults, so the monitoring cannot start: `ERROR_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn K32InitializeProcessForWsWatch(process: Handle) -> u32 {
    boolean(own_with(process, PROCESS_QUERY_INFORMATION).and(Err(Win32::NOT_SUPPORTED)))
}

/// `BOOL K32GetWsChanges(HANDLE hProcess, PPSAPI_WS_WATCH_INFORMATION
/// lpWatchInfo, DWORD cb)`: no monitoring can be on
/// ([`K32InitializeProcessForWsWatch`]), and Windows' error before it is
/// `ERROR_GEN_FAILURE` (D1159).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetWsChanges(process: Handle, _info: GuestPtr<u8>, _size: u32) -> u32 {
    boolean(own_with(process, PROCESS_QUERY_INFORMATION).and(Err(GEN_FAILURE)))
}

/// `BOOL K32GetWsChangesEx(HANDLE hProcess, PPSAPI_WS_WATCH_INFORMATION_EX
/// lpWatchInfoEx, PDWORD cb)`: as [`K32GetWsChanges`] (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetWsChangesEx(process: Handle, _info: GuestPtr<u8>, _size: GuestPtr<u32>) -> u32 {
    boolean(own_with(process, PROCESS_QUERY_INFORMATION).and(Err(GEN_FAILURE)))
}

// ------------------------------------------------------------ names

/// The text that `ask` answers (a place and its length) with a `UNICODE_STRING`.
fn nt_name(ask: impl FnOnce(GuestPtr<u8>, usize) -> NtStatus) -> R<Text> {
    let mut block = zeroed::<u64>(NAME_ROOM / 8)?;
    let at = ptr::start_of_mut(&mut block).cast::<u8>();
    check(ask(at, NAME_ROOM))?;
    let name = at.cast::<UnicodeString>().read();
    Text::counted(GuestSlice::<u16>::new(name.buffer.into(), usize::from(name.length) / 2))
}

/// The name of the file mapped at `address` of the calling process or of one
/// it debugs (D1326).
fn mapped_name(process: Handle, address: GuestPtr<u8>) -> R<Text> {
    let own = match own_with(process, PROCESS_QUERY_INFORMATION) {
        Err(Win32::NOT_SUPPORTED) if granted(process) & PROCESS_QUERY_INFORMATION != 0 => false,
        own => own.map(|()| true)?,
    };
    let of = if own { CURRENT_PROCESS } else { process };
    let name = nt_name(|to, room| {
        let class = MEMORY_MAPPED_FILENAME_INFORMATION;
        ntdll::NtQueryVirtualMemory(of, address, class, to, room, GuestPtr::null())
    });
    name.map_err(|e| match e {
        // A process this one does not debug.
        Win32::INVALID_HANDLE if !own => Win32::NOT_SUPPORTED,
        e => e,
    })
}

/// `text` to `out`, which has room for `size` characters. One that does not
/// fit is cut, NUL-terminated, and returns `size` with
/// `ERROR_INSUFFICIENT_BUFFER` (Learn: "the string is truncated and the
/// function returns nSize"; native run 52289337856).
fn cut<T: Pod + Default>(text: &[T], out: GuestPtr<T>, size: u32) -> R<u32> {
    let last = size.checked_sub(1).ok_or(Win32::INSUFFICIENT_BUFFER)?;
    let n = text.len().min(last as usize);
    put(out, &text[..n]);
    out.add(n).write(T::default());
    if text.len() > n {
        set_last(Win32::INSUFFICIENT_BUFFER);
        return Ok(size);
    }
    Ok(n as u32)
}

/// `DWORD K32GetMappedFileNameW(HANDLE hProcess, LPVOID lpv, LPWSTR
/// lpFilename, DWORD nSize)`: the file mapped at `lpv`, an image or a view,
/// as a device path (`\Device\HarddiskVolume1\...`). The handle needs
/// `PROCESS_QUERY_INFORMATION` (Learn). Memory with no file is
/// `ERROR_UNEXP_NET_ERR` (private or free) or `ERROR_FILE_INVALID` (a
/// pagefile section), and a view of a `SEC_IMAGE` section is
/// `ERROR_NOT_SUPPORTED` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetMappedFileNameW(
    process: Handle,
    address: GuestPtr<u8>,
    out: GuestPtr<u16>,
    size: u32,
) -> u32 {
    touch_room(room_at(out, size));
    or_zero(mapped_name(process, address).and_then(|name| cut(name.units(), out, size)))
}

/// `DWORD K32GetMappedFileNameA(...)`: the wide name in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetMappedFileNameA(
    process: Handle,
    address: GuestPtr<u8>,
    out: GuestPtr<u8>,
    size: u32,
) -> u32 {
    touch_room(room_at(out, size));
    or_zero(mapped_name(process, address).and_then(|name| cut(&narrowed(name.units())?, out, size)))
}

/// The path of the exe of `process` in device form.
fn image_name(process: Handle) -> R<Text> {
    nt_name(|to, room| {
        ntdll::NtQueryInformationProcess(process, PROCESS_IMAGE_FILE_NAME, to, room as u32, GuestPtr::null())
    })
}

/// The name whole or not at all: a buffer too small is
/// `ERROR_INSUFFICIENT_BUFFER` and 0 (Learn).
fn whole<T: Pod + Default>(text: &[T], out: GuestPtr<T>, size: u32) -> R<u32> {
    if text.len() >= size as usize { Err(Win32::INSUFFICIENT_BUFFER) } else { cut(text, out, size) }
}

/// `DWORD K32GetProcessImageFileNameW(HANDLE hProcess, LPWSTR
/// lpImageFileName, DWORD nSize)`: the executable's path in device form, of
/// this process or a child. The handle needs `PROCESS_QUERY_INFORMATION` or
/// `PROCESS_QUERY_LIMITED_INFORMATION` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetProcessImageFileNameW(process: Handle, out: GuestPtr<u16>, size: u32) -> u32 {
    touch_room(room_at(out, size));
    or_zero(image_name(process).and_then(|name| whole(name.units(), out, size)))
}

/// `DWORD K32GetProcessImageFileNameA(...)`: the wide name in the ANSI code
/// page.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetProcessImageFileNameA(process: Handle, out: GuestPtr<u8>, size: u32) -> u32 {
    touch_room(room_at(out, size));
    or_zero(image_name(process).and_then(|name| whole(&narrowed(name.units())?, out, size)))
}

// ------------------------------------------------------------ drivers and page files

/// `BOOL K32EnumDeviceDrivers(LPVOID *lpImageBase, DWORD cb, LPDWORD
/// lpcbNeeded)`: minwine loads no kernel drivers and invents none:
/// `ERROR_NOT_SUPPORTED`, with `*lpcbNeeded` 0.
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumDeviceDrivers(_bases: GuestPtr<GuestPtr<u8>>, _size: u32, needed: GuestPtr<u32>) -> u32 {
    if !needed.is_null() {
        needed.write(0);
    }
    boolean(Err(Win32::NOT_SUPPORTED))
}

/// The four driver-name functions: no driver is loaded at any address:
/// `ERROR_INVALID_HANDLE` (inferred).
fn no_driver() -> u32 {
    or_zero(Err(Win32::INVALID_HANDLE))
}

/// `DWORD K32GetDeviceDriverBaseNameA(LPVOID ImageBase, LPSTR lpFilename,
/// DWORD nSize)`: no driver has that address.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetDeviceDriverBaseNameA(_base: GuestPtr<u8>, _out: GuestPtr<u8>, _size: u32) -> u32 {
    no_driver()
}

/// `DWORD K32GetDeviceDriverBaseNameW(LPVOID ImageBase, LPWSTR lpBaseName,
/// DWORD nSize)`: no driver has that address.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetDeviceDriverBaseNameW(_base: GuestPtr<u8>, _out: GuestPtr<u16>, _size: u32) -> u32 {
    no_driver()
}

/// `DWORD K32GetDeviceDriverFileNameA(LPVOID ImageBase, LPSTR lpFilename,
/// DWORD nSize)`: no driver has that address.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetDeviceDriverFileNameA(_base: GuestPtr<u8>, _out: GuestPtr<u8>, _size: u32) -> u32 {
    no_driver()
}

/// `DWORD K32GetDeviceDriverFileNameW(LPVOID ImageBase, LPWSTR lpFilename,
/// DWORD nSize)`: no driver has that address.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetDeviceDriverFileNameW(_base: GuestPtr<u8>, _out: GuestPtr<u16>, _size: u32) -> u32 {
    no_driver()
}

/// `PENUM_PAGE_FILE_CALLBACKW` and `A`: the context, an
/// `ENUM_PAGE_FILE_INFORMATION` and the file's name.
type PageFile<T> = extern "system" fn(GuestPtr<u8>, GuestPtr<u8>, GuestPtr<T>) -> u32;

/// `BOOL K32EnumPageFilesW(PENUM_PAGE_FILE_CALLBACKW pCallBackRoutine,
/// LPVOID pContext)`: calls the routine for each page file. minwine has
/// none, as `GlobalMemoryStatusEx` reports a commit limit no larger than the
/// physical memory, so it succeeds without a call (inferred for a system
/// without page files). The host's swap is not shown.
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumPageFilesW(_callback: FnPtr<PageFile<u16>>, _context: GuestPtr<u8>) -> u32 {
    1
}

/// `BOOL K32EnumPageFilesA(PENUM_PAGE_FILE_CALLBACKA pCallBackRoutine,
/// LPVOID pContext)`: as [`K32EnumPageFilesW`].
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumPageFilesA(_callback: FnPtr<PageFile<u8>>, _context: GuestPtr<u8>) -> u32 {
    1
}
