//! `psapi.h`'s working-set, mapped-file, image-name, driver and page-file
//! functions (D1118), over `NtQueryVirtualMemory` and
//! `NtQueryInformationProcess`. As in [`crate::psapi`], another process's
//! memory is `ERROR_NOT_SUPPORTED`.
//!
//! The errors are Learn's where it names one; the others are inferred, and
//! each function says so.

use guest_common::ptr::{self, GuestPtr, addr_of, write_u32};
use nt_types::abi::UnicodeString;
use nt_types::memory::{
    MEMORY_MAPPED_FILENAME_INFORMATION, MEMORY_WORKING_SET_EX_INFORMATION, MEMORY_WORKING_SET_INFORMATION,
    PROCESS_IMAGE_FILE_NAME,
};
use nt_types::{Ptr, SPtr};

use crate::base::{self, TRUE, err, fail};
use crate::imports::{self, HeapBlock};
use crate::psapi::{PROCESS_QUERY_INFORMATION, PROCESS_VM_READ, granted, own};

const PROCESS_SET_QUOTA: u32 = 0x100;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
/// `ERROR_GEN_FAILURE`.
const GEN_FAILURE: u32 = 31;
/// Room for the longest `UNICODE_STRING` with its text and a NUL.
const NAME_ROOM: u32 = 16 + 0x1_0000;

/// The calling process's handle, with every right of `need`.
fn own_with(h: u64, need: u32) -> Result<(), u32> {
    own(h)?;
    if granted(h) & need == need { Ok(()) } else { Err(err::ACCESS_DENIED) }
}

fn done(status: u32) -> u32 {
    if status == 0 {
        return TRUE;
    }
    base::nt_error(status);
    0
}

/// `BOOL K32QueryWorkingSet(HANDLE hProcess, PVOID pv, DWORD cb)`: a
/// `PSAPI_WORKING_SET_INFORMATION` of the pages in memory. A buffer too
/// small is `ERROR_BAD_LENGTH` with `NumberOfEntries` set (Learn). The
/// handle needs `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` (Learn).
/// `ShareCount` is 2 for a page others map too, however many they are.
#[unsafe(no_mangle)]
pub extern "system" fn K32QueryWorkingSet(h: SPtr, info: Ptr, cb: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    if let Err(e) = own_with(h, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ) {
        return fail(e);
    }
    done(imports::NtQueryVirtualMemory(u64::MAX, 0, MEMORY_WORKING_SET_INFORMATION, info, cb.into(), 0))
}

/// `BOOL K32QueryWorkingSetEx(HANDLE hProcess, PVOID pv, DWORD cb)`: the
/// attributes of the page at each `PSAPI_WORKING_SET_EX_INFORMATION`'s
/// address; 0 for one not in memory. The handle needs
/// `PROCESS_QUERY_INFORMATION` (Learn); a `cb` short of one entry is
/// `ERROR_BAD_LENGTH`, and a part of one after the last is left alone
/// (D1159). `Locked` is set for a page
/// `VirtualLock` holds (D1111); `Node` and `LargePage` stay 0.
#[unsafe(no_mangle)]
pub extern "system" fn K32QueryWorkingSetEx(h: SPtr, info: Ptr, cb: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    if let Err(e) = own_with(h, PROCESS_QUERY_INFORMATION) {
        return fail(e);
    }
    done(imports::NtQueryVirtualMemory(u64::MAX, 0, MEMORY_WORKING_SET_EX_INFORMATION, info, cb.into(), 0))
}

/// `BOOL K32EmptyWorkingSet(HANDLE hProcess)`: "removes as many pages as
/// possible" (Learn), which here is none: the host's kernel decides what
/// stays in memory. The handle needs `PROCESS_SET_QUOTA` and
/// `PROCESS_QUERY_INFORMATION` or `PROCESS_QUERY_LIMITED_INFORMATION`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn K32EmptyWorkingSet(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    if let Err(e) = own_with(h, PROCESS_SET_QUOTA) {
        return fail(e);
    }
    if granted(h) & (PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION) == 0 {
        return fail(err::ACCESS_DENIED);
    }
    TRUE
}

/// `BOOL K32InitializeProcessForWsWatch(HANDLE hProcess)`: minwine records
/// no page faults, so the monitoring cannot start: `ERROR_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn K32InitializeProcessForWsWatch(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    fail(own_with(h, PROCESS_QUERY_INFORMATION).err().unwrap_or(err::NOT_SUPPORTED))
}

/// `BOOL K32GetWsChanges(HANDLE hProcess, PPSAPI_WS_WATCH_INFORMATION
/// lpWatchInfo, DWORD cb)`: no monitoring can be on
/// ([`K32InitializeProcessForWsWatch`]), and Windows' error before it is
/// `ERROR_GEN_FAILURE` (D1159).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetWsChanges(h: SPtr, _info: Ptr, _cb: u32) -> u32 {
    let h = nt_types::wide_s(h);
    fail(own_with(h, PROCESS_QUERY_INFORMATION).err().unwrap_or(GEN_FAILURE))
}

/// `BOOL K32GetWsChangesEx(HANDLE hProcess, PPSAPI_WS_WATCH_INFORMATION_EX
/// lpWatchInfoEx, PDWORD cb)`: as [`K32GetWsChanges`] (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetWsChangesEx(h: SPtr, _info: Ptr, _cb: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    fail(own_with(h, PROCESS_QUERY_INFORMATION).err().unwrap_or(GEN_FAILURE))
}

/// The `UNICODE_STRING` answer of `query` (buffer, length): a heap block
/// holding it, the address of its text and its units; the Win32 error
/// (recorded) otherwise.
fn nt_name(query: impl FnOnce(u64, u32) -> u32) -> Option<(HeapBlock, u64, u32)> {
    let Some(block) = HeapBlock::new(NAME_ROOM.into()) else {
        fail(err::NOT_ENOUGH_MEMORY);
        return None;
    };
    let status = query(block.addr(), NAME_ROOM);
    if status != 0 {
        base::nt_error(status);
        return None;
    }
    let name = GuestPtr::<UnicodeString>::new(block.addr()).read();
    Some((block, name.buffer.addr(), u32::from(name.length) / 2))
}

/// The name of the file mapped at `address` of the calling process or of one
/// it debugs (D1326).
fn mapped_name(h: u64, address: u64) -> Option<(HeapBlock, u64, u32)> {
    let of = match own_with(h, PROCESS_QUERY_INFORMATION) {
        Ok(()) => u64::MAX,
        Err(err::NOT_SUPPORTED) if granted(h) & PROCESS_QUERY_INFORMATION != 0 => h,
        Err(e) => {
            fail(e);
            return None;
        }
    };
    let name = nt_name(|buffer, length| {
        let class = MEMORY_MAPPED_FILENAME_INFORMATION;
        imports::NtQueryVirtualMemory(of, address, class, buffer, length.into(), 0)
    });
    if of == h && name.is_none() && ptr::last_error() == err::INVALID_HANDLE {
        // A process this one does not debug.
        fail(err::NOT_SUPPORTED);
    }
    name
}

/// Copy `units` characters of `SIZE` bytes from `text` to `out` (`size`
/// characters). A name that does not fit is cut, NUL-terminated, and
/// returns `size` with `ERROR_INSUFFICIENT_BUFFER` (Learn: "the string is
/// truncated and the function returns nSize"; the NUL is inferred).
fn cut<const SIZE: u64>(out: u64, size: u32, text: u64, units: u32) -> u32 {
    if size == 0 {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    let n = units.min(size - 1);
    ptr::copy(out, text, SIZE * u64::from(n));
    let mut nul = [0u8; 2];
    ptr::copy(out + SIZE * u64::from(n), addr_of(&mut nul), SIZE);
    if units >= size {
        base::set_error(err::INSUFFICIENT_BUFFER);
        return size;
    }
    n
}

/// `DWORD K32GetMappedFileNameW(HANDLE hProcess, LPVOID lpv, LPWSTR
/// lpFilename, DWORD nSize)`: the file mapped at `lpv`, an image or a view,
/// as a device path (`\Device\HarddiskVolume1\...`). The handle needs
/// `PROCESS_QUERY_INFORMATION` (Learn). Memory with no file is
/// `ERROR_UNEXP_NET_ERR` (private or free) or `ERROR_FILE_INVALID` (a
/// pagefile section), and a view of a `SEC_IMAGE` section is
/// `ERROR_NOT_SUPPORTED` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetMappedFileNameW(h: SPtr, address: Ptr, out: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let address = nt_types::wide(address);
    let out = nt_types::wide(out);
    match mapped_name(h, address) {
        Some((_block, text, units)) => cut::<2>(out, size, text, units),
        None => 0,
    }
}

/// `DWORD K32GetMappedFileNameA(...)`: the wide name in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetMappedFileNameA(h: SPtr, address: Ptr, out: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let address = nt_types::wide(address);
    let out = nt_types::wide(out);
    match mapped_name(h, address).map(|(_block, text, units)| ansi(text, units)) {
        Some(Some((block, n))) => cut::<1>(out, size, block.addr(), n),
        Some(None) => fail(err::NOT_ENOUGH_MEMORY),
        None => 0,
    }
}

/// The text in the ANSI code page: its block and length.
fn ansi(text: u64, units: u32) -> Option<(HeapBlock, u32)> {
    let room = 4 * units as usize + 1;
    let block = HeapBlock::new(room as u64)?;
    let n = base::to_ansi(text, units as usize, block.addr(), room);
    Some((block, n as u32))
}

fn image_name(h: u64) -> Option<(HeapBlock, u64, u32)> {
    nt_name(|buffer, length| imports::NtQueryInformationProcess(h, PROCESS_IMAGE_FILE_NAME, buffer, length, 0))
}

/// Copy the name whole or not at all: a buffer too small is
/// `ERROR_INSUFFICIENT_BUFFER` and 0 (Learn).
fn whole<const SIZE: u64>(out: u64, size: u32, text: u64, units: u32) -> u32 {
    if units >= size {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    cut::<SIZE>(out, size, text, units)
}

/// `DWORD K32GetProcessImageFileNameW(HANDLE hProcess, LPWSTR
/// lpImageFileName, DWORD nSize)`: the executable's path in device form, of
/// this process or a child. The handle needs `PROCESS_QUERY_INFORMATION` or
/// `PROCESS_QUERY_LIMITED_INFORMATION` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn K32GetProcessImageFileNameW(h: SPtr, out: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    match image_name(h) {
        Some((_block, text, units)) => whole::<2>(out, size, text, units),
        None => 0,
    }
}

/// `DWORD K32GetProcessImageFileNameA(...)`: the wide name in the ANSI code
/// page.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetProcessImageFileNameA(h: SPtr, out: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    match image_name(h).map(|(_block, text, units)| ansi(text, units)) {
        Some(Some((block, n))) => whole::<1>(out, size, block.addr(), n),
        Some(None) => fail(err::NOT_ENOUGH_MEMORY),
        None => 0,
    }
}

/// `BOOL K32EnumDeviceDrivers(LPVOID *lpImageBase, DWORD cb, LPDWORD
/// lpcbNeeded)`: minwine loads no kernel drivers and invents none:
/// `ERROR_NOT_SUPPORTED`, with `*lpcbNeeded` 0.
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumDeviceDrivers(_bases: Ptr, _cb: u32, needed: Ptr) -> u32 {
    let needed = nt_types::wide(needed);
    if needed != 0 {
        write_u32(needed, 0);
    }
    fail(err::NOT_SUPPORTED)
}

/// The four driver-name functions: no driver is loaded at any address:
/// `ERROR_INVALID_HANDLE` (inferred).
fn no_driver() -> u32 {
    fail(err::INVALID_HANDLE)
}

/// `DWORD K32GetDeviceDriverBaseNameA(LPVOID ImageBase, LPSTR lpFilename,
/// DWORD nSize)`: no driver has that address.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetDeviceDriverBaseNameA(_base: Ptr, _out: Ptr, _size: u32) -> u32 {
    no_driver()
}

/// `DWORD K32GetDeviceDriverBaseNameW(LPVOID ImageBase, LPWSTR lpBaseName,
/// DWORD nSize)`: no driver has that address.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetDeviceDriverBaseNameW(_base: Ptr, _out: Ptr, _size: u32) -> u32 {
    no_driver()
}

/// `DWORD K32GetDeviceDriverFileNameA(LPVOID ImageBase, LPSTR lpFilename,
/// DWORD nSize)`: no driver has that address.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetDeviceDriverFileNameA(_base: Ptr, _out: Ptr, _size: u32) -> u32 {
    no_driver()
}

/// `DWORD K32GetDeviceDriverFileNameW(LPVOID ImageBase, LPWSTR lpFilename,
/// DWORD nSize)`: no driver has that address.
#[unsafe(no_mangle)]
pub extern "system" fn K32GetDeviceDriverFileNameW(_base: Ptr, _out: Ptr, _size: u32) -> u32 {
    no_driver()
}

/// `BOOL K32EnumPageFilesW(PENUM_PAGE_FILE_CALLBACKW pCallBackRoutine,
/// LPVOID pContext)`: calls the routine for each page file. minwine has
/// none, as `GlobalMemoryStatusEx` reports a commit limit no larger than the
/// physical memory, so it succeeds without a call (inferred for a system
/// without page files). The host's swap is not shown.
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumPageFilesW(_callback: Ptr, _context: Ptr) -> u32 {
    TRUE
}

/// `BOOL K32EnumPageFilesA(PENUM_PAGE_FILE_CALLBACKA pCallBackRoutine,
/// LPVOID pContext)`: as [`K32EnumPageFilesW`].
#[unsafe(no_mangle)]
pub extern "system" fn K32EnumPageFilesA(_callback: Ptr, _context: Ptr) -> u32 {
    TRUE
}
