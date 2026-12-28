//! I/O completion ports, the Win32 face (M9 Task 12, D267, D1444): ports and file
//! association over `NtCreateIoCompletion` and `NtSetInformationFile`
//! (`FileCompletionInformation`), packets over `NtSetIoCompletion` and
//! `NtRemoveIoCompletion(Ex)`, and the notification modes.

use nt_types::abi::{FileCompletionInformation, IoStatusBlock, Overlapped};
use nt_types::file::info_class as ic;
use nt_types::sync::io_completion as ioc;
use nt_types::{NtStatus, narrow, wide};

use crate::answer::*;
use crate::handle::{FileHandle, Handle};
use crate::nt::{IoContext, Key, OverlappedEntry, Timeout, imports as ntdll};
use crate::owned::{Owned, set};
use crate::ptr::GuestPtr;
use crate::sync::{WAIT_IO_COMPLETION, WAIT_TIMEOUT};

/// A new port with this concurrency value (0: the number of processors).
fn new_port(threads: u32) -> R<Owned> {
    let mut port = Handle::NULL;
    check(ntdll::NtCreateIoCompletion(GuestPtr::of(&mut port), ioc::ALL_ACCESS, GuestPtr::null(), threads))?;
    Ok(Owned::new(port))
}

/// The packets of `file` go to `port`, with `key`.
fn associate(file: FileHandle, port: Handle, key: Key) -> R<()> {
    let mut info = FileCompletionInformation { port: narrow(port.wide()), key: key.0 };
    let (at, length) = (GuestPtr::of(&mut info).cast(), size_of::<FileCompletionInformation>());
    check(set(file, ic::FILE_COMPLETION_INFORMATION, at, length))
}

/// `HANDLE CreateIoCompletionPort(HANDLE FileHandle, HANDLE ExistingCompletionPort,
/// ULONG_PTR CompletionKey, DWORD NumberOfConcurrentThreads)`: NULL on failure.
#[unsafe(no_mangle)]
pub extern "system" fn CreateIoCompletionPort(file: FileHandle, existing: Handle, key: Key, threads: u32) -> Handle {
    let create = || {
        if existing.is_null() {
            let port = new_port(threads)?;
            if !file.is_invalid() {
                associate(file, port.handle(), key)?;
            }
            return Ok(port.into_handle());
        }
        if file.is_invalid() {
            // The documentation requires ExistingCompletionPort NULL here.
            return Err(Win32::INVALID_PARAMETER);
        }
        associate(file, existing, key)?;
        Ok(existing)
    };
    or_null(create())
}

/// The error of a call that took no packet.
fn no_packet(status: NtStatus) -> Win32 {
    match status {
        NtStatus::TIMEOUT => Win32(WAIT_TIMEOUT),
        NtStatus::USER_APC | NtStatus::ALERTED => Win32(WAIT_IO_COMPLETION),
        // The port closed during the call (documented).
        NtStatus::ABANDONED_WAIT_0 => ABANDONED_WAIT_0,
        status => of_status(status),
    }
}

/// `BOOL GetQueuedCompletionStatus(HANDLE CompletionPort, LPDWORD lpNumberOfBytesTransferred,
/// PULONG_PTR lpCompletionKey, LPOVERLAPPED *lpOverlapped, DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn GetQueuedCompletionStatus(
    port: Handle,
    bytes: GuestPtr<u32>,
    key: GuestPtr<Key>,
    overlapped: GuestPtr<GuestPtr<Overlapped>>,
    ms: u32,
) -> u32 {
    let (mut its_key, mut its_overlapped, mut iosb) = (Key::default(), GuestPtr::null(), IoStatusBlock::default());
    let status = ntdll::NtRemoveIoCompletion(
        port,
        GuestPtr::of(&mut its_key),
        GuestPtr::of(&mut its_overlapped),
        GuestPtr::of(&mut iosb),
        Timeout::new(ms).arg(),
    );
    if status != NtStatus::SUCCESS {
        // No packet: *lpOverlapped is NULL (documented).
        overlapped.write(GuestPtr::null());
        return boolean(Err(no_packet(status)));
    }
    // A packet: its count, key and OVERLAPPED, then its own status.
    bytes.write(wide(iosb.information) as u32);
    key.write(its_key);
    overlapped.write(its_overlapped);
    boolean(check(NtStatus(wide(iosb.status) as u32)))
}

/// `BOOL GetQueuedCompletionStatusEx(HANDLE CompletionPort, LPOVERLAPPED_ENTRY
/// lpCompletionPortEntries, ULONG ulCount, PULONG ulNumEntriesRemoved, DWORD dwMilliseconds,
/// BOOL fAlertable)`
#[unsafe(no_mangle)]
pub extern "system" fn GetQueuedCompletionStatusEx(
    port: Handle,
    entries: GuestPtr<OverlappedEntry>,
    count: u32,
    removed: GuestPtr<u32>,
    ms: u32,
    alertable: u32,
) -> u32 {
    let (mut timeout, alertable) = (Timeout::new(ms), (alertable != 0).into());
    let status = ntdll::NtRemoveIoCompletionEx(port, entries, count, removed, timeout.arg(), alertable);
    if status == NtStatus::SUCCESS {
        return 1;
    }
    if !removed.is_null() {
        removed.write(0);
    }
    boolean(Err(no_packet(status)))
}

/// `BOOL PostQueuedCompletionStatus(HANDLE CompletionPort, DWORD dwNumberOfBytesTransferred,
/// ULONG_PTR dwCompletionKey, LPOVERLAPPED lpOverlapped)`: nothing is read at
/// `lpOverlapped`, which may be any number.
#[unsafe(no_mangle)]
pub extern "system" fn PostQueuedCompletionStatus(
    port: Handle,
    bytes: u32,
    key: Key,
    overlapped: GuestPtr<Overlapped>,
) -> u32 {
    let context = IoContext::packet(overlapped);
    boolean(check(ntdll::NtSetIoCompletion(port, key, context, NtStatus::SUCCESS, bytes as usize)))
}

/// `BOOL SetFileCompletionNotificationModes(HANDLE FileHandle, UCHAR Flags)`: or-ed in, never
/// cleared (documented).
#[unsafe(no_mangle)]
pub extern "system" fn SetFileCompletionNotificationModes(file: FileHandle, flags: u8) -> u32 {
    let mut modes = u32::from(flags);
    let at = GuestPtr::of(&mut modes).cast();
    boolean(check(set(file, ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION, at, size_of::<u32>())))
}
