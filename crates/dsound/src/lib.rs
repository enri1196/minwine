//! DirectSound's pure logic (M11, D818), for `guest-dlls/dsound`: our
//! dsound.dll, which mixes the program's sound buffers on one thread per
//! device object into a shared-mode render stream of our mmdevapi.dll, as
//! Windows' DirectSound sits on WASAPI since Vista.
//!
//! `no_std`, no allocator, no `unsafe`, and no dependency but `nt-types`
//! (`DSBUFFERDESC`, `DSCAPS`, `DSBCAPS`, the vtables and `WAVEFORMATEX` are
//! `nt_types::abi`'s, D688 rule 5). The pieces:
//!
//! - [`hr`], [`flags`] and [`guid`]: `dsound.h`'s HRESULTs, flags, limits
//!   and identifiers;
//! - [`format`]: the wave formats a buffer may have, and their samples;
//! - [`desc`]: `CreateSoundBuffer`'s checks of a buffer description;
//! - [`cursor`]: `Lock`'s regions and the play and write cursors;
//! - [`gain`]: volume and pan in hundredths of a decibel, and the range
//!   checks of volume, pan and frequency;
//! - [`mix`]: a playing buffer's position, the source frames a pass reads,
//!   the channel matrix, and the resampling mixer;
//! - [`caps`]: `GetCaps`' and `GetSpeakerConfig`'s answers.
//!
//! Each rule says where it comes from: Microsoft's DirectSound
//! documentation, what Bink (`bink2w64.dll`, a target program 2018) is seen to
//! call, or minwine's inference, labelled "inferred" (no native run of
//! DirectSound is on file yet).

#![no_std]

pub mod caps;
pub mod cursor;
pub mod desc;
pub mod flags;
pub mod format;
pub mod gain;
pub mod guid;
pub mod hr;
pub mod mix;

#[cfg(test)]
mod tests;
