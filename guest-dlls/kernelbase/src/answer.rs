//! What kernelbase's functions fail with (D1444): a [`Win32`] error that the
//! export makes the last one, once, as it returns; and between them and ntdll the
//! [`NtStatus`] itself.

use guest_common::ptr::{last_error, set_last_error};
use nt_types::NtStatus;

pub use guest_common::win32::Win32;

use crate::handle::{FileHandle, Handle};
use crate::nt;
use crate::ptr::GuestPtr;

/// The errors of `winerror.h` that guest-common has no name for.
pub const NO_MORE_FILES: Win32 = Win32(18);
pub const BAD_LENGTH: Win32 = Win32(24);
pub const GEN_FAILURE: Win32 = Win32(31);
pub const SHARING_VIOLATION: Win32 = Win32(32);
pub const HANDLE_EOF: Win32 = Win32(38);
pub const BAD_NETPATH: Win32 = Win32(53);
pub const FILE_EXISTS: Win32 = Win32(80);
pub const BUFFER_OVERFLOW: Win32 = Win32(111);
pub const MOD_NOT_FOUND: Win32 = Win32(126);
pub const NEGATIVE_SEEK: Win32 = Win32(131);
pub const DIR_NOT_ROOT: Win32 = Win32(144);
pub const DISCARDED: Win32 = Win32(157);
pub const NOT_LOCKED: Win32 = Win32(158);
pub const BAD_ARGUMENTS: Win32 = Win32(160);
pub const BAD_PATHNAME: Win32 = Win32(161);
pub const BAD_EXE_FORMAT: Win32 = Win32(193);
pub const FILENAME_EXCED_RANGE: Win32 = Win32(206);
pub const PIPE_BUSY: Win32 = Win32(231);
/// `ERROR_DIRECTORY`: what should be a directory is none.
pub const DIRECTORY: Win32 = Win32(267);
/// `Win32::NO_MORE_ITEMS`, of a table that is full.
pub const NO_MORE_ITEMS: Win32 = Win32::NO_MORE_ITEMS;
pub const ABANDONED_WAIT_0: Win32 = Win32(735);
/// `ERROR_TIMEOUT`, of a wait that a function reports as a failure.
pub const TIMEOUT: Win32 = Win32(1460);
pub const OPERATION_ABORTED: Win32 = Win32(995);
pub const IO_INCOMPLETE: Win32 = Win32(996);
pub const FILE_INVALID: Win32 = Win32(1006);
pub const IO_PENDING: Win32 = Win32(997);
pub const NOACCESS: Win32 = Win32(998);
pub const UNABLE_TO_REMOVE_REPLACED: Win32 = Win32(1175);
pub const UNABLE_TO_MOVE_REPLACEMENT: Win32 = Win32(1176);
pub const UNABLE_TO_MOVE_REPLACEMENT_2: Win32 = Win32(1177);
pub const REQUEST_ABORTED: Win32 = Win32(1235);
pub const PRIVILEGE_NOT_HELD: Win32 = Win32(1314);
pub const NOT_A_REPARSE_POINT: Win32 = Win32(4390);

/// An `HRESULT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct HResult(pub u32);

impl HResult {
    pub const OK: HResult = HResult(0);
    pub const INVALID_ARG: HResult = HResult(0x8007_0057);
}

/// `HRESULT_FROM_WIN32`.
impl From<Win32> for HResult {
    fn from(e: Win32) -> HResult {
        if e.is_success() { HResult::OK } else { HResult(0x8007_0000 | (e.0 & 0xFFFF)) }
    }
}

/// `HRESULT_FROM_NT`.
impl From<NtStatus> for HResult {
    fn from(status: NtStatus) -> HResult {
        HResult(status.to_raw() | 0x1000_0000)
    }
}

/// A value, or the error.
pub type R<T> = Result<T, Win32>;
/// A value, or ntdll's status.
pub type N<T> = Result<T, NtStatus>;

/// The error that a function of kernelbase's own has just set.
pub fn last() -> Win32 {
    Win32(last_error())
}

/// Make `e` the last error.
pub fn set_last(e: Win32) {
    set_last_error(e.0);
}

/// The error for `status`, which the TEB then has too (`RtlNtStatusToDosError`).
pub fn of_status(status: NtStatus) -> Win32 {
    nt::imports::RtlNtStatusToDosError(status)
}

/// `Ok` for a success, else the status itself.
pub fn success(status: NtStatus) -> N<()> {
    if status.is_success() { Ok(()) } else { Err(status) }
}

/// `Ok` for a success, else its error.
pub fn check(status: NtStatus) -> R<()> {
    success(status).map_err(of_status)
}

/// The value, or `otherwise` with the error set.
pub fn or<T>(r: R<T>, otherwise: T) -> T {
    r.unwrap_or_else(|e| {
        set_last(e);
        otherwise
    })
}

/// The `BOOL` of a result.
pub fn boolean(r: R<()>) -> u32 {
    or(r.map(|()| 1), 0)
}

/// A count, or 0.
pub fn or_zero(r: R<u32>) -> u32 {
    or(r, 0)
}

/// A handle, or NULL.
pub fn or_null(r: R<Handle>) -> Handle {
    or(r, Handle::NULL)
}

/// A file, or `INVALID_HANDLE_VALUE`.
pub fn or_invalid(r: R<FileHandle>) -> FileHandle {
    or(r, FileHandle::INVALID)
}

/// `p`, or `ERROR_INVALID_PARAMETER` for NULL.
pub fn given<T>(p: GuestPtr<T>) -> R<GuestPtr<T>> {
    if p.is_null() { Err(Win32::INVALID_PARAMETER) } else { Ok(p) }
}
