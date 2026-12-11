//! The HRESULTs DirectSound answers (`dsound.h`): `MAKE_DSHRESULT(code)`
//! is `0x8878_0000 | code`, and several are the generic COM codes.

pub const DS_OK: u32 = 0;
/// `S_FALSE`.
pub const S_FALSE: u32 = 1;
pub const DSERR_ALLOCATED: u32 = 0x8878_000A;
pub const DSERR_CONTROLUNAVAIL: u32 = 0x8878_001E;
/// `E_INVALIDARG`.
pub const DSERR_INVALIDPARAM: u32 = 0x8007_0057;
pub const DSERR_INVALIDCALL: u32 = 0x8878_0032;
/// `E_FAIL`.
pub const DSERR_GENERIC: u32 = 0x8000_4005;
pub const DSERR_PRIOLEVELNEEDED: u32 = 0x8878_0046;
/// `E_OUTOFMEMORY`.
pub const DSERR_OUTOFMEMORY: u32 = 0x8007_000E;
pub const DSERR_BADFORMAT: u32 = 0x8878_0064;
/// `E_NOTIMPL`.
pub const DSERR_UNSUPPORTED: u32 = 0x8000_4001;
pub const DSERR_NODRIVER: u32 = 0x8878_0078;
pub const DSERR_ALREADYINITIALIZED: u32 = 0x8878_0082;
/// `CLASS_E_NOAGGREGATION`.
pub const DSERR_NOAGGREGATION: u32 = 0x8004_0110;
/// Bink compares `Lock`'s and `Play`'s answers with it, then calls
/// `Restore` (`bink2w64.dll`).
pub const DSERR_BUFFERLOST: u32 = 0x8878_0096;
pub const DSERR_OTHERAPPHASPRIO: u32 = 0x8878_00A0;
pub const DSERR_UNINITIALIZED: u32 = 0x8878_00AA;
/// `E_NOINTERFACE`.
pub const DSERR_NOINTERFACE: u32 = 0x8000_4002;
pub const DSERR_BUFFERTOOSMALL: u32 = 0x8878_00B4;
pub const DSERR_DS8_REQUIRED: u32 = 0x8878_00BE;
pub const DSERR_FXUNAVAILABLE: u32 = 0x8878_00DC;
pub const DSERR_OBJECTNOTFOUND: u32 = 0x8878_1161;

/// Is `h` a failure?
pub const fn failed(h: u32) -> bool {
    h & 0x8000_0000 != 0
}
