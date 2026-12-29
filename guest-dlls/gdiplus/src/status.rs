//! [`Status`], what every GDI+ function answers.

/// GDI+'s `Status` (Learn), of the values that minwine gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Status {
    Ok = 0,
    GenericError = 1,
    InvalidParameter = 2,
    OutOfMemory = 3,
    ObjectBusy = 4,
    InsufficientBuffer = 5,
    NotImplemented = 6,
    Win32Error = 7,
    WrongState = 8,
    FileNotFound = 10,
    UnknownImageFormat = 13,
    FontFamilyNotFound = 14,
    UnsupportedGdiplusVersion = 17,
    GdiplusNotInitialized = 18,
    PropertyNotFound = 19,
}

impl Status {
    /// Run an export's body, in which `?` ends the call with a status.
    pub fn of(body: impl FnOnce() -> Result<(), Status>) -> Status {
        match body() {
            Ok(()) => Status::Ok,
            Err(status) => status,
        }
    }

    /// The host's Win32 error as a status (D744: a refused layout
    /// `NotImplemented`, a bad argument or guest buffer `InvalidParameter`,
    /// the rest `GenericError`).
    pub fn from_win32(error: u32) -> Status {
        match error {
            120 => Status::NotImplemented,
            87 | 998 => Status::InvalidParameter,
            8 | 14 => Status::OutOfMemory,
            _ => Status::GenericError,
        }
    }
}
