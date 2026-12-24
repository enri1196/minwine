//! The tone of kernel32's `Beep` (D1122): 16-bit samples of a square wave,
//! the PC speaker's shape (inferred; Windows documents "simple tones" only),
//! at a quarter of full scale.

/// The sampling rate the tone is made for.
pub const RATE: u32 = 48_000;
const LEVEL: i16 = 0x2000;

/// A square wave of one frequency; an iterator over its samples.
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    frequency: u32,
    phase: u32,
}

impl Tone {
    /// `frequency` in hertz. Above half the sampling rate, past hearing,
    /// the tone is silence.
    pub fn new(frequency: u32) -> Tone {
        Tone { frequency, phase: 0 }
    }
}

impl Iterator for Tone {
    type Item = i16;

    fn next(&mut self) -> Option<i16> {
        if self.frequency >= RATE / 2 {
            return Some(0);
        }
        let high = 2 * self.phase < RATE;
        self.phase = (self.phase + self.frequency) % RATE;
        Some(if high { LEVEL } else { -LEVEL })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;

    #[test]
    fn a_tone_has_its_frequency() {
        for f in [37, 440, 750, 12_345] {
            let s: std::vec::Vec<i16> = Tone::new(f).take(RATE as usize + 1).collect();
            let rises = s.windows(2).filter(|w| w[0] < 0 && w[1] > 0).count();
            assert_eq!(rises as u32, f, "one rise a period");
        }
        assert!(Tone::new(32_767).take(100).all(|s| s == 0));
    }
}
