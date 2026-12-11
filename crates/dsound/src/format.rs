//! The wave formats a DirectSound buffer may have, and how their samples
//! read.
//!
//! A secondary buffer, and the primary buffer's `SetFormat`, take PCM of
//! 8, 16, 24 or 32 bits, IEEE float of 32 bits, or `WAVE_FORMAT_EXTENSIBLE`
//! with either subformat, 1 to 8 channels, at `DSBFREQUENCY_MIN` to
//! `DSBFREQUENCY_MAX` (Microsoft's `DSBUFFERDESC` and
//! `WAVEFORMATEXTENSIBLE` pages). Bink passes plain `WAVE_FORMAT_PCM` of
//! 16 bits with up to 8 channels, so a `WAVEFORMATEX` with more than two
//! channels is taken. `cbSize` is ignored for PCM (`WAVEFORMATEX`'s page).
//! Which code each refusal answers is inferred: `DSERR_BADFORMAT` for a
//! tag, a sample size or a channel count DirectSound does not mix,
//! `DSERR_INVALIDPARAM` for a format that contradicts itself.

use nt_types::abi::{WaveFormatEx, WaveFormatExtensible};

use crate::flags::{DSBFREQUENCY_MAX, DSBFREQUENCY_MIN};
use crate::guid::{self, Guid};
use crate::hr::{DSERR_BADFORMAT, DSERR_INVALIDPARAM};

pub const WAVE_FORMAT_PCM: u16 = 1;
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
/// `cbSize` of a `WAVEFORMATEXTENSIBLE`.
pub const EXTENSIBLE_CB: u16 = 22;
/// The most channels a buffer may have.
pub const MAX_CHANNELS: usize = 8;

/// How a sample is coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    /// Unsigned 8-bit, 128 the zero.
    U8,
    I16,
    /// Signed 24-bit in 3 bytes.
    I24,
    I32,
    F32,
}

impl Sample {
    pub const fn bytes(self) -> usize {
        match self {
            Sample::U8 => 1,
            Sample::I16 => 2,
            Sample::I24 => 3,
            Sample::I32 | Sample::F32 => 4,
        }
    }

    /// The sample at `b[o..]`, from -1.0 to 1.0 (a float sample as it is).
    pub fn read(self, b: &[u8], o: usize) -> f32 {
        match self {
            Sample::U8 => (f32::from(b[o]) - 128.0) / 128.0,
            Sample::I16 => f32::from(i16::from_le_bytes([b[o], b[o + 1]])) / 32_768.0,
            Sample::I24 => (i32::from_le_bytes([0, b[o], b[o + 1], b[o + 2]]) >> 8) as f32 / 8_388_608.0,
            Sample::I32 => i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f32 / 2_147_483_648.0,
            Sample::F32 => f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]),
        }
    }

    /// The byte of silence (`0x80` for 8 bits, else 0).
    pub const fn silence(self) -> u8 {
        if matches!(self, Sample::U8) { 0x80 } else { 0 }
    }
}

/// A buffer's format as the mixer reads it, with the bytes `GetFormat`
/// gives back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub sample: Sample,
    pub channels: u16,
    pub block_align: u16,
    pub rate: u32,
    /// `GetFormat`'s bytes: the `WAVEFORMATEX` with `cbSize` 0 (18 bytes),
    /// or the whole `WAVEFORMATEXTENSIBLE` (40) (inferred: what Windows
    /// keeps of a format with extra bytes).
    pub raw: [u8; WaveFormatExtensible::SIZE],
    pub raw_len: usize,
}

impl Format {
    /// The bytes `GetFormat` writes.
    pub fn bytes(&self) -> &[u8] {
        &self.raw[..self.raw_len]
    }

    /// Bytes per second.
    pub const fn bytes_per_second(&self) -> u32 {
        self.rate * self.block_align as u32
    }
}

use nt_types::abi::Plain;

fn sample_of(float: bool, bits: u16) -> Result<Sample, u32> {
    match (float, bits) {
        (false, 8) => Ok(Sample::U8),
        (false, 16) => Ok(Sample::I16),
        (false, 24) => Ok(Sample::I24),
        (false, 32) => Ok(Sample::I32),
        (true, 32) => Ok(Sample::F32),
        _ => Err(DSERR_BADFORMAT),
    }
}

/// The format `head` describes; `ext` is the `WAVEFORMATEXTENSIBLE` it
/// starts, read when `head` is `WAVE_FORMAT_EXTENSIBLE` with `cbSize` 22
/// or more (None otherwise).
pub fn parse(head: &WaveFormatEx, ext: Option<&WaveFormatExtensible>) -> Result<Format, u32> {
    let float = match head.format_tag {
        WAVE_FORMAT_PCM => false,
        WAVE_FORMAT_IEEE_FLOAT => true,
        WAVE_FORMAT_EXTENSIBLE => {
            let Some(x) = ext.filter(|_| head.cb_size >= EXTENSIBLE_CB) else { return Err(DSERR_INVALIDPARAM) };
            let sub: Guid = x.sub_format.to_bytes();
            if x.valid_bits_per_sample > head.bits_per_sample {
                return Err(DSERR_INVALIDPARAM);
            }
            if sub == guid::subtype(WAVE_FORMAT_PCM) {
                false
            } else if sub == guid::subtype(WAVE_FORMAT_IEEE_FLOAT) {
                true
            } else {
                return Err(DSERR_BADFORMAT);
            }
        }
        _ => return Err(DSERR_BADFORMAT),
    };
    let sample = sample_of(float, head.bits_per_sample)?;
    let channels = head.channels;
    if channels == 0 || usize::from(channels) > MAX_CHANNELS {
        return Err(DSERR_BADFORMAT);
    }
    if usize::from(head.block_align) != usize::from(channels) * sample.bytes() {
        return Err(DSERR_INVALIDPARAM);
    }
    let rate = head.samples_per_sec;
    if !(DSBFREQUENCY_MIN..=DSBFREQUENCY_MAX).contains(&rate) {
        return Err(DSERR_INVALIDPARAM);
    }
    let mut raw = [0u8; WaveFormatExtensible::SIZE];
    let raw_len = match (head.format_tag, ext) {
        (WAVE_FORMAT_EXTENSIBLE, Some(x)) => {
            let mut x = *x;
            x.format.cb_size = EXTENSIBLE_CB;
            x.write_to(&mut raw);
            WaveFormatExtensible::SIZE
        }
        _ => {
            WaveFormatEx { cb_size: 0, ..*head }.write_to(&mut raw);
            WaveFormatEx::SIZE
        }
    };
    Ok(Format { sample, channels, block_align: head.block_align, rate, raw, raw_len })
}

/// The primary buffer's format before any `SetFormat`: 22,050 Hz, 8-bit,
/// stereo PCM ("by default, the primary buffer format is 22 kHz 8-bit
/// stereo", Microsoft's DirectSound documentation).
pub fn primary_default() -> Format {
    let head = WaveFormatEx {
        format_tag: WAVE_FORMAT_PCM,
        channels: 2,
        samples_per_sec: 22_050,
        avg_bytes_per_sec: 44_100,
        block_align: 2,
        bits_per_sample: 8,
        cb_size: 0,
    };
    match parse(&head, None) {
        Ok(f) => f,
        Err(_) => unreachable!("the default primary format parses"),
    }
}
