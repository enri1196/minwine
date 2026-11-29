//! The HRESULTs XAudio2 answers ("XAudio2 Error Codes", `winerror.h`).

pub const S_OK: u32 = 0;
pub const E_NOTIMPL: u32 = 0x8000_4001;
pub const E_NOINTERFACE: u32 = 0x8000_4002;
pub const E_POINTER: u32 = 0x8000_4003;
pub const E_FAIL: u32 = 0x8000_4005;
pub const E_OUTOFMEMORY: u32 = 0x8007_000E;
pub const E_INVALIDARG: u32 = 0x8007_0057;
/// `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`: an unknown endpoint ID (D554
/// item 5, `master-bogus-id`).
pub const E_NOT_FOUND: u32 = 0x8007_0490;

/// `CO_E_NOTINITIALIZED`: CreateMasteringVoice on a thread without COM
/// (native run r2, D557).
pub const CO_E_NOTINITIALIZED: u32 = 0x8004_01F0;

/// `XAUDIO2_E_INVALID_CALL`: almost every refusal (D554).
pub const XAUDIO2_E_INVALID_CALL: u32 = 0x8896_0001;
pub const XAUDIO2_E_XMA_DECODER_ERROR: u32 = 0x8896_0002;
pub const XAUDIO2_E_XAPO_CREATION_FAILED: u32 = 0x8896_0003;
pub const XAUDIO2_E_DEVICE_INVALIDATED: u32 = 0x8896_0004;

/// Is `h` a failure?
pub const fn failed(h: u32) -> bool {
    h & 0x8000_0000 != 0
}
