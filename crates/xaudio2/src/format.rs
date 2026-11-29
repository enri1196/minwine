//! The source formats CreateSourceVoice accepts (D549 item 4 as amended by
//! D554 item 7 and D556): integer PCM of 8, 16, 24 and 32 bits and 32-bit
//! float, plain or `WAVE_FORMAT_EXTENSIBLE`, 1 to 64 channels, 1000 to
//! 200000 Hz, with a block alignment and byte rate that agree; and
//! MS-ADPCM by Microsoft's documented rule (D556). Every other format is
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
/// `ADPCMWAVEFORMAT` with its seven coefficient pairs, and its `cbSize`.
pub const ADPCM_SIZE: usize = 50;
pub const ADPCM_CB: u16 = 32;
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

/// The restriction xWMA writes (D549 item 4, D554 item 7).
pub const RESTRICTION_XWMA: &str = "xaudio2-xwma";

/// How the samples are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Pcm,
    Float,
    Adpcm,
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
    /// Bytes per block: one frame for PCM and float, one ADPCM block.
    pub block_align: u32,
    /// Frames per block: 1 for PCM and float.
    pub samples_per_block: u32,
    bytes: [u8; MAX_SIZE],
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
/// extensible tag with `cbSize` at least 22, 50 for MS-ADPCM with `cbSize`
/// 32, else 18.
pub fn size_to_read(head: &[u8; WAVEFORMATEX_SIZE]) -> usize {
    match (u16_at(head, 0), u16_at(head, 16)) {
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
    if b.len() < ADPCM_SIZE || u16_at(b, 16) != ADPCM_CB {
        return Err(REFUSED);
    }
    let channels = u32::from(u16_at(b, 2));
    let rate = u32_at(b, 4);
    let align = u32::from(u16_at(b, 12));
    let bits = u16_at(b, 14);
    let spb = u32::from(u16_at(b, 18));
    if !(1..=2).contains(&channels)
        || !(XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate)
        || bits != 4
        || !(ADPCM_MIN_SAMPLES_PER_BLOCK..=ADPCM_MAX_SAMPLES_PER_BLOCK).contains(&spb)
        || !spb.is_power_of_two()
        || align * 2 != (spb + 12) * channels
        || u16_at(b, 20) != 7
    {
        return Err(REFUSED);
    }
    for (i, &(c1, c2)) in ADPCM_COEFFICIENTS.iter().enumerate() {
        let o = 22 + 4 * i;
        if u16_at(b, o) as i16 != c1 || u16_at(b, o + 2) as i16 != c2 {
            return Err(REFUSED);
        }
    }
    let mut bytes = [0u8; MAX_SIZE];
    bytes[..ADPCM_SIZE].copy_from_slice(&b[..ADPCM_SIZE]);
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
        WAVE_FORMAT_ADPCM => return adpcm(b),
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
    let mut bytes = [0u8; MAX_SIZE];
    let len = if tag == WAVE_FORMAT_EXTENSIBLE {
        bytes[..EXTENSIBLE_SIZE].copy_from_slice(&b[..EXTENSIBLE_SIZE]);
        bytes[16..18].copy_from_slice(&EXTENSIBLE_CB.to_le_bytes());
        EXTENSIBLE_SIZE
    } else {
        bytes[..16].copy_from_slice(&b[..16]);
        WAVEFORMATEX_SIZE
    };
    Ok(Source { encoding, channels, rate, bits: u32::from(bits), block_align: block, samples_per_block: 1, bytes, len })
}
