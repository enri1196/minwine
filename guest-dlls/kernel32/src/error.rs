//! What kernel32's functions fail with (D1443): a [`Win32`] error that the
//! export makes the last one, once, as it returns.

use nt_types::NtStatus;

pub use crate::win32::Win32;

use crate::handle::{FileHandle, Handle};
use crate::imports;
use crate::ptr::GuestPtr;

/// The errors of `winerror.h` that guest-common has no name for.
pub const INVALID_FUNCTION: Win32 = Win32(1);
pub const NO_MORE_FILES: Win32 = Win32(18);
pub const BAD_LENGTH: Win32 = Win32(24);
pub const SEEK: Win32 = Win32(25);
pub const DIR_NOT_ROOT: Win32 = Win32(144);
pub const DIR_NOT_EMPTY: Win32 = Win32(145);
pub const FILENAME_EXCED_RANGE: Win32 = Win32(206);
pub const SHORT_NAMES_NOT_ENABLED_ON_VOLUME: Win32 = Win32(305);
pub const INVALID_FLAGS: Win32 = Win32(1004);

/// A value, or the error.
pub type R<T> = Result<T, Win32>;

/// The error that a function of kernelbase or ntdll has just set.
pub fn last() -> Win32 {
    imports::GetLastError()
}

/// The answer of a function that says with a `BOOL` whether it worked.
pub fn done(answer: u32) -> R<()> {
    if answer != 0 { Ok(()) } else { Err(last()) }
}

/// `Ok` for a success status, else its error.
pub fn check(status: NtStatus) -> R<()> {
    if status.is_success() { Ok(()) } else { Err(imports::RtlNtStatusToDosError(status)) }
}

/// The value, or `otherwise` with the error set.
pub fn or<T>(r: R<T>, otherwise: T) -> T {
    r.unwrap_or_else(|e| {
        imports::SetLastError(e);
        otherwise
    })
}

/// The `BOOL` of a result.
pub fn boolean(r: R<()>) -> u32 {
    or(r.map(|()| 1), 0)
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
