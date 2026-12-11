//! The mixer: a playing buffer's position, the source frames a pass reads,
//! the channel matrix, and the resampling mix into the endpoint's float
//! frames.
//!
//! **Position.** A buffer's mixer position is a frame number with a
//! 32-bit fraction; each output frame advances it by the step, the
//! buffer's frequency over the endpoint's rate, so `SetFrequency` resamples.
//! A sample between two frames is interpolated linearly. A looping buffer
//! wraps at its end; a one-shot buffer stops there, its position back at 0
//! (inferred: where Windows leaves the play cursor of a buffer that played
//! to its end).
//!
//! **Channels** (inferred; no native run of DirectSound is on file). A
//! buffer's channels take the default layouts of `WAVEFORMATEXTENSIBLE`'s
//! page for a format without a mask: 1 front centre, 2 front left and
//! right, 3 adds the centre, 4 the back pair, 5 centre and back pair, 6
//! 5.1, 7 adds the back centre to 5.1, 8 7.1 with side pair. A channel the
//! endpoint has plays there; others fold: the centre into left and right
//! at -3 dB, a back channel into the side one or the front one of its side
//! at -3 dB (and a side into the back), the back centre into both back or
//! front channels, left and right into a mono endpoint's centre at -3 dB;
//! the LFE is dropped where the endpoint has none. A mono buffer plays at
//! full volume in front left and right, as its pan of 0 says ("both
//! channels are at full volume", `SetPan`'s page).
//!
//! **Pan** attenuates the left-side outputs (front, back and side left) or
//! the right-side ones; **volume** every output.

use crate::format::{MAX_CHANNELS, Sample};

/// The most endpoint channels the mixer fills; an endpoint with more gets
/// a stream of 8 and WASAPI's conversion.
pub const MAX_OUT: usize = 8;
/// The fraction's bits in a position and a step.
pub const FRAC_BITS: u32 = 32;
const FRAC_MASK: u64 = (1 << FRAC_BITS) - 1;
const MINUS_3DB: f32 = core::f32::consts::FRAC_1_SQRT_2;

/// The step of a buffer of frequency `freq` mixed at `out_rate`.
pub fn step(freq: u32, out_rate: u32) -> u64 {
    if out_rate == 0 { 0 } else { (u64::from(freq) << FRAC_BITS) / u64::from(out_rate) }
}

/// Source frames `out` endpoint frames take at `step`, rounded down: the
/// frames still queued at the endpoint, as the buffer's own frames.
pub fn source_frames(out: u32, step: u64) -> u32 {
    ((u64::from(out) * step) >> FRAC_BITS).min(u64::from(u32::MAX)) as u32
}

/// A buffer's mixer position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voice {
    /// The frame, with a 32-bit fraction.
    pub pos: u64,
    /// The buffer's frames.
    pub frames: u32,
    pub looping: bool,
}

impl Voice {
    pub const fn new(frames: u32) -> Voice {
        Voice { pos: 0, frames, looping: false }
    }

    /// The frame the position is in.
    pub const fn frame(&self) -> u32 {
        (self.pos >> FRAC_BITS) as u32
    }

    /// Start at frame `f`.
    pub fn set_frame(&mut self, f: u32) {
        self.pos = u64::from(f.min(self.frames.saturating_sub(1))) << FRAC_BITS;
    }

    /// The frames, from [`frame`](Self::frame) on, that `n` output frames at
    /// `step` read: those the positions fall in, and the next one, which
    /// the interpolation reads too.
    pub fn span(&self, step: u64, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        let last = self.pos + step * (n as u64 - 1);
        ((last >> FRAC_BITS) - (self.pos >> FRAC_BITS)) as usize + 2
    }
}

/// A speaker position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Speaker {
    L,
    R,
    C,
    Lfe,
    Bl,
    Br,
    Sl,
    Sr,
    Bc,
}

use Speaker::*;

/// The default layout of `n` channels (see the module docs).
fn layout(n: usize) -> &'static [Speaker] {
    match n {
        1 => &[C],
        2 => &[L, R],
        3 => &[L, R, C],
        4 => &[L, R, Bl, Br],
        5 => &[L, R, C, Bl, Br],
        6 => &[L, R, C, Lfe, Bl, Br],
        7 => &[L, R, C, Lfe, Bl, Br, Bc],
        8 => &[L, R, C, Lfe, Bl, Br, Sl, Sr],
        _ => &[],
    }
}

/// Where a speaker the endpoint lacks folds to.
fn fold(s: Speaker) -> &'static [(Speaker, f32)] {
    match s {
        L | R => &[(C, MINUS_3DB)],
        C => &[(L, MINUS_3DB), (R, MINUS_3DB)],
        Lfe => &[],
        Bl => &[(Sl, 1.0), (L, MINUS_3DB)],
        Br => &[(Sr, 1.0), (R, MINUS_3DB)],
        Sl => &[(Bl, 1.0), (L, MINUS_3DB)],
        Sr => &[(Br, 1.0), (R, MINUS_3DB)],
        Bc => &[(Bl, MINUS_3DB), (Br, MINUS_3DB)],
    }
}

/// Add `s` at amplitude `g` to `row`, folding it where `out` lacks it.
fn place(s: Speaker, g: f32, out: &[Speaker], row: &mut [f32; MAX_OUT], depth: u32) {
    if let Some(i) = out.iter().position(|&o| o == s) {
        row[i] += g;
        return;
    }
    if depth == 0 {
        return;
    }
    let targets = fold(s);
    // A back or side channel goes to its pair if the endpoint has it, else
    // to the front; the back centre to both backs, else both fronts at -6 dB.
    match s {
        Bl | Br | Sl | Sr => {
            let (pair, g2) = targets[0];
            if out.contains(&pair) {
                place(pair, g * g2, out, row, depth - 1);
            } else {
                let (front, g3) = targets[1];
                place(front, g * g3, out, row, depth - 1);
            }
        }
        Bc if !out.contains(&Bl) => {
            place(L, g * 0.5, out, row, depth - 1);
            place(R, g * 0.5, out, row, depth - 1);
        }
        _ => {
            for &(t, g2) in targets {
                place(t, g * g2, out, row, depth - 1);
            }
        }
    }
}

/// The amplitudes from each buffer channel to each endpoint channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub m: [[f32; MAX_OUT]; MAX_CHANNELS],
}

/// The matrix of a buffer of `src` channels on an endpoint of `out`, at
/// amplitude `volume` and the left and right amplitudes `pan`.
pub fn matrix(src: usize, out: usize, volume: f32, pan: (f32, f32)) -> Matrix {
    let mut m = [[0.0f32; MAX_OUT]; MAX_CHANNELS];
    let outs = layout(out.min(MAX_OUT));
    let ins = layout(src.min(MAX_CHANNELS));
    for (row, &s) in m.iter_mut().zip(ins) {
        if s == C && ins.len() == 1 && outs.contains(&L) && outs.contains(&R) {
            // A mono buffer: full volume left and right.
            place(L, 1.0, outs, row, 0);
            place(R, 1.0, outs, row, 0);
        } else {
            place(s, 1.0, outs, row, 3);
        }
    }
    for (o, &sp) in outs.iter().enumerate() {
        let side = match sp {
            L | Bl | Sl => pan.0,
            R | Br | Sr => pan.1,
            _ => 1.0,
        };
        for row in &mut m {
            row[o] *= side * volume;
        }
    }
    Matrix { m }
}

/// What [`render`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rendered {
    /// The output frames mixed.
    pub frames: usize,
    /// A one-shot buffer reached its end (its position is back at 0).
    pub ended: bool,
}

/// A buffer's samples, as [`render`] reads them.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub sample: Sample,
    pub channels: usize,
    pub block: usize,
    /// [`Voice::span`] frames from the voice's frame on: wrapped to the
    /// buffer's start for a looping buffer, silence past a one-shot
    /// buffer's end.
    pub bytes: &'a [u8],
}

/// Mix the voice into `out`'s frames of `out_ch` channels, adding to what
/// is there, and advance it.
pub fn render(v: &mut Voice, step: u64, src: &Source<'_>, m: &Matrix, out: &mut [f32], out_ch: usize) -> Rendered {
    let n = out.len().checked_div(out_ch).unwrap_or(0);
    let end = u64::from(v.frames) << FRAC_BITS;
    let base = v.pos >> FRAC_BITS;
    let width = src.sample.bytes();
    let channels = src.channels.min(MAX_CHANNELS);
    let mut p = v.pos;
    let mut done = 0;
    let mut ended = false;
    while done < n {
        if !v.looping && p >= end {
            ended = true;
            break;
        }
        let a = ((p >> FRAC_BITS) - base) as usize * src.block;
        let b = a + src.block;
        if b + src.block > src.bytes.len() {
            break;
        }
        let frac = (p & FRAC_MASK) as f32 * (1.0 / 4_294_967_296.0);
        let frame = &mut out[done * out_ch..(done + 1) * out_ch];
        for (c, row) in m.m.iter().enumerate().take(channels) {
            let s0 = src.sample.read(src.bytes, a + c * width);
            let s1 = src.sample.read(src.bytes, b + c * width);
            let s = s0 + (s1 - s0) * frac;
            for (o, g) in frame.iter_mut().zip(row) {
                *o += s * g;
            }
        }
        p += step;
        done += 1;
    }
    if !v.looping && p >= end {
        ended = true;
    }
    v.pos = if ended {
        0
    } else if v.looping && end != 0 {
        p % end
    } else {
        p
    };
    Rendered { frames: done, ended }
}
