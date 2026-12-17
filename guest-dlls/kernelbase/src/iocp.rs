//! I/O completion ports, the Win32 face (M9 Task 12, D267): ports and file
//! association over `NtCreateIoCompletion` and `NtSetInformationFile`
//! (`FileCompletionInformation`), packets over `NtSetIoCompletion` and
//! `NtRemoveIoCompletion(Ex)`, and the notification modes.

use guest_common::ptr::{addr_of, write_ptr, write_u32};
use nt_types::NtStatus;
use nt_types::abi::FileCompletionInformation;
use nt_types::file::info_class as ic;
use nt_types::sync::io_completion as ioc;

use crate::base::{self, FALSE, INVALID_HANDLE_VALUE, IoStatusBlock, TRUE, bool_of, err, fail};
use crate::imports;
use crate::sync::{WAIT_IO_COMPLETION, WAIT_TIMEOUT, timeout};
use nt_types::{Ptr, SPtr};

/// `ERROR_ABANDONED_WAIT_0`: the port closed during the call (documented).
const ERROR_ABANDONED_WAIT_0: u32 = 735;

/// A new port with this concurrency value (0: the number of processors).
fn new_port(threads: u32) -> Result<u64, u32> {
    let mut h = 0u64;
    let s = imports::NtCreateIoCompletion(addr_of(&mut h), ioc::ALL_ACCESS, 0, threads);
    if NtStatus(s).is_success() { Ok(h) } else { Err(s) }
}

/// `HANDLE CreateIoCompletionPort(HANDLE FileHandle, HANDLE ExistingCompletionPort,
/// ULONG_PTR CompletionKey, DWORD NumberOfConcurrentThreads)`: NULL on failure.
#[unsafe(no_mangle)]
pub extern "system" fn CreateIoCompletionPort(file: SPtr, existing: SPtr, key: Ptr, threads: u32) -> u64 {
    let file = nt_types::wide_s(file);
    let existing = nt_types::wide_s(existing);
    let key = nt_types::wide(key);
    if file == INVALID_HANDLE_VALUE {
        // The documentation requires ExistingCompletionPort NULL here.
        if existing != 0 {
            base::set_error(err::INVALID_PARAMETER);
            return 0;
        }
        return new_port(threads).unwrap_or_else(|s| {
            base::nt_error(s);
            0
        });
    }
    let (port, created) = if existing == 0 {
        match new_port(threads) {
            Ok(p) => (p, true),
            Err(s) => {
                base::nt_error(s);
                return 0;
            }
        }
    } else {
        (existing, false)
    };
    let mut info = FileCompletionInformation { port: nt_types::narrow(port), key: nt_types::narrow(key) };
    let s = crate::file::set_info(
        file,
        ic::FILE_COMPLETION_INFORMATION,
        addr_of(&mut info),
        size_of::<FileCompletionInformation>() as u32,
    );
    if !NtStatus(s).is_success() {
        if created {
            imports::NtClose(port);
        }
        base::nt_error(s);
        return 0;
    }
    port
}

/// `BOOL GetQueuedCompletionStatus(HANDLE CompletionPort, LPDWORD lpNumberOfBytesTransferred,
/// PULONG_PTR lpCompletionKey, LPOVERLAPPED *lpOverlapped, DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn GetQueuedCompletionStatus(port: SPtr, bytes: Ptr, key: Ptr, overlapped: Ptr, ms: u32) -> u32 {
    let port = nt_types::wide_s(port);
    let bytes = nt_types::wide(bytes);
    let key = nt_types::wide(key);
    let overlapped = nt_types::wide(overlapped);
    let (mut k, mut ctx, mut iosb) = (0u64, 0u64, IoStatusBlock::default());
    let mut li = 0i64;
    let t = timeout(ms, &mut li);
    let s = imports::NtRemoveIoCompletion(port, addr_of(&mut k), addr_of(&mut ctx), addr_of(&mut iosb), t);
    if s == NtStatus::SUCCESS.to_raw() {
        // A packet: its count, key and OVERLAPPED, then its own status.
        write_u32(bytes, nt_types::wide(iosb.information) as u32);
        write_ptr(key, k);
        write_ptr(overlapped, ctx);
        let status = nt_types::wide(iosb.status) as u32;
        if NtStatus(status).is_success() {
            return TRUE;
        }
        base::nt_error(status);
        return FALSE;
    }
    // No packet: *lpOverlapped is NULL (documented).
    write_ptr(overlapped, 0);
    match NtStatus(s) {
        NtStatus::TIMEOUT => fail(WAIT_TIMEOUT),
        NtStatus::ABANDONED_WAIT_0 => fail(ERROR_ABANDONED_WAIT_0),
        _ => bool_of(s),
    }
}

/// `BOOL GetQueuedCompletionStatusEx(HANDLE CompletionPort, LPOVERLAPPED_ENTRY
/// lpCompletionPortEntries, ULONG ulCount, PULONG ulNumEntriesRemoved, DWORD dwMilliseconds,
/// BOOL fAlertable)`: an `OVERLAPPED_ENTRY` has the layout of a
/// `FILE_IO_COMPLETION_INFORMATION`, so the array is passed as it is.
#[unsafe(no_mangle)]
pub extern "system" fn GetQueuedCompletionStatusEx(
    port: SPtr,
    entries: Ptr,
    count: u32,
    removed: Ptr,
    ms: u32,
    alertable: u32,
) -> u32 {
    let port = nt_types::wide_s(port);
    let entries = nt_types::wide(entries);
    let removed = nt_types::wide(removed);
    let mut li = 0i64;
    let t = timeout(ms, &mut li);
    let s = imports::NtRemoveIoCompletionEx(port, entries, count, removed, t, (alertable != 0) as u8);
    if s == NtStatus::SUCCESS.to_raw() {
        return TRUE;
    }
    if removed != 0 {
        write_u32(removed, 0);
    }
    match NtStatus(s) {
        NtStatus::TIMEOUT => fail(WAIT_TIMEOUT),
        NtStatus::USER_APC | NtStatus::ALERTED => fail(WAIT_IO_COMPLETION),
        NtStatus::ABANDONED_WAIT_0 => fail(ERROR_ABANDONED_WAIT_0),
        _ => {
            base::nt_error(s);
            FALSE
        }
    }
}

/// `BOOL PostQueuedCompletionStatus(HANDLE CompletionPort, DWORD dwNumberOfBytesTransferred,
/// ULONG_PTR dwCompletionKey, LPOVERLAPPED lpOverlapped)`
#[unsafe(no_mangle)]
pub extern "system" fn PostQueuedCompletionStatus(port: SPtr, bytes: u32, key: Ptr, overlapped: Ptr) -> u32 {
    let port = nt_types::wide_s(port);
    let key = nt_types::wide(key);
    let overlapped = nt_types::wide(overlapped);
    bool_of(imports::NtSetIoCompletion(port, key, overlapped, NtStatus::SUCCESS.to_raw(), bytes as u64))
}

/// `BOOL SetFileCompletionNotificationModes(HANDLE FileHandle, UCHAR Flags)`: or-ed in, never
/// cleared (documented).
#[unsafe(no_mangle)]
pub extern "system" fn SetFileCompletionNotificationModes(file: SPtr, flags: u8) -> u32 {
    let file = nt_types::wide_s(file);
    let mut modes = flags as u32;
    let s = crate::file::set_info(file, ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION, addr_of(&mut modes), 4);
    bool_of(s)
}
