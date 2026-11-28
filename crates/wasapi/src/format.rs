//! `WAVEFORMATEX` and `WAVEFORMATEXTENSIBLE`: reading a guest's format,
//! the mix format, the formats shared mode supports exactly, the closest
//! match and the formats `Initialize` accepts (D484).

use crate::guid::{self, Guid};
use crate::hr;

pub const WAVE_FORMAT_PCM: u16 = 1;
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// A `WAVEFORMATEX`'s fixed part, and a whole `WAVEFORMATEXTENSIBLE`.
pub const WAVEFORMATEX_SIZE: usize = 18;
pub const EXTENSIBLE_SIZE: usize = 40;
/// `cbSize` of a `WAVEFORMATEXTENSIBLE`: the bytes after the fixed part.
pub const EXTENSIBLE_CB: u16 = 22;

/// The mix format's rate (D484 item 1).
pub const MIX_RATE: u32 = 48_000;

/// `KSAUDIO_SPEAKER_*` for the channel counts whose SDL layout is Windows'
/// speaker order (D474 item 2); 0 for the others.
pub fn speaker_mask(channels: u16) -> u32 {
    match channels {
        1 => 0x4,
        2 => 0x3,
        4 => 0x33,
        6 => 0x3F,
        8 => 0x63F,
        _ => 0,
    }
}

/// How the samples are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// Integer PCM (`WAVE_FORMAT_PCM` or the PCM subformat).
    Pcm,
    /// `WAVE_FORMAT_IEEE_FLOAT` or the float subformat.
    Float,
    /// Anything else (ADPCM, compressed formats, unknown subformats): read,
    /// but nothing in the engine is similar to it.
    Other,
}

/// A format as minwine reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wave {
    pub encoding: Encoding,
    pub channels: u16,
    pub rate: u32,
    /// The container: `wBitsPerSample`.
    pub bits: u16,
    /// `wValidBitsPerSample`, or `bits` for a plain `WAVEFORMATEX`.
    pub valid: u16,
    /// `dwChannelMask` with only its lowest `channels` speakers kept, or
    /// `None` for a plain `WAVEFORMATEX` (SDL's order, D474 item 2).
    pub mask: Option<u32>,
}

/// The format is not a valid description (the pages' "invalid format
/// description").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// The bytes to read for the format whose fixed part is `head`: 40 for a
/// `WAVEFORMATEXTENSIBLE` with `cbSize` at least 22, else 18.
pub fn size_to_read(head: &[u8]) -> usize {
    if head.len() >= WAVEFORMATEX_SIZE && u16_at(head, 0) == WAVE_FORMAT_EXTENSIBLE && u16_at(head, 16) >= EXTENSIBLE_CB
    {
        EXTENSIBLE_SIZE
    } else {
        WAVEFORMATEX_SIZE
    }
}

/// `mask` with only its lowest `channels` speakers (Microsoft: extra bits
/// past the channel count are ignored).
fn lowest_speakers(mask: u32, channels: u16) -> u32 {
    let mut out = 0;
    let mut left = channels;
    let mut m = mask;
    while m != 0 && left > 0 {
        let bit = m & m.wrapping_neg();
        out |= bit;
        m &= !bit;
        left -= 1;
    }
    out
}

/// Read the format in `b` (D484 item 2): its fixed part, and the
/// extensible part when the tag and `cbSize` say so (see
/// [`size_to_read`]).
pub fn parse(b: &[u8]) -> Result<Wave, Malformed> {
    if b.len() < WAVEFORMATEX_SIZE {
        return Err(Malformed);
    }
    let tag = u16_at(b, 0);
    let channels = u16_at(b, 2);
    let rate = u32_at(b, 4);
    let avg = u32_at(b, 8);
    let align = u16_at(b, 12);
    let bits = u16_at(b, 14);
    let cb = u16_at(b, 16);
    if channels == 0 || rate == 0 {
        return Err(Malformed);
    }
    let (encoding, valid, mask) = match tag {
        WAVE_FORMAT_PCM => (Encoding::Pcm, bits, None),
        WAVE_FORMAT_IEEE_FLOAT => (Encoding::Float, bits, None),
        WAVE_FORMAT_EXTENSIBLE => {
            if cb < EXTENSIBLE_CB || b.len() < EXTENSIBLE_SIZE {
                return Err(Malformed);
            }
            let valid = u16_at(b, 18);
            let mask = u32_at(b, 20);
            let mut sub: Guid = [0; 16];
            sub.copy_from_slice(&b[24..40]);
            let encoding = if sub == guid::SUBTYPE_PCM {
                Encoding::Pcm
            } else if sub == guid::SUBTYPE_IEEE_FLOAT {
                Encoding::Float
            } else {
                Encoding::Other
            };
            if valid == 0 || valid > bits {
                return Err(Malformed);
            }
            if mask != 0 && mask.count_ones() < u32::from(channels) {
                return Err(Malformed);
            }
            (encoding, valid, Some(lowest_speakers(mask, channels)))
        }
        _ => (Encoding::Other, bits, None),
    };
    if encoding != Encoding::Other {
        let bytes = u32::from(bits / 8);
        let ok_bits = bits != 0 && bits.is_multiple_of(8);
        let ok_align = u32::from(align) == u32::from(channels) * bytes;
        let ok_avg = u64::from(avg) == u64::from(rate) * u64::from(align);
        if !ok_bits || !ok_align || !ok_avg {
            return Err(Malformed);
        }
    }
    Ok(Wave { encoding, channels, rate, bits, valid, mask })
}

impl Wave {
    pub fn block_align(&self) -> u32 {
        u32::from(self.channels) * u32::from(self.bits / 8)
    }

    pub fn avg_bytes(&self) -> u32 {
        self.rate.saturating_mul(self.block_align())
    }

    /// Is the representation one operation 114 accepts (D468)?
    pub fn engine_accepts(&self) -> bool {
        matches!(
            (self.encoding, self.bits, self.valid),
            (Encoding::Float, 32, 32)
                | (Encoding::Pcm, 8, 8)
                | (Encoding::Pcm, 16, 16)
                | (Encoding::Pcm, 24, 24)
                | (Encoding::Pcm, 32, 24)
                | (Encoding::Pcm, 32, 32)
        )
    }

    /// Operation 114's six format slots (`docs/abi.md`, "M9 audio
    /// service"): tag, bits, valid bits, channels, rate, mask (or
    /// `no_mask`). `None` for an encoding operation 114 has no tag for.
    pub fn op114(&self, no_mask: u64) -> Option<[u64; 6]> {
        let tag = match self.encoding {
            Encoding::Pcm => u64::from(WAVE_FORMAT_PCM),
            Encoding::Float => u64::from(WAVE_FORMAT_IEEE_FLOAT),
            Encoding::Other => return None,
        };
        Some([
            tag,
            u64::from(self.bits),
            u64::from(self.valid),
            u64::from(self.channels),
            u64::from(self.rate),
            self.mask.map_or(no_mask, u64::from),
        ])
    }

    /// The format as a `WAVEFORMATEXTENSIBLE` (40 bytes), as GetMixFormat
    /// and IsFormatSupported's closest match give it.
    pub fn extensible(&self) -> [u8; EXTENSIBLE_SIZE] {
        let mut b = [0u8; EXTENSIBLE_SIZE];
        let mut put = |o: usize, v: &[u8]| b[o..o + v.len()].copy_from_slice(v);
        put(0, &WAVE_FORMAT_EXTENSIBLE.to_le_bytes());
        put(2, &self.channels.to_le_bytes());
        put(4, &self.rate.to_le_bytes());
        put(8, &self.avg_bytes().to_le_bytes());
        put(12, &(self.block_align() as u16).to_le_bytes());
        put(14, &self.bits.to_le_bytes());
        put(16, &EXTENSIBLE_CB.to_le_bytes());
        put(18, &self.valid.to_le_bytes());
        put(20, &self.mask.unwrap_or_else(|| speaker_mask(self.channels)).to_le_bytes());
        put(24, if self.encoding == Encoding::Pcm { &guid::SUBTYPE_PCM } else { &guid::SUBTYPE_IEEE_FLOAT });
        b
    }
}

/// The channel count of the mix format: SDL's for the endpoint when its
/// layout is Windows' speaker order, else 2 (D484 item 1).
pub fn mix_channels(sdl_channels: u32) -> u16 {
    match sdl_channels {
        1 | 2 | 4 | 6 | 8 => sdl_channels as u16,
        _ => 2,
    }
}

/// The mix format for an endpoint whose SDL device has `sdl_channels`
/// (0 when SDL reports none): 32-bit float at 48000 Hz (D484 item 1).
pub fn mix(sdl_channels: u32) -> Wave {
    let channels = mix_channels(sdl_channels);
    Wave {
        encoding: Encoding::Float,
        channels,
        rate: MIX_RATE,
        bits: 32,
        valid: 32,
        mask: Some(speaker_mask(channels)),
    }
}

/// Shared mode's answer for a format, before the endpoint is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// Supported exactly (`S_OK`), once operation 114's FORMAT agrees.
    Exact,
    /// `S_FALSE` with this closest match.
    Closest(Wave),
    /// `AUDCLNT_E_UNSUPPORTED_FORMAT`.
    Unsupported,
}

/// Does `w` have the mix format's rate, channels and speakers (D484
/// item 3)?
fn matches_mix(w: &Wave, mix: &Wave) -> bool {
    let speakers = match w.mask {
        None => true,
        Some(0) => false,
        Some(m) => Some(m) == mix.mask,
    };
    w.rate == mix.rate && w.channels == mix.channels && speakers
}

/// Shared mode's answer for `w` against `mix` (D484 items 3 and 4).
pub fn shared_support(w: Result<Wave, Malformed>, mix: &Wave) -> Support {
    let Ok(w) = w else { return Support::Unsupported };
    if w.encoding == Encoding::Other {
        return Support::Unsupported;
    }
    if w.engine_accepts() && matches_mix(&w, mix) {
        return Support::Exact;
    }
    let (encoding, bits, valid) =
        if w.engine_accepts() { (w.encoding, w.bits, w.valid) } else { (mix.encoding, 32, 32) };
    Support::Closest(Wave { encoding, bits, valid, channels: mix.channels, rate: mix.rate, mask: mix.mask })
}

/// `AUDCLNT_SHAREMODE`.
pub const SHAREMODE_SHARED: u32 = 0;
pub const SHAREMODE_EXCLUSIVE: u32 = 1;

/// IsFormatSupported's argument checks (D484 item 4), before the format
/// is read: a NULL `pFormat` is `E_POINTER`; exclusive mode
/// `AUDCLNT_E_UNSUPPORTED_FORMAT`; shared mode with a NULL
/// `ppClosestMatch` `E_POINTER`; another mode `E_INVALIDARG`.
pub fn is_format_supported_args(mode: u32, format_given: bool, closest_given: bool) -> Result<(), u32> {
    if !format_given {
        return Err(hr::E_POINTER);
    }
    match mode {
        SHAREMODE_EXCLUSIVE => Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT),
        SHAREMODE_SHARED if !closest_given => Err(hr::E_POINTER),
        SHAREMODE_SHARED => Ok(()),
        _ => Err(hr::E_INVALIDARG),
    }
}

/// IsFormatSupported's answer (D484 item 4): the checks, then
/// [`shared_support`]. `format` is `None` for a NULL `pFormat`.
pub fn is_format_supported(
    mode: u32,
    format: Option<Result<Wave, Malformed>>,
    closest_given: bool,
    mix: &Wave,
) -> Result<Support, u32> {
    is_format_supported_args(mode, format.is_some(), closest_given)?;
    Ok(shared_support(format.unwrap_or(Err(Malformed)), mix))
}

/// The format `Initialize` opens (D484 item 5), or its HRESULT.
/// `autoconvert` is `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`.
pub fn initialize_format(w: Result<Wave, Malformed>, mix: &Wave, autoconvert: bool) -> Result<Wave, u32> {
    let w = w.map_err(|Malformed| hr::E_INVALIDARG)?;
    if w.encoding == Encoding::Other {
        return Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT);
    }
    if autoconvert || shared_support(Ok(w), mix) == Support::Exact {
        Ok(w)
    } else {
        Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT)
    }
}
