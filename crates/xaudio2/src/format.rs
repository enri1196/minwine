//! The source formats CreateSourceVoice accepts (D549 item 4 as amended by
//! D554 item 7): integer PCM of 8, 16, 24 and 32 bits and 32-bit float,
//! plain or `WAVE_FORMAT_EXTENSIBLE`, 1 to 64 channels, 1000 to 200000 Hz,
//! with a block alignment and byte rate that agree. Every other format is
//! `XAUDIO2_E_INVALID_CALL`; xWMA, which Windows accepts, also writes
//! `restriction xaudio2-xwma` (a recorded difference).

use crate::guid::{self, Guid};
use crate::limits::{XAUDIO2_MAX_AUDIO_CHANNELS, XAUDIO2_MAX_SAMPLE_RATE, XAUDIO2_MIN_SAMPLE_RATE};

pub const WAVE_FORMAT_PCM: u16 = 1;
pub const WAVE_FORMAT_ADPCM: u16 = 2;
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
pub const WAVE_FORMAT_WMAUDIO2: u16 = 0x161;
pub const WAVE_FORMAT_WMAUDIO3: u16 = 0x162;
pub const WAVE_FORMAT_XMA2: u16 = 0x166;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// `WAVEFORMATEX`'s fixed part and a whole `WAVEFORMATEXTENSIBLE`.
pub const WAVEFORMATEX_SIZE: usize = 18;
pub const EXTENSIBLE_SIZE: usize = 40;
pub const EXTENSIBLE_CB: u16 = 22;

/// The restriction xWMA writes (D549 item 4, D554 item 7).
pub const RESTRICTION_XWMA: &str = "xaudio2-xwma";

/// How the samples are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Pcm,
    Float,
}

/// An accepted source format, and the bytes FAudio is given: 18 for a
/// plain format (its `cbSize` made 0, which FAudio ignores for these tags
/// anyway), 40 for an extensible one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub encoding: Encoding,
    pub channels: u32,
    pub rate: u32,
    pub bits: u32,
    pub block_align: u32,
    bytes: [u8; EXTENSIBLE_SIZE],
    len: usize,
}

impl Source {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// Why a format is refused: always `XAUDIO2_E_INVALID_CALL`, with a
/// restriction line when Windows would accept it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    pub restriction: Option<&'static str>,
}

const REFUSED: Refused = Refused { restriction: None };
const XWMA: Refused = Refused { restriction: Some(RESTRICTION_XWMA) };

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// The bytes to copy for the format whose fixed part is `head`: 40 for an
/// extensible tag with `cbSize` at least 22, else 18.
pub fn size_to_read(head: &[u8; WAVEFORMATEX_SIZE]) -> usize {
    if u16_at(head, 0) == WAVE_FORMAT_EXTENSIBLE && u16_at(head, 16) >= EXTENSIBLE_CB {
        EXTENSIBLE_SIZE
    } else {
        WAVEFORMATEX_SIZE
    }
}

fn pcm_bits(bits: u16) -> bool {
    matches!(bits, 8 | 16 | 24 | 32)
}

/// Read and check the format in `b` (as [`size_to_read`] said to copy).
pub fn source(b: &[u8]) -> Result<Source, Refused> {
    if b.len() < WAVEFORMATEX_SIZE {
        return Err(REFUSED);
    }
    let tag = u16_at(b, 0);
    let channels = u32::from(u16_at(b, 2));
    let rate = u32_at(b, 4);
    let avg = u32_at(b, 8);
    let align = u32::from(u16_at(b, 12));
    let bits = u16_at(b, 14);
    let cb = u16_at(b, 16);
    let encoding = match tag {
        WAVE_FORMAT_PCM if pcm_bits(bits) => Encoding::Pcm,
        WAVE_FORMAT_IEEE_FLOAT if bits == 32 => Encoding::Float,
        WAVE_FORMAT_WMAUDIO2 | WAVE_FORMAT_WMAUDIO3 => return Err(XWMA),
        WAVE_FORMAT_EXTENSIBLE => {
            if cb < EXTENSIBLE_CB || b.len() < EXTENSIBLE_SIZE {
                return Err(REFUSED);
            }
            let valid = u16_at(b, 18);
            let mask = u32_at(b, 20);
            let mut sub: Guid = [0; 16];
            sub.copy_from_slice(&b[24..40]);
            let e = if sub == guid::subtype(WAVE_FORMAT_PCM) && pcm_bits(bits) && valid > 0 && valid <= bits {
                Encoding::Pcm
            } else if sub == guid::subtype(WAVE_FORMAT_IEEE_FLOAT) && bits == 32 && valid > 0 && valid <= bits {
                Encoding::Float
            } else if sub == guid::subtype(WAVE_FORMAT_WMAUDIO2) || sub == guid::subtype(WAVE_FORMAT_WMAUDIO3) {
                return Err(XWMA);
            } else {
                return Err(REFUSED);
            };
            // r1 `src-ext-mask-short`: a mask naming fewer speakers than
            // channels is refused; mask 0 is accepted (`src-ext-mask-0`).
            if mask != 0 && mask.count_ones() < channels {
                return Err(REFUSED);
            }
            e
        }
        _ => return Err(REFUSED),
    };
    if !(1..=XAUDIO2_MAX_AUDIO_CHANNELS).contains(&channels)
        || !(XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate)
    {
        return Err(REFUSED);
    }
    let block = channels * u32::from(bits) / 8;
    if align != block || u64::from(avg) != u64::from(rate) * u64::from(block) {
        return Err(REFUSED);
    }
    let mut bytes = [0u8; EXTENSIBLE_SIZE];
    let len = if tag == WAVE_FORMAT_EXTENSIBLE {
        bytes.copy_from_slice(&b[..EXTENSIBLE_SIZE]);
        bytes[16..18].copy_from_slice(&EXTENSIBLE_CB.to_le_bytes());
        EXTENSIBLE_SIZE
    } else {
        bytes[..16].copy_from_slice(&b[..16]);
        WAVEFORMATEX_SIZE
    };
    Ok(Source { encoding, channels, rate, bits: u32::from(bits), block_align: block, bytes, len })
}
