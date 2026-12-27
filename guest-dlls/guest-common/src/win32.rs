//! [`Win32`]: a Windows error code (`WinError.h`) as a type of its own
//! (D1421): what the last error holds and what the functions that answer an
//! `LSTATUS` return. A count, a flag or an NTSTATUS does not pass for one.

/// A Win32 error code, [`SUCCESS`](Win32::SUCCESS) included. As the answer of
/// a function inside a DLL it is the `Err` of a `Result`, never a success.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Win32(pub u32);

impl Win32 {
    pub const SUCCESS: Win32 = Win32(0);
    pub const FILE_NOT_FOUND: Win32 = Win32(2);
    pub const PATH_NOT_FOUND: Win32 = Win32(3);
    pub const ACCESS_DENIED: Win32 = Win32(5);
    pub const INVALID_HANDLE: Win32 = Win32(6);
    pub const NOT_ENOUGH_MEMORY: Win32 = Win32(8);
    pub const INVALID_DATA: Win32 = Win32(13);
    pub const NOT_SUPPORTED: Win32 = Win32(50);
    pub const INVALID_PARAMETER: Win32 = Win32(87);
    pub const CALL_NOT_IMPLEMENTED: Win32 = Win32(120);
    pub const INSUFFICIENT_BUFFER: Win32 = Win32(122);
    pub const INVALID_NAME: Win32 = Win32(123);
    pub const ALREADY_EXISTS: Win32 = Win32(183);
    pub const MORE_DATA: Win32 = Win32(234);
    pub const NO_MORE_ITEMS: Win32 = Win32(259);
    pub const NOT_FOUND: Win32 = Win32(1168);

    pub const fn is_success(self) -> bool {
        self.0 == 0
    }

    /// The answer of a function that returns its error, as a `Result`.
    pub const fn ok(self) -> Result<(), Win32> {
        if self.is_success() { Ok(()) } else { Err(self) }
    }
}

impl core::fmt::Debug for Win32 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Win32({})", self.0)
    }
}

/// The `LSTATUS` of a result.
impl From<Result<(), Win32>> for Win32 {
    fn from(r: Result<(), Win32>) -> Win32 {
        r.err().unwrap_or(Win32::SUCCESS)
    }
}
