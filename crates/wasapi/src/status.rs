//! The HRESULT of each operation 114 status (D482, amending D475's third
//! column). Only codes a Microsoft reference page documents for the
//! condition are mapped; the others are `None` (pending) and the DLL
//! answers them with `E_FAIL` and a log line.

use crate::hr;

pub const STATUS_SUCCESS: u32 = 0;
pub const STATUS_INVALID_HANDLE: u32 = 0xC000_0008;
pub const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;
pub const STATUS_NO_SUCH_DEVICE: u32 = 0xC000_000E;
pub const STATUS_INVALID_DEVICE_REQUEST: u32 = 0xC000_0010;
pub const STATUS_NO_MEMORY: u32 = 0xC000_0017;
pub const STATUS_BUFFER_TOO_SMALL: u32 = 0xC000_0023;
pub const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
pub const STATUS_INSUFFICIENT_RESOURCES: u32 = 0xC000_009A;
pub const STATUS_DEVICE_NOT_CONNECTED: u32 = 0xC000_009D;
pub const STATUS_NOT_SUPPORTED: u32 = 0xC000_00BB;
pub const STATUS_INVALID_DEVICE_STATE: u32 = 0xC000_0184;
pub const STATUS_IO_DEVICE_ERROR: u32 = 0xC000_0185;
pub const STATUS_INVALID_BUFFER_SIZE: u32 = 0xC000_0206;
pub const STATUS_DEVICE_REMOVED: u32 = 0xC000_02B6;

/// The HRESULT for `status`: `S_OK` for success, the documented code for a
/// refusal D482 maps, `None` for a pending one.
pub fn hresult(status: u32) -> Option<u32> {
    Some(match status {
        STATUS_SUCCESS => hr::S_OK,
        STATUS_DEVICE_REMOVED => hr::AUDCLNT_E_DEVICE_INVALIDATED,
        STATUS_INVALID_DEVICE_STATE => hr::AUDCLNT_E_NOT_STOPPED,
        STATUS_INVALID_DEVICE_REQUEST => hr::AUDCLNT_E_WRONG_ENDPOINT_TYPE,
        STATUS_NOT_SUPPORTED => hr::AUDCLNT_E_UNSUPPORTED_FORMAT,
        STATUS_BUFFER_TOO_SMALL => hr::AUDCLNT_E_BUFFER_TOO_LARGE,
        STATUS_NO_SUCH_DEVICE => hr::E_NOTFOUND,
        STATUS_INVALID_PARAMETER => hr::E_INVALIDARG,
        STATUS_NO_MEMORY | STATUS_INSUFFICIENT_RESOURCES => hr::E_OUTOFMEMORY,
        // Pending (D482): STATUS_INVALID_HANDLE, STATUS_INVALID_BUFFER_SIZE,
        // STATUS_IO_DEVICE_ERROR, STATUS_DEVICE_NOT_CONNECTED,
        // STATUS_ACCESS_VIOLATION, and anything operation 114 does not give.
        _ => return None,
    })
}
