//! The Audio Compression Manager's logic (D1189): the error codes and flags
//! of `msacm.h`, the PCM converter msacm32.dll has built in, and what the
//! functions answer without any other codec.
//!
//! Windows' msacm32.dll converts between PCM formats itself and asks an
//! installed driver for everything else. minwine has no ACM driver, so a
//! format that is not PCM is `ACMERR_NOTPOSSIBLE`, the documented answer, or
//! `MMSYSERR_NODRIVER` where a driver is what is asked for.

#![no_std]

pub mod pcm;

pub const MMSYSERR_NOERROR: u32 = 0;
pub const MMSYSERR_INVALHANDLE: u32 = 5;
pub const MMSYSERR_NODRIVER: u32 = 6;
pub const MMSYSERR_NOMEM: u32 = 7;
pub const MMSYSERR_INVALFLAG: u32 = 10;
pub const MMSYSERR_INVALPARAM: u32 = 11;
pub const ACMERR_NOTPOSSIBLE: u32 = 512;
pub const ACMERR_UNPREPARED: u32 = 514;

/// `ACMSTREAMHEADER_STATUSF_DONE`.
pub const STATUS_DONE: u32 = 0x1_0000;
/// `ACMSTREAMHEADER_STATUSF_PREPARED`.
pub const STATUS_PREPARED: u32 = 0x2_0000;

pub const STREAMOPEN_QUERY: u32 = 1;
pub const STREAMOPEN_ASYNC: u32 = 2;
pub const STREAMOPEN_NONREALTIME: u32 = 4;
/// `CALLBACK_TYPEMASK`.
pub const CALLBACK_TYPEMASK: u32 = 0x7_0000;

/// `ACM_STREAMSIZEF_DESTINATION`: from a destination size.
pub const STREAMSIZE_DESTINATION: u32 = 1;

pub const CONVERT_BLOCKALIGN: u32 = 0x4;
pub const CONVERT_START: u32 = 0x10;
pub const CONVERT_END: u32 = 0x20;

pub const SUGGEST_FORMATTAG: u32 = 0x1_0000;
pub const SUGGEST_CHANNELS: u32 = 0x2_0000;
pub const SUGGEST_RATE: u32 = 0x4_0000;
pub const SUGGEST_BITS: u32 = 0x8_0000;
const SUGGEST_ALL: u32 = SUGGEST_FORMATTAG | SUGGEST_CHANNELS | SUGGEST_RATE | SUGGEST_BITS;

use pcm::Pcm;

/// `acmFormatSuggest`'s destination for the source `src`: the members
/// `flags` pins, taken from `wanted`, and the source's own for the rest
/// (inferred; the page only says the ACM "suggests" one). A source no driver
/// takes is `MMSYSERR_NODRIVER`.
pub fn suggest(src: Option<Pcm>, wanted: &nt_types::abi::WaveFormatEx, flags: u32) -> Result<Pcm, u32> {
    if flags & !SUGGEST_ALL != 0 {
        return Err(MMSYSERR_INVALFLAG);
    }
    let src = src.ok_or(MMSYSERR_NODRIVER)?;
    if flags & SUGGEST_FORMATTAG != 0 && wanted.format_tag != pcm::WAVE_FORMAT_PCM {
        return Err(ACMERR_NOTPOSSIBLE);
    }
    let pick = |flag, theirs: u32, ours: u32| if flags & flag != 0 { theirs } else { ours };
    Pcm::new(
        pick(SUGGEST_CHANNELS, wanted.channels.into(), src.channels),
        pick(SUGGEST_RATE, wanted.samples_per_sec, src.rate),
        pick(SUGGEST_BITS, wanted.bits_per_sample.into(), src.bits),
    )
    .ok_or(ACMERR_NOTPOSSIBLE)
}

/// `acmStreamOpen`'s flags: an unknown one is `MMSYSERR_INVALFLAG`; the
/// converter works in the call, so it takes no `ACM_STREAMOPENF_ASYNC`
/// (inferred: `ACMERR_NOTPOSSIBLE`).
pub fn open_flags(flags: u32) -> Result<(), u32> {
    if flags & !(STREAMOPEN_QUERY | STREAMOPEN_ASYNC | STREAMOPEN_NONREALTIME | CALLBACK_TYPEMASK) != 0 {
        return Err(MMSYSERR_INVALFLAG);
    }
    if flags & STREAMOPEN_ASYNC != 0 { Err(ACMERR_NOTPOSSIBLE) } else { Ok(()) }
}

#[cfg(test)]
mod tests;
