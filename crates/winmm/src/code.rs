//! The `MMRESULT` values winmm returns (`mmsyscom.h`, `mmeapi.h`,
//! `timeapi.h`).

/// `MMSYSERR_NOERROR`.
pub const MMSYSERR_NOERROR: u32 = 0;
/// `MMSYSERR_ERROR`: "General error code" (`timeGetDevCaps`).
pub const MMSYSERR_ERROR: u32 = 1;
/// `MMSYSERR_BADDEVICEID`: an ID that names no device (D510 item 1).
pub const MMSYSERR_BADDEVICEID: u32 = 2;
/// `MMSYSERR_INVALHANDLE`: not a handle of the call's kind (D510 item 1).
pub const MMSYSERR_INVALHANDLE: u32 = 5;
/// `MMSYSERR_NODRIVER`: a stream whose fixed device went (D513 item 9).
pub const MMSYSERR_NODRIVER: u32 = 6;
/// `MMSYSERR_NOMEM`.
pub const MMSYSERR_NOMEM: u32 = 7;
/// `MMSYSERR_NOTSUPPORTED`: pitch, and `waveOutMessage`'s other messages
/// (D513 items 6 and 8).
pub const MMSYSERR_NOTSUPPORTED: u32 = 8;
/// `MMSYSERR_BADERRNUM`: a code with no text (D510 item 1).
pub const MMSYSERR_BADERRNUM: u32 = 9;
/// `MMSYSERR_INVALFLAG`: the communications flag with a numbered device
/// (D513 item 5).
pub const MMSYSERR_INVALFLAG: u32 = 10;
/// `MMSYSERR_INVALPARAM`: a NULL pointer, a bad header or argument.
pub const MMSYSERR_INVALPARAM: u32 = 11;
/// `WAVERR_BASE`.
pub const WAVERR_BASE: u32 = 32;
/// `WAVERR_BADFORMAT`: a format the open refuses (D513 item 4).
pub const WAVERR_BADFORMAT: u32 = WAVERR_BASE;
/// `WAVERR_STILLPLAYING`: a queued header, or a close with one (D514).
pub const WAVERR_STILLPLAYING: u32 = WAVERR_BASE + 1;
/// `WAVERR_UNPREPARED`: a wave header that is not prepared.
pub const WAVERR_UNPREPARED: u32 = WAVERR_BASE + 2;
/// `MIDIERR_BASE`.
pub const MIDIERR_BASE: u32 = 64;
/// `MIDIERR_UNPREPARED`: a MIDI header that is not prepared.
pub const MIDIERR_UNPREPARED: u32 = MIDIERR_BASE;
/// `TIMERR_BASE`.
pub const TIMERR_BASE: u32 = 96;
/// `TIMERR_NOERROR`.
pub const TIMERR_NOERROR: u32 = 0;
/// `TIMERR_NOCANDO`: also `timeKillEvent`'s answer for an ID that is not
/// an event (D509 item 5).
pub const TIMERR_NOCANDO: u32 = TIMERR_BASE + 1;
/// `TIMERR_STRUCT`: a time structure's size or a NULL one (D509 item 2).
pub const TIMERR_STRUCT: u32 = TIMERR_BASE + 33;
