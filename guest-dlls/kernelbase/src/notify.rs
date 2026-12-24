//! Directory change notifications (M9 Task 16, D297):
//! `ReadDirectoryChangesW`/`ExW` and the change-notification handles of
//! `FindFirstChangeNotification`, over `NtNotifyChangeDirectoryFileEx`.

use core::sync::atomic::AtomicU64;

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, write_u32};
use nt_types::NtStatus;
use nt_types::abi::Overlapped;
use nt_types::file::{access as acc, notify as n, options as opt};

use crate::base::{
    self, FALSE, INVALID_HANDLE_VALUE, IoStatusBlock, NtPath, OBJ_CASE_INSENSITIVE, ObjectAttributes, TRUE, Wide, err,
};
use crate::file::{STATUS_PENDING, io_completion, nt_is_error};
use crate::imports;
use nt_types::{Ptr, SPtr};

/// The `IO_STATUS_BLOCK` of every change-notification handle's request
/// (D297): the handle's own event reports the change, so no one reads it.
static CHANGE_IOSB: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

fn change_iosb() -> u64 {
    CHANGE_IOSB.as_ptr() as u64
}

/// `ReadDirectoryChangesW` and `ExW`: without an `OVERLAPPED`, the call and
/// a wait on the handle if it pends; with one, its `Internal` is the
/// request's `IO_STATUS_BLOCK` and its `hEvent` the event (D260), or the
/// completion routine is queued as `ReadFileEx`'s is.
#[allow(clippy::too_many_arguments)]
fn read_changes(
    h: u64,
    buffer: u64,
    length: u32,
    subtree: u32,
    filter: u32,
    returned: u64,
    ov: u64,
    routine: u64,
    class: u32,
) -> u32 {
    let tree = (subtree != 0) as u8;
    if ov == 0 {
        let mut iosb = IoStatusBlock::default();
        let mut s =
            imports::NtNotifyChangeDirectoryFileEx(h, 0, 0, 0, addr_of(&mut iosb), buffer, length, filter, tree, class);
        if s == STATUS_PENDING {
            // An asynchronous handle with no OVERLAPPED: wait before this
            // frame's block goes away.
            imports::NtWaitForSingleObject(h, 0, 0);
            s = nt_types::wide(iosb.status) as u32;
        }
        if !NtStatus(s).is_success() {
            base::nt_error(s);
            return FALSE;
        }
        // An overflow is TRUE with 0 bytes (documented).
        if returned != 0 {
            write_u32(returned, nt_types::wide(iosb.information) as u32);
        }
        return TRUE;
    }
    let (event, apc, ctx) = if routine != 0 {
        (0, io_completion as extern "system" fn(nt_types::Ptr, nt_types::Ptr, nt_types::Ptr) as usize as u64, routine)
    } else {
        let event = field!(GuestPtr::<Overlapped>::new(ov), Overlapped.event).read();
        // The completion-port context, unless the event's low bit asks for
        // no packet (D267).
        (event, 0, if event & 1 != 0 { 0 } else { ov })
    };
    field!(GuestPtr::<Overlapped>::new(ov), Overlapped.internal).write(nt_types::narrow(STATUS_PENDING as u64));
    let s = imports::NtNotifyChangeDirectoryFileEx(
        h,
        nt_types::wide(event),
        apc,
        ctx,
        ov,
        buffer,
        length,
        filter,
        tree,
        class,
    );
    if nt_is_error(s) {
        base::nt_error(s);
        return FALSE;
    }
    // Queued, or complete already: the bytes come from the OVERLAPPED.
    base::set_error(err::SUCCESS);
    TRUE
}

/// `BOOL ReadDirectoryChangesW(HANDLE hDirectory, LPVOID lpBuffer, DWORD nBufferLength,
/// BOOL bWatchSubtree, DWORD dwNotifyFilter, LPDWORD lpBytesReturned,
/// LPOVERLAPPED lpOverlapped, LPOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReadDirectoryChangesW(
    h: SPtr,
    buffer: Ptr,
    length: u32,
    subtree: u32,
    filter: u32,
    returned: Ptr,
    ov: Ptr,
    routine: Ptr,
) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let returned = nt_types::wide(returned);
    let ov = nt_types::wide(ov);
    let routine = nt_types::wide(routine);
    read_changes(h, buffer, length, subtree, filter, returned, ov, routine, n::CLASS_INFORMATION)
}

/// `BOOL ReadDirectoryChangesExW(..., LPOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine,
/// READ_DIRECTORY_NOTIFY_INFORMATION_CLASS ReadDirectoryNotifyInformationClass)`:
/// `ReadDirectoryNotifyInformation` only; the extended class is refused
/// (`ERROR_NOT_SUPPORTED`, D297).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReadDirectoryChangesExW(
    h: SPtr,
    buffer: Ptr,
    length: u32,
    subtree: u32,
    filter: u32,
    returned: Ptr,
    ov: Ptr,
    routine: Ptr,
    class: u32,
) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let returned = nt_types::wide(returned);
    let ov = nt_types::wide(ov);
    let routine = nt_types::wide(routine);
    read_changes(h, buffer, length, subtree, filter, returned, ov, routine, class)
}

/// A zero-length request on a change-notification handle: its completion
/// sets the handle's own event (D260, D297).
fn arm(h: u64, subtree: u32, filter: u32) -> u32 {
    imports::NtNotifyChangeDirectoryFileEx(
        h,
        0,
        0,
        0,
        change_iosb(),
        0,
        0,
        filter,
        (subtree != 0) as u8,
        n::CLASS_INFORMATION,
    )
}

/// `HANDLE FindFirstChangeNotificationW(LPCWSTR lpPathName, BOOL bWatchSubtree,
/// DWORD dwNotifyFilter)`: the directory, opened asynchronously for
/// listing, with its first request (D297).
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstChangeNotificationW(path: Ptr, subtree: u32, filter: u32) -> u64 {
    let path = nt_types::wide(path);
    let mut p = match NtPath::new(path) {
        Ok(p) => p,
        Err(s) => {
            base::nt_error(s);
            return INVALID_HANDLE_VALUE;
        }
    };
    let mut oa = ObjectAttributes::new(addr_of(&mut p.us), OBJ_CASE_INSENSITIVE);
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    // Every share mode; no synchronous option: the handle is a waitable
    // asynchronous file object.
    let s = imports::NtOpenFile(
        addr_of(&mut h),
        acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        7,
        opt::FILE_DIRECTORY_FILE,
    );
    if s != 0 {
        base::nt_error(s);
        return INVALID_HANDLE_VALUE;
    }
    let s = arm(h, subtree, filter);
    if !NtStatus(s).is_success() {
        imports::NtClose(h);
        base::nt_error(s);
        return INVALID_HANDLE_VALUE;
    }
    h
}

/// `HANDLE FindFirstChangeNotificationA(LPCSTR lpPathName, BOOL bWatchSubtree,
/// DWORD dwNotifyFilter)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstChangeNotificationA(path: Ptr, subtree: u32, filter: u32) -> u64 {
    let path = nt_types::wide(path);
    let Some(w) = Wide::from_ansi(path) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return INVALID_HANDLE_VALUE;
    };
    FindFirstChangeNotificationW(nt_types::narrow(w.ptr()), subtree, filter)
}

/// `BOOL FindNextChangeNotification(HANDLE hChangeHandle)`: the next request;
/// the watch keeps the first call's filter and subtree (D297), so the
/// filter passed here is not used.
#[unsafe(no_mangle)]
pub extern "system" fn FindNextChangeNotification(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let s = arm(h, 0, n::CHANGE_FILE_NAME);
    if !NtStatus(s).is_success() {
        base::nt_error(s);
        return FALSE;
    }
    TRUE
}

/// `BOOL FindCloseChangeNotification(HANDLE hChangeHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn FindCloseChangeNotification(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    base::bool_of(imports::NtClose(h))
}
