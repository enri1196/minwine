//! What a function answers when it does not do what it was asked.

use guest_common::win32::Win32;

use crate::ptr;

/// The last error a `Setup*` function leaves (winerror.h, setupapi.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    FileNotFound,
    InvalidHandle,
    NotEnoughMemory,
    InvalidData,
    InvalidParameter,
    /// `ERROR_CALL_NOT_IMPLEMENTED`: a part of the function's that is not here.
    NotImplemented,
    InsufficientBuffer,
    NoMoreItems,
    /// `ERROR_CANCELLED`: the program's callback ended it.
    Cancelled,
    InvalidFlags,
    NotFound,
    InvalidUserBuffer,
    ExpectedSectionName,
    BadSectionNameLine,
    SectionNameTooLong,
    WrongInfStyle,
    SectionNotFound,
    LineNotFound,
    ClassMismatch,
    KeyDoesNotExist,
    InvalidMachineName,
    /// What another function left, or a callback answered.
    Other(Win32),
}

impl Error {
    pub fn code(self) -> u32 {
        match self {
            Error::FileNotFound => 2,
            Error::InvalidHandle => 6,
            Error::NotEnoughMemory => 8,
            Error::InvalidData => 13,
            Error::InvalidParameter => 87,
            Error::NotImplemented => 120,
            Error::InsufficientBuffer => 122,
            Error::NoMoreItems => 259,
            Error::Cancelled => 1223,
            Error::InvalidFlags => 1004,
            Error::NotFound => 1168,
            Error::InvalidUserBuffer => 1784,
            Error::ExpectedSectionName => 0xE000_0000,
            Error::BadSectionNameLine => 0xE000_0001,
            Error::SectionNameTooLong => 0xE000_0002,
            Error::WrongInfStyle => 0xE000_0100,
            Error::SectionNotFound => 0xE000_0101,
            Error::LineNotFound => 0xE000_0102,
            Error::ClassMismatch => 0xE000_0201,
            Error::KeyDoesNotExist => 0xE000_0204,
            Error::InvalidMachineName => 0xE000_0220,
            Error::Other(error) => error.0,
        }
    }

    /// The last error, which another function just left.
    pub fn last() -> Error {
        Error::Other(Win32(ptr::last_error()))
    }
}

impl From<inf::NoMemory> for Error {
    fn from(_: inf::NoMemory) -> Error {
        Error::NotEnoughMemory
    }
}

/// `Ok` for a function's `BOOL`, or the error it left.
pub fn done(answer: u32) -> Result<(), Error> {
    if answer != 0 { Ok(()) } else { Err(Error::last()) }
}

/// The `BOOL` of a function; the error, if there is one, becomes the last one.
pub fn bool_of(result: Result<(), Error>) -> u32 {
    or(result.map(|()| 1), 0)
}

/// What a function found, or `none` and the last error.
pub fn or<T>(result: Result<T, Error>, none: T) -> T {
    result.unwrap_or_else(|e| {
        ptr::set_last_error(e.code());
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
