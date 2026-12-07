//! One line of a string placed by a StringFormat (D744). The shaping and
//! the advances are `crates/text`'s; this decides what is drawn and where.
//!
//! - The line is the font's height plus its external leading (inferred).
//! - The generic default format pads each line by one sixth of the em on
//!   each side (inferred: Learn does not state GDI+'s padding).
//! - Alignment and LineAlignment place the line in the layout rectangle
//!   (Learn, `StringAlignment`); a rectangle of zero width or height
//!   places it by its corner on that axis.
//! - Trimming (Learn, `StringTrimming`) fits a line wider than the
//!   rectangle less its padding: Character and Word drop what does not
//!   fit, the ellipsis kinds put "…" after the longest prefix that fits
//!   with it, at a character (EllipsisCharacter, EllipsisPath) or a word
//!   (EllipsisWord); None keeps everything, clipped.
//! - Text that needs a second line, and right-to-left or vertical text,
//!   is refused (`limit gdiplus-multiline`, `gdiplus-text-direction`).

/// `StringFormatFlags` minwine reads (Learn).
pub mod flags {
    pub const DIRECTION_RIGHT_TO_LEFT: u32 = 0x0001;
    pub const DIRECTION_VERTICAL: u32 = 0x0002;
    pub const NO_WRAP: u32 = 0x1000;
    pub const NO_CLIP: u32 = 0x4000;
}

/// `StringTrimming` (Learn).
pub mod trimming {
    pub const NONE: u32 = 0;
    pub const CHARACTER: u32 = 1;
    pub const WORD: u32 = 2;
    pub const ELLIPSIS_CHARACTER: u32 = 3;
    pub const ELLIPSIS_WORD: u32 = 4;
    pub const ELLIPSIS_PATH: u32 = 5;
}

/// "…", U+2026.
pub const ELLIPSIS: u16 = 0x2026;

/// A StringFormat's layout settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Format {
    pub flags: u32,
    /// `StringAlignment`: Near 0, Center 1, Far 2.
    pub align: u32,
    pub line_align: u32,
    pub trimming: u32,
}

/// What a string needs that minwine does not lay out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// More than one line.
    MultiLine,
    /// Right-to-left or vertical text.
    Direction,
}

/// The line as drawn: the first `keep` units, then "…" when `ellipsis`,
/// its cell's top-left at (`x`, `y`), and the rectangle it is clipped to
/// (left, top, right, bottom) unless NoClip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub keep: usize,
    pub ellipsis: bool,
    pub x: f64,
    pub y: f64,
    pub clip: Option<(f64, f64, f64, f64)>,
}

/// The measures of a string in its font, in device pixels: `extents[i]`
/// is where unit `i` ends from the start, `width` the whole, the
/// ellipsis' width, the em and the line's height.
#[derive(Clone, Copy, Debug)]
pub struct Measures<'a> {
    pub extents: &'a [i32],
    pub width: i32,
    pub ellipsis: i32,
    pub em: f64,
    pub line: f64,
}

fn is_space(u: u16) -> bool {
    matches!(u, 0x20 | 0x09 | 0xA0 | 0x3000)
}

fn is_high_surrogate(u: u16) -> bool {
    (0xD800..0xDC00).contains(&u)
}

/// The width of the first `n` units.
fn extent(m: &Measures, n: usize) -> f64 {
    if n == 0 { 0.0 } else { f64::from(m.extents.get(n - 1).copied().unwrap_or(m.width)) }
}

/// The longest prefix of at most `avail` pixels, not splitting a surrogate
/// pair; at a word's end when `word` and one exists.
fn prefix(units: &[u16], m: &Measures, avail: f64, word: bool) -> usize {
    let mut n = 0;
    for k in 1..=units.len() {
        if extent(m, k) > avail {
            break;
        }
        if k < units.len() && is_high_surrogate(units[k - 1]) {
            continue;
        }
        n = k;
    }
    if word {
        // Back to the end of a word: before a space, or the whole.
        if let Some(w) = (1..=n).rev().find(|&k| k == units.len() || is_space(units[k])) {
            return w;
        }
    }
    n
}

/// Lay out `units` in `rect` (x, y, width, height, device pixels).
pub fn line(units: &[u16], m: &Measures, rect: (f64, f64, f64, f64), f: Format) -> Result<Line, Refused> {
    if units.iter().any(|&u| matches!(u, 0x0A | 0x0D | 0x2028 | 0x2029)) {
        return Err(Refused::MultiLine);
    }
    if f.flags & (flags::DIRECTION_RIGHT_TO_LEFT | flags::DIRECTION_VERTICAL) != 0 {
        return Err(Refused::Direction);
    }
    let (rx, ry, rw, rh) = rect;
    let pad = m.em / 6.0;
    let mut keep = units.len();
    let mut ellipsis = false;
    let mut drawn = f64::from(m.width);
    if rw > 0.0 {
        let avail = (rw - 2.0 * pad).max(0.0);
        if drawn > avail {
            if f.flags & flags::NO_WRAP == 0 {
                return Err(Refused::MultiLine);
            }
            match f.trimming {
                trimming::CHARACTER => keep = prefix(units, m, avail, false),
                trimming::WORD => keep = prefix(units, m, avail, true),
                trimming::ELLIPSIS_CHARACTER | trimming::ELLIPSIS_PATH | trimming::ELLIPSIS_WORD => {
                    let word = f.trimming == trimming::ELLIPSIS_WORD;
                    keep = prefix(units, m, (avail - f64::from(m.ellipsis)).max(0.0), word);
                    while keep > 0 && is_space(units[keep - 1]) {
                        keep -= 1;
                    }
                    ellipsis = true;
                }
                _ => {}
            }
            if keep < units.len() || ellipsis {
                drawn = extent(m, keep) + if ellipsis { f64::from(m.ellipsis) } else { 0.0 };
            }
        }
    }
    let x = if rw > 0.0 {
        match f.align {
            1 => rx + (rw - drawn) / 2.0,
            2 => rx + rw - pad - drawn,
            _ => rx + pad,
        }
    } else {
        match f.align {
            1 => rx - drawn / 2.0,
            2 => rx - pad - drawn,
            _ => rx + pad,
        }
    };
    let y = if rh > 0.0 {
        match f.line_align {
            1 => ry + (rh - m.line) / 2.0,
            2 => ry + rh - m.line,
            _ => ry,
        }
    } else {
        match f.line_align {
            1 => ry - m.line / 2.0,
            2 => ry - m.line,
            _ => ry,
        }
    };
    let clip = (f.flags & flags::NO_CLIP == 0 && rw > 0.0 && rh > 0.0).then_some((rx, ry, rx + rw, ry + rh));
    Ok(Line { keep, ellipsis, x, y, clip })
}

#[cfg(test)]
mod tests;
