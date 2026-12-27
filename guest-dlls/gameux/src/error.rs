//! What a call answers: an `HRESULT` to the program, a system error code from
//! the registry.

/// An `HRESULT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
#[must_use]
pub struct HResult(u32);

impl HResult {
    pub const S_OK: HResult = HResult(0);
    pub const S_FALSE: HResult = HResult(1);
    pub const E_NOINTERFACE: HResult = HResult(0x8000_4002);
    pub const E_POINTER: HResult = HResult(0x8000_4003);
    pub const E_FAIL: HResult = HResult(0x8000_4005);
    pub const E_OUTOFMEMORY: HResult = HResult(0x8007_000E);
    pub const E_INVALIDARG: HResult = HResult(0x8007_0057);
    pub const CLASS_E_NOAGGREGATION: HResult = HResult(0x8004_0110);
    pub const CLASS_E_CLASSNOTAVAILABLE: HResult = HResult(0x8004_0111);
}

/// `S_OK`, or the error.
impl From<Result<(), HResult>> for HResult {
    fn from(r: Result<(), HResult>) -> HResult {
        r.err().unwrap_or(HResult::S_OK)
    }
}

/// A system error code (winerror.h): `LSTATUS` of the registry's functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
#[must_use]
pub struct Win32(u32);

impl Win32 {
    pub const SUCCESS: Win32 = Win32(0);
    pub const MORE_DATA: Win32 = Win32(234);

    /// The calling thread's last error.
    pub fn last() -> Win32 {
        Win32(guest_common::ptr::last_error())
    }

    pub fn ok(self) -> Result<(), Win32> {
        if self == Win32::SUCCESS { Ok(()) } else { Err(self) }
    }
}

/// `HRESULT_FROM_WIN32` of an error; `E_FAIL` for a failure without one.
impl From<Win32> for HResult {
    fn from(e: Win32) -> HResult {
        if e == Win32::SUCCESS { HResult::E_FAIL } else { HResult(0x8007_0000 | (e.0 & 0xFFFF)) }
    }
}
