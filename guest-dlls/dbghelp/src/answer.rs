//! How dbghelp's functions fail: FALSE, 0 or NULL, and a last error.

use crate::ptr::set_last_error;

/// The Win32 errors that dbghelp's functions leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    InvalidHandle = 6,
    WriteFault = 29,
    NotSupported = 50,
    InvalidParameter = 87,
    ModNotFound = 126,
    InvalidAddress = 487,
}

impl Error {
    /// Make it the last error.
    pub fn leave(self) {
        set_last_error(self as u32);
    }
}

/// A `BOOL`: TRUE, or FALSE with the last error.
pub fn bool_of(done: Result<(), Error>) -> u32 {
    done.map_err(Error::leave).is_ok().into()
}
