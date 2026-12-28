//! Directory change notifications (M9 Task 16, D297, D1444):
//! `ReadDirectoryChangesW`/`ExW` and the change-notification handles of
//! `FindFirstChangeNotification`, over `NtNotifyChangeDirectoryFileEx`.

use core::sync::atomic::AtomicU64;

use nt_types::NtStatus;
use nt_types::abi::{IoStatusBlock, Overlapped};
use nt_types::file::{access as acc, disposition, notify as n, options as opt, share};

use crate::answer::*;
use crate::handle::{FileHandle, Handle};
use crate::io;
use crate::nt::{self, Completion, IoApc, IoContext, OBJ_CASE_INSENSITIVE, imports as ntdll};
use crate::ptr::{FnPtr, GuestPtr, GuestSlice, start_of};
use crate::text::Char;

/// The `IO_STATUS_BLOCK` of every change-notification handle's request
/// (D297): the handle's own event reports the change, so no one reads it.
static CHANGE_IOSB: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// A watch of a directory.
#[derive(Clone, Copy)]
struct Watch {
    directory: FileHandle,
    /// Where the changes go.
    buffer: GuestSlice<u8>,
    tree: bool,
    /// `FILE_NOTIFY_CHANGE_*`.
    filter: u32,
    /// The records' form.
    class: u32,
}

impl Watch {
    fn ask(self, event: Handle, apc: FnPtr<IoApc>, context: IoContext, iosb: GuestPtr<IoStatusBlock>) -> NtStatus {
        ntdll::NtNotifyChangeDirectoryFileEx(
            self.directory,
            event,
            apc,
            context,
            iosb,
            self.buffer.ptr(),
            self.buffer.len() as u32,
            self.filter,
            self.tree.into(),
            self.class,
        )
    }

    /// `ReadDirectoryChangesW` and `ExW`: without an `OVERLAPPED`, the call and
    /// a wait on the handle if it pends; with one, its `Internal` is the
    /// request's `IO_STATUS_BLOCK` and its `hEvent` the event (D260), or the
    /// completion routine is queued as `ReadFileEx`'s is.
    fn read(self, returned: GuestPtr<u32>, ov: GuestPtr<Overlapped>, routine: FnPtr<Completion>) -> R<()> {
        if ov.is_null() {
            let (status, bytes) =
                io::waited(self.directory, |iosb| self.ask(Handle::NULL, FnPtr::null(), IoContext::NONE, iosb));
            check(status)?;
            // An overflow is TRUE with 0 bytes (documented).
            if !returned.is_null() {
                returned.write(bytes);
            }
            return Ok(());
        }
        let status = if routine.is_null() {
            io::overlapped(ov, |event, context, iosb| self.ask(event, FnPtr::null(), context, iosb))
        } else {
            io::begin(ov);
            self.ask(Handle::NULL, FnPtr::of(io::completed as IoApc), IoContext::routine(routine), ov.cast())
        };
        if status.is_error() {
            return Err(of_status(status));
        }
        // Queued, or complete already: the bytes come from the OVERLAPPED.
        set_last(Win32::SUCCESS);
        Ok(())
    }
}

/// `BOOL ReadDirectoryChangesW(HANDLE hDirectory, LPVOID lpBuffer, DWORD nBufferLength,
/// BOOL bWatchSubtree, DWORD dwNotifyFilter, LPDWORD lpBytesReturned,
/// LPOVERLAPPED lpOverlapped, LPOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReadDirectoryChangesW(
    directory: FileHandle,
    buffer: GuestPtr<u8>,
    length: u32,
    subtree: u32,
    filter: u32,
    returned: GuestPtr<u32>,
    ov: GuestPtr<Overlapped>,
    routine: FnPtr<Completion>,
) -> u32 {
    let class = n::CLASS_INFORMATION;
    ReadDirectoryChangesExW(directory, buffer, length, subtree, filter, returned, ov, routine, class)
}

/// `BOOL ReadDirectoryChangesExW(..., LPOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine,
/// READ_DIRECTORY_NOTIFY_INFORMATION_CLASS ReadDirectoryNotifyInformationClass)`:
/// `ReadDirectoryNotifyInformation` only; the extended class is refused
/// (`ERROR_NOT_SUPPORTED`, D297).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReadDirectoryChangesExW(
    directory: FileHandle,
    buffer: GuestPtr<u8>,
    length: u32,
    subtree: u32,
    filter: u32,
    returned: GuestPtr<u32>,
    ov: GuestPtr<Overlapped>,
    routine: FnPtr<Completion>,
    class: u32,
) -> u32 {
    let buffer = GuestSlice::new(buffer, length as usize);
    boolean(Watch { directory, buffer, tree: subtree != 0, filter, class }.read(returned, ov, routine))
}

/// A zero-length request on a change-notification handle: its completion
/// sets the handle's own event (D260, D297).
fn arm(directory: FileHandle, tree: bool, filter: u32) -> R<()> {
    let buffer = GuestSlice::new(GuestPtr::null(), 0);
    let watch = Watch { directory, buffer, tree, filter, class: n::CLASS_INFORMATION };
    check(watch.ask(Handle::NULL, FnPtr::null(), IoContext::NONE, start_of(&CHANGE_IOSB).cast()))
}

/// The directory, opened asynchronously for listing, with its first request (D297).
fn watched<T: Char>(path: GuestPtr<T>, tree: bool, filter: u32) -> R<FileHandle> {
    // Every share mode; no synchronous option: the handle is a waitable
    // asynchronous file object.
    let open = nt::Create {
        access: acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE,
        attributes: 0,
        share: share::VALID,
        disposition: disposition::FILE_OPEN,
        options: opt::FILE_DIRECTORY_FILE,
    };
    let (directory, _) = open.file(&mut T::path(path)?.attributes(OBJ_CASE_INSENSITIVE)).map_err(of_status)?;
    arm(directory.handle(), tree, filter)?;
    Ok(directory.into_handle())
}

/// `HANDLE FindFirstChangeNotificationW(LPCWSTR lpPathName, BOOL bWatchSubtree,
/// DWORD dwNotifyFilter)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstChangeNotificationW(path: GuestPtr<u16>, subtree: u32, filter: u32) -> FileHandle {
    or_invalid(watched(path, subtree != 0, filter))
}

/// `HANDLE FindFirstChangeNotificationA(LPCSTR lpPathName, BOOL bWatchSubtree,
/// DWORD dwNotifyFilter)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstChangeNotificationA(path: GuestPtr<u8>, subtree: u32, filter: u32) -> FileHandle {
    or_invalid(watched(path, subtree != 0, filter))
}

/// `BOOL FindNextChangeNotification(HANDLE hChangeHandle)`: the next request;
/// the watch keeps the first call's filter and subtree (D297), so the
/// filter passed here is not used.
#[unsafe(no_mangle)]
pub extern "system" fn FindNextChangeNotification(directory: FileHandle) -> u32 {
    boolean(arm(directory, false, n::CHANGE_FILE_NAME))
}

/// `BOOL FindCloseChangeNotification(HANDLE hChangeHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn FindCloseChangeNotification(directory: FileHandle) -> u32 {
    boolean(check(ntdll::NtClose(directory.into())))
}
