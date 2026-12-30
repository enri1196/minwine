//! `FDIERROR`: why an operation failed.

use cab::CabError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    CabinetNotFound = 1,
    NotACabinet = 2,
    UnknownCabinetVersion = 3,
    CorruptCabinet = 4,
    AllocFail = 5,
    BadComprType = 6,
    TargetFile = 8,
    /// `FDIERROR_WRONG_CABINET`, for a cabinet of a set, whose others are not
    /// asked for: Windows would go on.
    Spanned = 10,
    UserAbort = 11,
}

pub type R<T> = Result<T, Error>;

impl From<CabError> for Error {
    fn from(e: CabError) -> Error {
        match e {
            CabError::NotCabinet => Error::NotACabinet,
            CabError::Version(..) => Error::UnknownCabinetVersion,
            CabError::Truncated | CabError::Corrupt(_) => Error::CorruptCabinet,
            CabError::Unsupported(_) => Error::BadComprType,
            CabError::Spanned => Error::Spanned,
            CabError::NoMemory => Error::AllocFail,
        }
    }
}
