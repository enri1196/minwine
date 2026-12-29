//! The source formats CreateSourceVoice accepts (D549 item 4 as amended by
//! D554 item 7 and D556): integer PCM of 8, 16, 24 and 32 bits and 32-bit
//! float, plain or `WAVE_FORMAT_EXTENSIBLE`, 1 to 64 channels, 1000 to
//! 200000 Hz, with a block alignment and byte rate that agree; MS-ADPCM by
//! Microsoft's documented rule (D556); and xWMA, WMA v2 and WMA Pro, as far as
//! the host decodes it (D1602). Every other format is
//! `XAUDIO2_E_INVALID_CALL`.

use core::mem::size_of;

use mfcore::wma;
use nt_types::abi::{Plain, WaveFormatEx, WaveFormatExtensible};

use crate::guid;
use crate::limits::{XAUDIO2_MAX_AUDIO_CHANNELS, XAUDIO2_MAX_SAMPLE_RATE, XAUDIO2_MIN_SAMPLE_RATE};

pub const WAVE_FORMAT_PCM: u16 = 1;
pub const WAVE_FORMAT_ADPCM: u16 = 2;
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
pub const WAVE_FORMAT_WMAUDIO2: u16 = wma::WMAUDIO2;
pub const WAVE_FORMAT_WMAUDIO3: u16 = wma::WMAUDIO3;
pub const WAVE_FORMAT_XMA2: u16 = 0x166;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// `WAVEFORMATEX`'s fixed part and a whole `WAVEFORMATEXTENSIBLE`.
pub const WAVEFORMATEX_SIZE: usize = size_of::<WaveFormatEx>();
pub const EXTENSIBLE_SIZE: usize = size_of::<WaveFormatExtensible>();
pub const EXTENSIBLE_CB: u16 = (EXTENSIBLE_SIZE - WAVEFORMATEX_SIZE) as u16;
/// `ADPCMWAVEFORMAT` with its seven coefficient pairs, and its `cbSize`.
pub const ADPCM_SIZE: usize = size_of::<AdpcmWaveFormat>();
pub const ADPCM_CB: u16 = (ADPCM_SIZE - WAVEFORMATEX_SIZE) as u16;

nt_types::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `ADPCMCOEFSET` (`mmreg.h`, packed 1): one coefficient pair.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AdpcmCoefSet {
        /// `iCoef1`.
        pub coef1: i16 = 0,
        /// `iCoef2`.
        pub coef2: i16 = 2,
    }
}

nt_types::abi_struct! {
    #[layout(size = 50, no_padding, plain)]
    /// `ADPCMWAVEFORMAT` (`mmreg.h`, packed 1) with the seven coefficient
    /// pairs MS-ADPCM has (its `aCoef[]` is variable in the header): the
    /// one form only XAudio2 takes, so it stays here (D688 rule 5). Before:
    /// `adpcm`'s `wSamplesPerBlock` 18, `wNumCoef` 20 and pairs from 22.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct AdpcmWaveFormat {
        /// `wfx`, its `cbSize` 32.
        pub format: WaveFormatEx = 0,
        /// `wSamplesPerBlock`.
        pub samples_per_block: u16 = 18,
        /// `wNumCoef`.
        pub num_coef: u16 = 20,
        /// `aCoef`.
        pub coef: [AdpcmCoefSet; 7] = 22,
    }
}
/// MS-ADPCM's block sizes in samples: the powers of two from 32 to 512
/// (D556's documented range as native run r3 narrows it, D561: 100 and
/// 500 refused).
pub const ADPCM_MIN_SAMPLES_PER_BLOCK: u32 = 32;
pub const ADPCM_MAX_SAMPLES_PER_BLOCK: u32 = 512;
/// MS-ADPCM's seven coefficient pairs, in order (D556).
pub const ADPCM_COEFFICIENTS: [(i16, i16); 7] =
    [(256, 0), (512, -256), (0, 0), (192, 64), (240, 0), (460, -208), (392, -232)];
/// The largest format this module reads.
pub const MAX_SIZE: usize = ADPCM_SIZE;

/// How the samples are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Pcm,
    Float,
    Adpcm,
    /// xWMA: packets of WMA v2 or WMA Pro.
    Wma,
}

/// An accepted source format, and the bytes FAudio is given: 18 for a
/// plain format (its `cbSize` made 0, which FAudio ignores for these tags
/// anyway), 40 for an extensible one, 50 for MS-ADPCM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub encoding: Encoding,
    pub channels: u32,
    pub rate: u32,
    pub bits: u32,
    /// Bytes per block: one frame for PCM and float, one ADPCM block, one xWMA
    /// packet.
    pub block_align: u32,
    /// Frames per block: 1 for PCM and float, and for xWMA, whose packets hold
    /// no fixed number.
    pub samples_per_block: u32,
    bytes: [u8; MAX_SIZE],
    len: usize,
}

impl Source {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    /// The bytes of a frame that an xWMA buffer's array of decoded sizes
    /// counts; `None` for the formats whose buffers have no such array.
    pub fn decoded_frame(&self) -> Option<u32> {
        (self.encoding == Encoding::Wma).then_some(self.channels * self.bits / 8)
    }
}

/// The format is refused: `XAUDIO2_E_INVALID_CALL`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused;

/// The bytes to copy for the format whose fixed part is `head`: 40 for an
/// extensible tag with `cbSize` at least 22, 50 for MS-ADPCM with `cbSize`
/// 32, else 18.
pub fn size_to_read(head: &[u8; WAVEFORMATEX_SIZE]) -> usize {
    let f = WaveFormatEx::read_from(head).unwrap_or_default();
    match (f.format_tag, f.cb_size) {
        (WAVE_FORMAT_EXTENSIBLE, cb) if cb >= EXTENSIBLE_CB => EXTENSIBLE_SIZE,
        (WAVE_FORMAT_ADPCM, ADPCM_CB) => ADPCM_SIZE,
        _ => WAVEFORMATEX_SIZE,
    }
}

/// MS-ADPCM by Microsoft's rule (D556): mono or stereo, 4 bits, `cbSize`
/// 32, 32 to 512 samples per block and a power of two (D561), `nBlockAlign * 2 == (samples + 12) *
/// channels`, the seven standard coefficients. `nAvgBytesPerSec` is not
/// checked.
fn adpcm(b: &[u8]) -> Result<Source, Refused> {
    let a = match AdpcmWaveFormat::read_from(b) {
        Some(a) if a.format.cb_size == ADPCM_CB => a,
        _ => return Err(Refused),
    };
    let f = a.format;
    let channels = u32::from(f.channels);
    let rate = f.samples_per_sec;
    let align = u32::from(f.block_align);
    let bits = f.bits_per_sample;
    let spb = u32::from(a.samples_per_block);
    if !(1..=2).contains(&channels)
        || !(XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate)
        || bits != 4
        || !(ADPCM_MIN_SAMPLES_PER_BLOCK..=ADPCM_MAX_SAMPLES_PER_BLOCK).contains(&spb)
        || !spb.is_power_of_two()
        || align * 2 != (spb + 12) * channels
        || a.num_coef != 7
    {
        return Err(Refused);
    }
    let coef = a.coef;
    if coef.iter().zip(ADPCM_COEFFICIENTS).any(|(c, (c1, c2))| c.coef1 != c1 || c.coef2 != c2) {
        return Err(Refused);
    }
    let mut bytes = [0u8; MAX_SIZE];
    a.write_to(&mut bytes);
    Ok(Source {
        encoding: Encoding::Adpcm,
        channels,
        rate,
        bits: 4,
        block_align: align,
        samples_per_block: spb,
        bytes,
        len: ADPCM_SIZE,
    })
}

fn pcm_bits(bits: u16) -> bool {
    matches!(bits, 8 | 16 | 24 | 32)
}

/// Does the host decode `codec` in the format `f` says (D1602)? Its bits are
/// those that the buffers' decoded sizes are counted in.
fn decodes(f: &WaveFormatEx, codec: u16) -> bool {
    let bits = f.bits_per_sample;
    pcm_bits(bits)
        && wma::decodes(&wma::Format {
            tag: codec,
            channels: u32::from(f.channels),
            rate: f.samples_per_sec,
            bytes_per_second: f.avg_bytes_per_sec,
            block_align: u32::from(f.block_align),
            bits: u32::from(bits),
        })
}

/// Read and check the format in `b` (as [`size_to_read`] said to copy).
pub fn source(b: &[u8]) -> Result<Source, Refused> {
    let Some(f) = WaveFormatEx::read_from(b) else { return Err(Refused) };
    let tag = f.format_tag;
    let channels = u32::from(f.channels);
    let rate = f.samples_per_sec;
    let avg = f.avg_bytes_per_sec;
    let align = u32::from(f.block_align);
    let bits = f.bits_per_sample;
    let cb = f.cb_size;
    let mut ext = None;
    let encoding = match tag {
        WAVE_FORMAT_PCM if pcm_bits(bits) => Encoding::Pcm,
        WAVE_FORMAT_IEEE_FLOAT if bits == 32 => Encoding::Float,
        WAVE_FORMAT_WMAUDIO2 | WAVE_FORMAT_WMAUDIO3 if decodes(&f, tag) => Encoding::Wma,
        WAVE_FORMAT_ADPCM => return adpcm(b),
        WAVE_FORMAT_EXTENSIBLE => {
            let x = match WaveFormatExtensible::read_from(b) {
                Some(x) if cb >= EXTENSIBLE_CB => x,
                _ => return Err(Refused),
            };
            ext = Some(x);
            let (valid, mask, sub) = (x.valid_bits_per_sample, x.channel_mask, x.sub_format.to_bytes());
            let e = if sub == guid::subtype(WAVE_FORMAT_PCM) && pcm_bits(bits) && valid > 0 && valid <= bits {
                Encoding::Pcm
            } else if sub == guid::subtype(WAVE_FORMAT_IEEE_FLOAT) && bits == 32 && valid > 0 && valid <= bits {
                Encoding::Float
            } else if [WAVE_FORMAT_WMAUDIO2, WAVE_FORMAT_WMAUDIO3]
                .into_iter()
                .any(|codec| sub == guid::subtype(codec) && decodes(&f, codec))
            {
                Encoding::Wma
            } else {
                return Err(Refused);
            };
            // r1 `src-ext-mask-short`: a mask naming fewer speakers than
            // channels is refused; mask 0 is accepted (`src-ext-mask-0`).
            if mask != 0 && mask.count_ones() < channels {
                return Err(Refused);
            }
            e
        }
        _ => return Err(Refused),
    };
    if !(1..=XAUDIO2_MAX_AUDIO_CHANNELS).contains(&channels)
        || !(XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate)
    {
        return Err(Refused);
    }
    // An xWMA block is a packet, and FAudio corrects its byte rate.
    let frame = channels * u32::from(bits) / 8;
    if encoding != Encoding::Wma && (align != frame || u64::from(avg) != u64::from(rate) * u64::from(frame)) {
        return Err(Refused);
    }
    let mut bytes = [0u8; MAX_SIZE];
    let len = match ext {
        Some(x) => {
            WaveFormatExtensible { format: WaveFormatEx { cb_size: EXTENSIBLE_CB, ..x.format }, ..x }
                .write_to(&mut bytes);
            EXTENSIBLE_SIZE
        }
        None => {
            WaveFormatEx { cb_size: 0, ..f }.write_to(&mut bytes);
            WAVEFORMATEX_SIZE
        }
    };
    Ok(Source { encoding, channels, rate, bits: u32::from(bits), block_align: align, samples_per_block: 1, bytes, len })
}
