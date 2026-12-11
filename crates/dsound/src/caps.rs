//! `IDirectSound8::GetCaps`' and `GetSpeakerConfig`'s answers.
//!
//! Since Vista every buffer is mixed in software above WASAPI, so no
//! hardware buffer, 3D voice or memory is reported. Inferred (no native
//! run of DirectSound is on file): the flags are the primary and secondary
//! mono, stereo, 8-bit and 16-bit bits with `DSCAPS_CONTINUOUSRATE`, not
//! `DSCAPS_EMULDRIVER` (Bink reads that bit; the mixer is not an emulation
//! of a missing driver) nor `DSCAPS_CERTIFIED`; the secondary rates are
//! `DSBFREQUENCY_MIN` to `DSBFREQUENCY_MAX`; one primary buffer; every
//! hardware count and the overheads 0.

use nt_types::abi::{DsCaps, Plain};

use crate::flags::*;

/// `GetCaps`' `DSCAPS`.
pub fn device() -> DsCaps {
    DsCaps {
        size: DsCaps::SIZE as u32,
        flags: DSCAPS_PRIMARYMONO
            | DSCAPS_PRIMARYSTEREO
            | DSCAPS_PRIMARY8BIT
            | DSCAPS_PRIMARY16BIT
            | DSCAPS_CONTINUOUSRATE
            | DSCAPS_SECONDARYMONO
            | DSCAPS_SECONDARYSTEREO
            | DSCAPS_SECONDARY8BIT
            | DSCAPS_SECONDARY16BIT,
        min_secondary_sample_rate: DSBFREQUENCY_MIN,
        max_secondary_sample_rate: DSBFREQUENCY_MAX,
        primary_buffers: 1,
        ..DsCaps::default()
    }
}

/// `GetSpeakerConfig`'s answer for an endpoint of `channels` channels
/// (inferred from the mix format; Windows reads the endpoint's speaker
/// setup): mono, stereo, quadraphonic, 5.1 with back speakers, 7.1 with
/// side speakers, otherwise stereo.
pub fn speaker_config(channels: u16) -> u32 {
    match channels {
        1 => DSSPEAKER_MONO,
        4 => DSSPEAKER_QUAD,
        6 => DSSPEAKER_5POINT1_BACK,
        8 => DSSPEAKER_7POINT1_SURROUND,
        _ => DSSPEAKER_STEREO,
    }
}
