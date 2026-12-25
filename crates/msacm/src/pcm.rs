//! The PCM converter: 8 and 16 bits, one and two channels, any two rates.
//!
//! Rates are converted by linear interpolation between neighbouring
//! frames. The converter keeps the last frame of a buffer, so a sound cut
//! into buffers comes out as the whole one does; a frame that needs its
//! successor waits for the next buffer, or for `ACM_STREAMCONVERTF_END`.
//! How Windows' own converter filters is not documented. Two channels become
//! one as their sum, cut to the range, which is what Windows' does.

use nt_types::abi::WaveFormatEx;

pub const WAVE_FORMAT_PCM: u16 = 1;
/// The highest rate taken, so that every product here fits 64 bits.
const MAX_RATE: u32 = 1 << 24;

/// A PCM format the converter reads and writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pcm {
    pub channels: u32,
    pub rate: u32,
    pub bits: u32,
}

impl Pcm {
    pub fn new(channels: u32, rate: u32, bits: u32) -> Option<Pcm> {
        let known = matches!(channels, 1 | 2) && matches!(bits, 8 | 16) && (1..=MAX_RATE).contains(&rate);
        known.then_some(Pcm { channels, rate, bits })
    }

    /// The PCM format `f` describes; `None` for another format, or a block
    /// size that is not its own.
    pub fn of(f: &WaveFormatEx) -> Option<Pcm> {
        let p = Pcm::new(f.channels.into(), f.samples_per_sec, f.bits_per_sample.into())?;
        (f.format_tag == WAVE_FORMAT_PCM && u32::from(f.block_align) == p.frame()).then_some(p)
    }

    /// Bytes per frame, `nBlockAlign`.
    pub fn frame(&self) -> u32 {
        self.channels * self.bits / 8
    }

    pub fn format(&self) -> WaveFormatEx {
        WaveFormatEx {
            format_tag: WAVE_FORMAT_PCM,
            channels: self.channels as u16,
            samples_per_sec: self.rate,
            avg_bytes_per_sec: self.rate * self.frame(),
            block_align: self.frame() as u16,
            bits_per_sample: self.bits as u16,
            cb_size: 0,
        }
    }
}

/// `acmStreamSize`: the destination bytes that hold `n` source bytes
/// (rounded up), or for `backwards` the source bytes that fit `n`
/// destination bytes (rounded down). `None`: less than one frame, or more
/// than a `DWORD`.
pub fn size(src: Pcm, dst: Pcm, n: u32, backwards: bool) -> Option<u32> {
    let (from, to) = if backwards { (dst, src) } else { (src, dst) };
    let product = u64::from(n / from.frame()) * u64::from(to.rate);
    let frames = if backwards { product / u64::from(from.rate) } else { product.div_ceil(u64::from(from.rate)) };
    let bytes = frames * u64::from(to.frame());
    u32::try_from(bytes).ok().filter(|&b| b != 0)
}

/// An open conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Converter {
    src: Pcm,
    dst: Pcm,
    /// The next output frame's place, in 1/`dst.rate` of a source frame
    /// from the next buffer's first one; below 0 it lies after `last`.
    at: i64,
    /// The last source frame, for both channels.
    last: [i16; 2],
}

impl Converter {
    pub fn new(src: Pcm, dst: Pcm) -> Converter {
        Converter { src, dst, at: 0, last: [0; 2] }
    }

    pub fn formats(&self) -> (Pcm, Pcm) {
        (self.src, self.dst)
    }

    /// Begin a sound: `ACM_STREAMCONVERTF_START` and `acmStreamReset`.
    pub fn reset(&mut self) {
        self.at = 0;
        self.last = [0; 2];
    }

    /// Convert whole frames of the `src_len` bytes `read` gives into the
    /// `dst_len` bytes `write` takes: the bytes used of each. `end`: no
    /// buffer follows, so the last frame needs no successor.
    pub fn convert(
        &mut self,
        src_len: u32,
        dst_len: u32,
        end: bool,
        read: impl Fn(u32) -> u8,
        mut write: impl FnMut(u32, u8),
    ) -> (u32, u32) {
        let (src, dst) = (self.src, self.dst);
        let (n, room) = (i64::from(src_len / src.frame()), dst_len / dst.frame());
        let step = i64::from(src.rate);
        let unit = i64::from(dst.rate);
        let last = self.last;
        // Source frame `i` as two channels; the one before the buffer is
        // `last`.
        let frame = |i: i64| -> [i16; 2] {
            if i < 0 {
                return last;
            }
            let sample = |c: u32| {
                let at = i as u32 * src.frame() + c * src.bits / 8;
                if src.bits == 8 {
                    (i16::from(read(at)) - 128) << 8
                } else {
                    i16::from_le_bytes([read(at), read(at + 1)])
                }
            };
            let left = sample(0);
            [left, if src.channels == 2 { sample(1) } else { left }]
        };
        let mut done = 0;
        while done < room {
            let (i, part) = (self.at.div_euclid(unit), self.at.rem_euclid(unit));
            if i >= n || (part != 0 && i + 1 >= n && !end) {
                break;
            }
            let mut out = frame(i);
            if part != 0 && i + 1 < n {
                let next = frame(i + 1);
                for (a, b) in out.iter_mut().zip(next) {
                    let (from, to) = (i64::from(*a), i64::from(b));
                    *a = (from + ((to - from) * part).div_euclid(unit)) as i16;
                }
            }
            if dst.channels < src.channels {
                out[0] = out[0].saturating_add(out[1]);
            }
            for (c, s) in out.into_iter().take(dst.channels as usize).enumerate() {
                let at = done * dst.frame() + c as u32 * dst.bits / 8;
                if dst.bits == 8 {
                    write(at, ((i32::from(s) >> 8) + 128) as u8);
                } else {
                    let [a, b] = s.to_le_bytes();
                    write(at, a);
                    write(at + 1, b);
                }
            }
            self.at += step;
            done += 1;
        }
        // The frames before the next output's successor are used: all of
        // them, unless the destination is full.
        let used = if end && done < room { n } else { (self.at.div_euclid(unit) + 1).clamp(0, n) };
        if used > 0 {
            self.last = frame(used - 1);
            self.at -= used * unit;
        }
        (used as u32 * src.frame(), done * dst.frame())
    }
}
