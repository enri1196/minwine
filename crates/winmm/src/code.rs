//! The `MMRESULT` values of the time functions (`mmsyscom.h`,
//! `timeapi.h`).

/// `MMSYSERR_NOERROR`.
pub const MMSYSERR_NOERROR: u32 = 0;
/// `MMSYSERR_ERROR`: "General error code" (`timeGetDevCaps`).
pub const MMSYSERR_ERROR: u32 = 1;
/// `MMSYSERR_INVALPARAM`: `timeKillEvent` of an event that does not exist.
pub const MMSYSERR_INVALPARAM: u32 = 11;
/// `TIMERR_BASE`.
pub const TIMERR_BASE: u32 = 96;
/// `TIMERR_NOERROR`.
pub const TIMERR_NOERROR: u32 = 0;
/// `TIMERR_NOCANDO`.
pub const TIMERR_NOCANDO: u32 = TIMERR_BASE + 1;
/// `TIMERR_STRUCT`: a time structure's size (D505 item 6).
pub const TIMERR_STRUCT: u32 = TIMERR_BASE + 33;
