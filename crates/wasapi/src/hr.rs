//! The HRESULTs of the device and client halves (winerror.h, audioclient.h
//! and mmdeviceapi.h values).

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
/// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`: ActivateAudioInterfaceAsync's
/// result for a path that names no device (native runs r1 and r2
/// `async-bogus`, `async-render-default-nobraces`, D507).
pub const E_FILE_NOT_FOUND: u32 = 0x8007_0002;
pub const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
pub const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;
pub const STG_E_ACCESSDENIED: u32 = 0x8003_0005;
/// ActivateAudioInterfaceAsync's answer when its PROPVARIANT cannot be
/// copied (native run r3, D512).
pub const STG_E_INVALIDPARAMETER: u32 = 0x8003_0057;
/// GetActivateResult before the operation completed (D493 item 4).
pub const E_ILLEGAL_METHOD_CALL: u32 = 0x8000_000E;
/// A second `IAudioClient::SetEventHandle` (native run r4
/// `render-seteventhandle-again`, D517).
pub const E_UNEXPECTED: u32 = 0x8000_FFFF;
/// `HRESULT_FROM_WIN32(RPC_X_NULL_REF_POINTER)`: a session object's method
/// given a NULL value pointer (native run r4's `m9_wasapi_session`, D517).
pub const RPC_X_NULL_REF_POINTER: u32 = 0x8007_06F4;

/// `AUDCLNT_ERR(n)`: severity error, `FACILITY_AUDCLNT` (0x889).
const fn audclnt(n: u32) -> u32 {
    0x8889_0000 | n
}
pub const AUDCLNT_E_NOT_INITIALIZED: u32 = audclnt(0x1);
pub const AUDCLNT_E_ALREADY_INITIALIZED: u32 = audclnt(0x2);
pub const AUDCLNT_E_WRONG_ENDPOINT_TYPE: u32 = audclnt(0x3);
pub const AUDCLNT_E_DEVICE_INVALIDATED: u32 = audclnt(0x4);
pub const AUDCLNT_E_NOT_STOPPED: u32 = audclnt(0x5);
pub const AUDCLNT_E_BUFFER_TOO_LARGE: u32 = audclnt(0x6);
pub const AUDCLNT_E_OUT_OF_ORDER: u32 = audclnt(0x7);
pub const AUDCLNT_E_UNSUPPORTED_FORMAT: u32 = audclnt(0x8);
pub const AUDCLNT_E_INVALID_SIZE: u32 = audclnt(0x9);
pub const AUDCLNT_E_BUFFER_OPERATION_PENDING: u32 = audclnt(0xB);
pub const AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED: u32 = audclnt(0xE);
pub const AUDCLNT_E_EVENTHANDLE_NOT_EXPECTED: u32 = audclnt(0x11);
pub const AUDCLNT_E_EVENTHANDLE_NOT_SET: u32 = audclnt(0x14);
pub const AUDCLNT_E_BUFFER_SIZE_ERROR: u32 = audclnt(0x16);
pub const AUDCLNT_E_INVALID_DEVICE_PERIOD: u32 = audclnt(0x20);
/// Initialize with a stream flag Windows does not know (native run r4
/// `init-mix-badflag`, D517).
pub const AUDCLNT_E_INVALID_STREAM_FLAG: u32 = audclnt(0x21);
pub const AUDCLNT_E_ENDPOINT_OFFLOAD_NOT_CAPABLE: u32 = audclnt(0x22);

/// `AUDCLNT_SUCCESS(n)`: severity success, `FACILITY_AUDCLNT`.
const fn audclnt_success(n: u32) -> u32 {
    0x0889_0000 | n
}
/// IAudioCaptureClient::GetBuffer with no packet ready (D488 item 4).
pub const AUDCLNT_S_BUFFER_EMPTY: u32 = audclnt_success(0x1);
/// IAudioClock2::GetDevicePosition's stalled answer; native run r4 never
/// gave it before Start (D517), so minwine never answers it.
pub const AUDCLNT_S_POSITION_STALLED: u32 = audclnt_success(0x3);

pub const fn failed(h: u32) -> bool {
    h & 0x8000_0000 != 0
}
