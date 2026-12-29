//! `WAVEFORMATEX` and `WAVEFORMATEXTENSIBLE`: reading a guest's format,
//! the mix format, the formats shared mode supports exactly, the closest
//! match and the formats `Initialize` accepts (D484).

use core::mem::size_of;

use nt_types::abi::{Guid, Plain, WaveFormatEx, WaveFormatExtensible};

use crate::guid;
use crate::hr;

pub const WAVE_FORMAT_PCM: u16 = 1;
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// A `WAVEFORMATEX`'s fixed part, and a whole `WAVEFORMATEXTENSIBLE`.
pub const WAVEFORMATEX_SIZE: usize = size_of::<WaveFormatEx>();
pub const EXTENSIBLE_SIZE: usize = size_of::<WaveFormatExtensible>();
/// `cbSize` of a `WAVEFORMATEXTENSIBLE`: the bytes after the fixed part.
pub const EXTENSIBLE_CB: u16 = (EXTENSIBLE_SIZE - WAVEFORMATEX_SIZE) as u16;

/// The mix format's rate (D484 item 1).
pub const MIX_RATE: u32 = 48_000;

/// `KSAUDIO_SPEAKER_*` for the channel counts whose service layout is Windows'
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
    /// `None` for a plain `WAVEFORMATEX` (the service's order, D474 item 2).
    pub mask: Option<u32>,
}

/// Why a format is not taken as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Malformed {
    /// `WAVE_FORMAT_EXTENSIBLE` with `cbSize` below 22: `E_INVALIDARG` from
    /// IsFormatSupported (native run r4 `fs-ext-cb0 0x80070057 null`, D517)
    /// and from Initialize.
    Extensible,
    /// No description (no channel, a rate of 0, a container that is not a
    /// whole number of bytes, valid bits of 0 or past the container):
    /// `AUDCLNT_E_UNSUPPORTED_FORMAT` from IsFormatSupported (r4 `fs-ch0`),
    /// `E_INVALIDARG` from Initialize (D484 item 5).
    Invalid,
    /// A PCM or float format whose `nAvgBytesPerSec` is not its rate times
    /// its channels times its sample size: similar, never exact (r4
    /// `fs-bad-bps 0x1 set`, D517). `nBlockAlign` is not read at all (r4
    /// `fs-bad-align 0x0 null`).
    Inconsistent(Wave),
}

/// The bytes to read for the format whose fixed part is `head`: 40 for a
/// `WAVEFORMATEXTENSIBLE` with `cbSize` at least 22, else 18.
pub fn size_to_read(head: &[u8]) -> usize {
    match WaveFormatEx::read_from(head) {
        Some(f) if f.format_tag == WAVE_FORMAT_EXTENSIBLE && f.cb_size >= EXTENSIBLE_CB => EXTENSIBLE_SIZE,
        _ => WAVEFORMATEX_SIZE,
    }
}

/// `mask` with only its lowest `channels` speakers (Microsoft: extra bits
/// past the channel count are ignored).
fn lowest_speakers(mask: u32, channels: u16) -> u32 {
    let mut out = 0;
    let mut left = channels;
    let mut m = mask;
    while m != 0 && left > 0 {
        let bit = m.isolate_lowest_one();
        out |= bit;
        m &= !bit;
        left -= 1;
    }
    out
}

/// Read the format in `b` (D484 item 2, amended by D517): its fixed part,
/// and the extensible part when the tag and `cbSize` say so (see
/// [`size_to_read`]). A mask naming fewer speakers than channels is kept
/// as 0, the service's order (native run r4 accepted a stereo format with the mask
/// FL alone, `fs-shared-f32-48k-2-maskfl 0x0 null`); `nBlockAlign` is not
/// read.
pub fn parse(b: &[u8]) -> Result<Wave, Malformed> {
    let Some(f) = WaveFormatEx::read_from(b) else { return Err(Malformed::Invalid) };
    let (tag, channels, rate, avg, bits, cb) =
        (f.format_tag, f.channels, f.samples_per_sec, f.avg_bytes_per_sec, f.bits_per_sample, f.cb_size);
    let ext = WaveFormatExtensible::read_from(b);
    if tag == WAVE_FORMAT_EXTENSIBLE && (cb < EXTENSIBLE_CB || ext.is_none()) {
        return Err(Malformed::Extensible);
    }
    if channels == 0 || rate == 0 {
        return Err(Malformed::Invalid);
    }
    let (encoding, valid, mask) = match tag {
        WAVE_FORMAT_PCM => (Encoding::Pcm, bits, None),
        WAVE_FORMAT_IEEE_FLOAT => (Encoding::Float, bits, None),
        WAVE_FORMAT_EXTENSIBLE => {
            let Some(x) = ext else { return Err(Malformed::Extensible) };
            let (valid, mask, sub) = (x.valid_bits_per_sample, x.channel_mask, x.sub_format.to_bytes());
            let encoding = if sub == guid::SUBTYPE_PCM {
                Encoding::Pcm
            } else if sub == guid::SUBTYPE_IEEE_FLOAT {
                Encoding::Float
            } else {
                Encoding::Other
            };
            if valid == 0 || valid > bits {
                return Err(Malformed::Invalid);
            }
            let mask = if mask.count_ones() < u32::from(channels) { 0 } else { lowest_speakers(mask, channels) };
            (encoding, valid, Some(mask))
        }
        _ => (Encoding::Other, bits, None),
    };
    let w = Wave { encoding, channels, rate, bits, valid, mask };
    if encoding != Encoding::Other {
        if bits == 0 || !bits.is_multiple_of(8) {
            return Err(Malformed::Invalid);
        }
        if u64::from(avg) != u64::from(rate) * u64::from(w.block_align()) {
            return Err(Malformed::Inconsistent(w));
        }
    }
    Ok(w)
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
        let sub = if self.encoding == Encoding::Pcm { guid::SUBTYPE_PCM } else { guid::SUBTYPE_IEEE_FLOAT };
        let x = WaveFormatExtensible {
            format: WaveFormatEx {
                format_tag: WAVE_FORMAT_EXTENSIBLE,
                channels: self.channels,
                samples_per_sec: self.rate,
                avg_bytes_per_sec: self.avg_bytes(),
                block_align: self.block_align() as u16,
                bits_per_sample: self.bits,
                cb_size: EXTENSIBLE_CB,
            },
            valid_bits_per_sample: self.valid,
            channel_mask: self.mask.unwrap_or_else(|| speaker_mask(self.channels)),
            sub_format: Guid::from_bytes(sub),
        };
        let mut b = [0u8; EXTENSIBLE_SIZE];
        x.write_to(&mut b);
        b
    }
}

/// The channel count of the mix format: the device's for the endpoint when its
/// layout is Windows' speaker order, else 2 (D484 item 1).
pub fn mix_channels(device_channels: u32) -> u16 {
    match device_channels {
        1 | 2 | 4 | 6 | 8 => device_channels as u16,
        _ => 2,
    }
}

/// The mix format for an endpoint whose device has `device_channels`
/// (0 when PipeWire reports none): 32-bit float at 48000 Hz (D484 item 1).
pub fn mix(device_channels: u32) -> Wave {
    let channels = mix_channels(device_channels);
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
    /// Supported exactly (`S_OK`), once operation 114's FORMAT agrees for a
    /// representation it has ([`Wave::engine_accepts`]).
    Exact,
    /// `S_FALSE` with this closest match, the mix format itself (D517).
    Closest(Wave),
    /// `AUDCLNT_E_UNSUPPORTED_FORMAT`.
    Unsupported,
    /// `E_INVALIDARG` ([`Malformed::Extensible`]).
    Invalid,
}

/// Does `w` have the mix format's rate and channels? The speaker mask is
/// not compared (D517: native run r4 supported a stereo format with a mask
/// of 0, of FL alone and of FL FR FC exactly, `fs-shared-f32-48k-2-mask0`,
/// `-maskfl`, `-mask7`).
fn matches_mix(w: &Wave, mix: &Wave) -> bool {
    w.rate == mix.rate && w.channels == mix.channels
}

/// A representation shared mode answers exactly at the mix rate and
/// channels: one operation 114 accepts, or 64-bit float, which Windows
/// reports as supported and then refuses at Initialize (r4 `fs-shared-f64-48k-2
/// 0x0 null`, `init-*-f64-48k-2 0x88890008`, D517).
fn shared_representation(w: &Wave) -> bool {
    w.engine_accepts() || (w.encoding == Encoding::Float && w.bits == 64 && w.valid == 64)
}

/// Shared mode's answer for `w` against `mix` (D484 items 3 and 4, amended
/// by D517): the mix rate and channels in a shared representation are
/// exact; any other PCM or float format is similar, with the mix format as
/// its closest match (native run r4: every `fs-shared-closest-*` line is
/// the mix format, whatever the representation asked).
pub fn shared_support(w: Result<Wave, Malformed>, mix: &Wave) -> Support {
    let w = match w {
        Ok(w) => w,
        Err(Malformed::Extensible) => return Support::Invalid,
        Err(Malformed::Invalid) => return Support::Unsupported,
        Err(Malformed::Inconsistent(w)) => {
            return if w.encoding == Encoding::Other { Support::Unsupported } else { Support::Closest(*mix) };
        }
    };
    if w.encoding == Encoding::Other {
        return Support::Unsupported;
    }
    if matches_mix(&w, mix) && shared_representation(&w) {
        return Support::Exact;
    }
    Support::Closest(*mix)
}

/// `AUDCLNT_SHAREMODE`.
pub const SHAREMODE_SHARED: u32 = 0;
pub const SHAREMODE_EXCLUSIVE: u32 = 1;

/// IsFormatSupported's argument checks (D484 item 4, amended by D517),
/// before the format is read: a NULL `pFormat` is `E_POINTER`; any mode
/// but shared `AUDCLNT_E_UNSUPPORTED_FORMAT` (exclusive mode is not
/// provided, D483; an unknown mode is that code on Windows too, native run
/// r4 `fs-bad-mode 0x88890008` with a NULL `ppClosestMatch`); shared mode
/// with a NULL `ppClosestMatch` `E_POINTER`.
pub fn is_format_supported_args(mode: u32, format_given: bool, closest_given: bool) -> Result<(), u32> {
    if !format_given {
        return Err(hr::E_POINTER);
    }
    match mode {
        SHAREMODE_SHARED if !closest_given => Err(hr::E_POINTER),
        SHAREMODE_SHARED => Ok(()),
        _ => Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT),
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
    Ok(shared_support(format.unwrap_or(Err(Malformed::Invalid)), mix))
}

/// The format `Initialize` opens (D484 item 5, amended by D517), or its
/// HRESULT. `autoconvert` is `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`. Without
/// it, the mix rate and channels in a representation operation 114 takes;
/// with it, any such representation (native run r4: every `init-plain-*` at
/// 48000 Hz stereo but 64-bit float, every `init-autoconvert-*` but 64-bit
/// float). A format at the mix rate and channels opens in the mix format's
/// speaker order, whatever its mask (r4 `init-plain-f32-48k-2-mask*`).
pub fn initialize_format(w: Result<Wave, Malformed>, mix: &Wave, autoconvert: bool) -> Result<Wave, u32> {
    let (w, consistent) = match w {
        Ok(w) => (w, true),
        Err(Malformed::Inconsistent(w)) => (w, false),
        Err(Malformed::Extensible | Malformed::Invalid) => return Err(hr::E_INVALIDARG),
    };
    if w.encoding == Encoding::Other || !w.engine_accepts() {
        return Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT);
    }
    let exact = consistent && matches_mix(&w, mix);
    if exact {
        return Ok(Wave { mask: None, ..w });
    }
    if autoconvert { Ok(w) } else { Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT) }
}
