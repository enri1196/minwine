//! What a function answers when it does not do what it was asked.

use crate::ptr;

/// The last error a `Setup*` function leaves (winerror.h, setupapi.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    FileNotFound = 2,
    InvalidHandle = 6,
    NotEnoughMemory = 8,
    InvalidData = 13,
    InvalidParameter = 87,
    InsufficientBuffer = 122,
    NoMoreItems = 259,
    InvalidFlags = 1004,
    NotFound = 1168,
    InvalidUserBuffer = 1784,
    KeyDoesNotExist = 0xE000_0204,
    InvalidMachineName = 0xE000_0220,
}

/// The `BOOL` of a function; the error, if there is one, becomes the last one.
pub fn bool_of(result: Result<(), Error>) -> u32 {
    or(result.map(|()| 1), 0)
}

/// What a function found, or `none` and the last error.
pub fn or<T>(result: Result<T, Error>, none: T) -> T {
    result.unwrap_or_else(|e| {
        ptr::set_last_error(e as u32);
        none
    })
}

/// The `CONFIGRET` of a `CM_*` function (cfgmgr32.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ConfigRet {
    Success = 0x00,
    OutOfMemory = 0x02,
    InvalidPointer = 0x03,
    InvalidFlag = 0x04,
    InvalidDevnode = 0x05,
    NoSuchDevnode = 0x0D,
    BufferSmall = 0x1A,
    InvalidDeviceId = 0x1E,
}

impl From<Result<(), ConfigRet>> for ConfigRet {
    fn from(result: Result<(), ConfigRet>) -> ConfigRet {
        result.err().unwrap_or(ConfigRet::Success)
    }
}

/// Listing the devices fails without memory only.
impl From<Error> for ConfigRet {
    fn from(_: Error) -> ConfigRet {
        ConfigRet::OutOfMemory
    }
}
