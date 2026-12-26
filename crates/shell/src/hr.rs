//! The HRESULTs these functions return (winerror.h and strsafe.h values).

pub const S_OK: u32 = 0;
pub const S_FALSE: u32 = 1;
pub const E_FAIL: u32 = 0x8000_4005;
pub const E_NOTIMPL: u32 = 0x8000_4001;
pub const E_UNEXPECTED: u32 = 0x8000_FFFF;
pub const E_OUTOFMEMORY: u32 = 0x8007_000E;
pub const E_INVALIDARG: u32 = 0x8007_0057;
pub const E_POINTER: u32 = 0x8000_4003;
/// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`.
pub const FILE_NOT_FOUND: u32 = 0x8007_0002;
/// `HRESULT_FROM_WIN32(ERROR_PATH_NOT_FOUND)`.
pub const PATH_NOT_FOUND: u32 = 0x8007_0003;
/// `HRESULT_FROM_WIN32(ERROR_INVALID_HANDLE)`.
pub const INVALID_HANDLE: u32 = 0x8007_0006;
/// `HRESULT_FROM_WIN32(ERROR_FILE_EXISTS)`.
pub const FILE_EXISTS: u32 = 0x8007_0050;
/// `HRESULT_FROM_WIN32(ERROR_BAD_PATHNAME)`.
pub const BAD_PATHNAME: u32 = 0x8007_00A1;
/// `HRESULT_FROM_WIN32(ERROR_FILENAME_EXCED_RANGE)`.
pub const FILENAME_EXCED_RANGE: u32 = 0x8007_00CE;
/// `STRSAFE_E_INSUFFICIENT_BUFFER`.
pub const INSUFFICIENT_BUFFER: u32 = 0x8007_007A;

/// `HRESULT_FROM_WIN32(e)`.
pub fn from_win32(e: u32) -> u32 {
    if e == 0 { S_OK } else { 0x8007_0000 | (e & 0xFFFF) }
}

pub fn failed(h: u32) -> bool {
    h & 0x8000_0000 != 0
}
