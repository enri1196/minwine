//! [`HResult`], what most of uxtheme's functions answer.

use crate::ptr;

/// An `HRESULT`, of the values that uxtheme gives (D437).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum HResult {
    Ok = 0,
    /// `E_POINTER`.
    Pointer = 0x8000_4003,
    /// `E_HANDLE`.
    Handle = 0x8007_0006,
    /// `E_INVALIDARG`.
    InvalidArgument = 0x8007_0057,
    /// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`: no class of the list matches.
    NotFound = 0x8007_0490,
    /// `HRESULT_FROM_WIN32(ERROR_INVALID_WINDOW_HANDLE)`.
    InvalidWindow = 0x8007_0578,
}

impl HResult {
    /// Make it the last error, for a function that does not answer it.
    pub fn set_last_error(self) {
        ptr::set_last_error(self as u32);
    }
}
