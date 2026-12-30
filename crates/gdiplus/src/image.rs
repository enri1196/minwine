//! A bitmap drawn into a rectangle (D1623): the colour of each device pixel,
//! by where its centre is in the bitmap (Learn, `InterpolationMode` and
//! `PixelOffsetMode`). Outside a bitmap that is drawn is its nearest edge
//! (inferred: GDI+ blends with nothing there, which shows as a fading edge);
//! outside a texture brush's, what its `WrapMode` says.

use gdi::xform::Matrix;

use crate::compose::{premultiply, unpremultiply};

/// The colours of the pixels drawn, 0xAARRGGBB with straight alpha.
#[derive(Clone, Debug)]
pub struct Sampler {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
    /// From device pixels to the bitmap's, centres at whole numbers on both.
    pub back: Matrix,
    pub mode: Mode,
    pub outside: Outside,
}

/// What is outside a bitmap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// The nearest edge.
    Edge,
    /// Nothing.
    Clear,
    /// The bitmap again, every second one mirrored across or down.
    Tile { across: bool, down: bool },
}

impl Outside {
    /// Of a `WrapMode` (Learn); `None` for a number that is none.
    pub fn from_raw(v: u32) -> Option<Outside> {
        Some(match v {
            0..=3 => Outside::Tile { across: v & 1 != 0, down: v & 2 != 0 },
            4 => Outside::Clear,
            _ => return None,
        })
    }

    /// Which of `size` pixels in a row or column stands at `i`.
    fn index(self, i: i64, size: u32, mirrored: bool) -> Option<usize> {
        let size = i64::from(size);
        let i = match self {
            Outside::Edge => i.clamp(0, size - 1),
            Outside::Clear => return (0..size).contains(&i).then_some(i as usize),
            Outside::Tile { .. } => {
                let at = i.rem_euclid(size);
                if mirrored && i.div_euclid(size) & 1 != 0 { size - 1 - at } else { at }
            }
        };
        Some(i as usize)
    }
}

/// How a colour between pixels is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Nearest,
    Bilinear,
    /// As bilinear, and the mean of what a pixel covers when the bitmap is
    /// drawn smaller.
    Prefiltered,
}

impl Mode {
    /// Of an `InterpolationMode`. The bicubic ones are bilinear here
    /// (inferred to be near enough: a limit).
    pub fn from_raw(v: u32) -> Mode {
        match v {
            5 => Mode::Nearest,
            2 | 6 | 7 => Mode::Prefiltered,
            _ => Mode::Bilinear,
        }
    }
}

/// How far a sample may be from a pixel's centre and be that pixel.
const HAIR: f64 = 1e-4;
/// The most samples across a pixel that covers many.
const ACROSS: i32 = 16;

impl Sampler {
    fn at(&self, x: i64, y: i64) -> u32 {
        let (across, down) = match self.outside {
            Outside::Tile { across, down } => (across, down),
            _ => (false, false),
        };
        let x = self.outside.index(x, self.width, across);
        let y = self.outside.index(y, self.height, down);
        x.zip(y).map_or(0, |(x, y)| self.pixels[y * self.width as usize + x])
    }

    fn between(&self, u: f64, v: f64) -> u32 {
        let (x, y) = (u.floor(), v.floor());
        let (fx, fy) = (u - x, v - y);
        let (x, y) = (x as i64, y as i64);
        if fx < HAIR && fy < HAIR {
            return self.at(x, y);
        }
        let corners = [
            (self.at(x, y), (1.0 - fx) * (1.0 - fy)),
            (self.at(x + 1, y), fx * (1.0 - fy)),
            (self.at(x, y + 1), (1.0 - fx) * fy),
            (self.at(x + 1, y + 1), fx * fy),
        ];
        mean(corners.into_iter())
    }

    /// The colour of the device pixel (`x`, `y`).
    pub fn colour(&self, x: i32, y: i32) -> u32 {
        let (u, v) = self.back.apply(f64::from(x), f64::from(y));
        if !(u.is_finite() && v.is_finite()) {
            return 0;
        }
        match self.mode {
            Mode::Nearest => self.at((u + 0.5).floor() as i64, (v + 0.5).floor() as i64),
            Mode::Bilinear => self.between(u, v),
            Mode::Prefiltered => {
                let b = &self.back;
                let across = |a: f64, b: f64| (a.hypot(b).ceil() as i32).clamp(1, ACROSS);
                let (nx, ny) = (across(b.m11, b.m12), across(b.m21, b.m22));
                if nx == 1 && ny == 1 {
                    return self.between(u, v);
                }
                let part = |i: i32, n: i32| (f64::from(i) + 0.5) / f64::from(n) - 0.5;
                let one = |i: i32, j: i32| {
                    let (dx, dy) = (part(i, nx), part(j, ny));
                    (self.between(u + dx * b.m11 + dy * b.m21, v + dx * b.m12 + dy * b.m22), 1.0)
                };
                mean((0..ny).flat_map(|j| (0..nx).map(move |i| (i, j))).map(|(i, j)| one(i, j)))
            }
        }
    }
}

/// The mean of colours by their weights, each by its alpha too.
fn mean(colours: impl Iterator<Item = (u32, f64)>) -> u32 {
    let (mut sums, mut all) = ([0.0; 4], 0.0);
    for (c, w) in colours {
        for (s, b) in sums.iter_mut().zip(premultiply(c).to_le_bytes()) {
            *s += f64::from(b) * w;
        }
        all += w;
    }
    unpremultiply(u32::from_le_bytes(sums.map(|s| (s / all + 0.5) as u8)))
}

#[cfg(test)]
mod tests;
