//! What FAudio's platform layer computes (as FAudio's SDL3 platform does,
//! D550 item 2): the frames of a pass and the format that it mixes into.

use nt_types::abi::{Guid as AbiGuid, WaveFormatEx, WaveFormatExtensible};

use crate::flags::XAUDIO2_1024_QUANTUM;
use crate::format::{EXTENSIBLE_CB, WAVE_FORMAT_EXTENSIBLE, WAVE_FORMAT_IEEE_FLOAT};
use crate::guid;

/// The frames of a pass at `rate`: `rate / 100`, or 21.33 ms with
/// `XAUDIO2_1024_QUANTUM` among the engine's `flags` (1024 at 48 kHz).
pub fn quantum(rate: u32, flags: u32) -> u32 {
    if flags & XAUDIO2_1024_QUANTUM != 0 { (f64::from(rate) / (1000.0 / (64.0 / 3.0))) as u32 } else { rate / 100 }
}

/// FAudio's channel mask of a speaker count, 0 for a count with no layout.
pub fn channel_mask(channels: u16) -> u32 {
    match channels {
        1 => 0x4,
        2 => 0x3,
        3 => 0xB,
        4 => 0x33,
        5 => 0x3B,
        6 => 0x3F,
        8 => 0x63F,
        _ => 0,
    }
}

/// The format FAudio mixes into: 32-bit float, interleaved.
pub fn float_format(channels: u16, rate: u32) -> WaveFormatExtensible {
    let block = channels.wrapping_mul(4);
    WaveFormatExtensible {
        format: WaveFormatEx {
            format_tag: WAVE_FORMAT_EXTENSIBLE,
            channels,
            samples_per_sec: rate,
            avg_bytes_per_sec: rate.wrapping_mul(u32::from(block)),
            block_align: block,
            bits_per_sample: 32,
            cb_size: EXTENSIBLE_CB,
        },
        valid_bits_per_sample: 32,
        channel_mask: channel_mask(channels),
        sub_format: AbiGuid::from_bytes(guid::subtype(WAVE_FORMAT_IEEE_FLOAT)),
    }
}
