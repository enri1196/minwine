//! The HRESULTs of the device half (winerror.h, audioclient.h and
//! mmdeviceapi.h values).

pub const S_OK: u32 = 0;
pub const S_FALSE: u32 = 1;
pub const E_NOTIMPL: u32 = 0x8000_4001;
pub const E_NOINTERFACE: u32 = 0x8000_4002;
pub const E_POINTER: u32 = 0x8000_4003;
pub const E_FAIL: u32 = 0x8000_4005;
pub const E_ACCESSDENIED: u32 = 0x8007_0005;
pub const E_OUTOFMEMORY: u32 = 0x8007_000E;
pub const E_INVALIDARG: u32 = 0x8007_0057;
/// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)` (`<mmdeviceapi.h>`).
pub const E_NOTFOUND: u32 = 0x8007_0490;
pub const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
pub const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;
pub const STG_E_ACCESSDENIED: u32 = 0x8003_0005;

/// `AUDCLNT_ERR(n)`: severity error, `FACILITY_AUDCLNT` (0x889).
const fn audclnt(n: u32) -> u32 {
    0x8889_0000 | n
}
pub const AUDCLNT_E_NOT_INITIALIZED: u32 = audclnt(0x1);
pub const AUDCLNT_E_WRONG_ENDPOINT_TYPE: u32 = audclnt(0x3);
pub const AUDCLNT_E_DEVICE_INVALIDATED: u32 = audclnt(0x4);
pub const AUDCLNT_E_NOT_STOPPED: u32 = audclnt(0x5);
pub const AUDCLNT_E_BUFFER_TOO_LARGE: u32 = audclnt(0x6);
pub const AUDCLNT_E_UNSUPPORTED_FORMAT: u32 = audclnt(0x8);

pub const fn failed(h: u32) -> bool {
    h & 0x8000_0000 != 0
}
