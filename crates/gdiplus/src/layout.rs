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

/// `HotkeyPrefix` (Learn): what an ampersand is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hotkey {
    /// A character as any.
    #[default]
    None,
    /// The next character is underlined, two are one.
    Show,
    /// As Show, without the line.
    Hide,
}

/// `units` as they are drawn, and which of them has the line under it.
pub fn hotkeys(units: &[u16], how: Hotkey) -> (Vec<u16>, Option<usize>) {
    const AMPERSAND: u16 = 0x26;
    if how == Hotkey::None {
        return (units.to_vec(), None);
    }
    let (mut out, mut under) = (Vec::with_capacity(units.len()), None);
    let mut rest = units.iter().copied();
    while let Some(u) = rest.next() {
        if u != AMPERSAND {
            out.push(u);
        } else if let Some(next) = rest.next() {
            // The last one that is marked has the line (inferred).
            if next != AMPERSAND && how == Hotkey::Show {
                under = Some(out.len());
            }
            out.push(next);
        }
    }
    (out, under)
}

/// A line of a [`Block`]: `units[start..start + line.keep]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub start: usize,
    pub line: Line,
    /// How wide it is, the ellipsis with it.
    pub width: f64,
}

/// A string laid out (D1623).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub rows: Vec<Row>,
    /// Its bounds with the margins (left, top, width, height), and how many
    /// units there is room for.
    pub bounds: (f64, f64, f64, f64),
    pub units: usize,
}

/// More [`flags`] (Learn, `StringFormatFlags`).
const MEASURE_TRAILING_SPACES: u32 = 0x0800;
const LINE_LIMIT: u32 = 0x2000;

/// The lines of `units` in `rect` (D1623). A line ends at a line break, or,
/// without NoWrap, before the first word that does not fit, or within a word
/// that is wider than the rectangle (Learn, `StringFormatFlagsNoWrap`). Lines
/// that would start below the rectangle are left out, with LineLimit those too
/// that would end below it. The last line that is there is trimmed if text is
/// left. One line is placed as [`line`] places it.
pub fn block(units: &[u16], m: &Measures, rect: (f64, f64, f64, f64), f: Format) -> Result<Block, Refused> {
    let (rx, ry, rw, rh) = rect;
    let pad = m.em / 6.0;
    let avail = if rw > 0.0 { (rw - 2.0 * pad).max(0.0) } else { f64::INFINITY };
    let room = |n: usize| {
        let (top, end) = (n as f64 * m.line, (n + 1) as f64 * m.line);
        n == 0 || rh <= 0.0 || if f.flags & LINE_LIMIT != 0 { end <= rh } else { top < rh }
    };
    // The lines as (start, end, where the next starts).
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    let mut at = 0;
    while at < units.len() && room(spans.len()) {
        let rest = &units[at..];
        let stop = rest.iter().position(|u| matches!(u, 0x0A | 0x0D | 0x2028 | 0x2029)).unwrap_or(rest.len());
        let after = match rest.get(stop..) {
            Some([0x0D, 0x0A, ..]) => stop + 2,
            Some([_, ..]) => stop + 1,
            _ => stop,
        };
        let (text, base) = (&rest[..stop], extent(m, at));
        let spaces = |n: usize| text[..n].iter().rev().take_while(|&&u| is_space(u)).count();
        let wide = |n: usize| extent(m, at + n) - base;
        if f.flags & flags::NO_WRAP != 0 || wide(stop - spaces(stop)) <= avail {
            spans.push((at, at + stop, at + after));
            at += after;
            continue;
        }
        // The last break before which everything fits; spaces may hang over.
        let breaks = (1..stop).filter(|&n| is_space(text[n - 1]) && !is_space(text[n]));
        let word = breaks.take_while(|&n| wide(n - spaces(n)) <= avail).last();
        let next = word.unwrap_or_else(|| {
            let fits = (1..=stop).take_while(|&n| wide(n) <= avail).last().unwrap_or(1);
            let pair = is_high_surrogate(text[fits - 1]);
            if !pair {
                fits
            } else if fits > 1 {
                fits - 1
            } else {
                (fits + 1).min(stop)
            }
        });
        spans.push((at, at + next, at + next));
        at += next;
    }
    let total = spans.len() as f64 * m.line;
    let top = match (f.line_align, rh > 0.0) {
        (1, true) => ry + (rh - total) / 2.0,
        (2, true) => ry + rh - total,
        (1, false) => ry - total / 2.0,
        (2, false) => ry - total,
        _ => ry,
    };
    let clip = (f.flags & flags::NO_CLIP == 0 && rw > 0.0 && rh > 0.0).then_some((rx, ry, rx + rw, ry + rh));
    let mut out = Block::default();
    let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
    for (i, &(start, end, next)) in spans.iter().enumerate() {
        // The last line there is room for holds all that is left of its
        // paragraph, to be trimmed.
        let cut = i + 1 == spans.len() && at < units.len() && next == end && f.flags & flags::NO_WRAP == 0;
        let ellipsis = matches!(f.trimming, trimming::ELLIPSIS_CHARACTER..=trimming::ELLIPSIS_PATH);
        let end = if cut && ellipsis {
            let more = units[end..].iter().position(|u| matches!(u, 0x0A | 0x0D | 0x2028 | 0x2029));
            more.map_or(units.len(), |n| end + n)
        } else {
            end
        };
        let hang = units[start..end].iter().rev().take_while(|&&u| is_space(u)).count();
        let kept = if f.flags & MEASURE_TRAILING_SPACES != 0 || next == start { end } else { end - hang };
        let base = extent(m, start);
        let extents: Vec<i32> = m.extents[start..kept].iter().map(|&e| e - base as i32).collect();
        let own = Measures { extents: &extents, width: extents.last().copied().unwrap_or(0), ..*m };
        let one = Format { flags: f.flags | flags::NO_WRAP, line_align: 0, ..f };
        let mut l = line(&units[start..kept], &own, (rx, top + i as f64 * m.line, rw, 0.0), one)?;
        l.clip = clip;
        let width = extent(&own, l.keep) + if l.ellipsis { f64::from(m.ellipsis) } else { 0.0 };
        (left, right) = (left.min(l.x - pad), right.max(l.x + width + pad));
        out.units = if l.keep == kept - start { next.max(end) } else { start + l.keep };
        out.rows.push(Row { start, line: l, width });
    }
    if out.rows.is_empty() {
        return Ok(Block { bounds: (rx, ry, 0.0, 0.0), ..out });
    }
    let width = if rw > 0.0 { (right - left).min(rw) } else { right - left };
    let height = if rh > 0.0 && f.flags & flags::NO_CLIP == 0 { total.min(rh) } else { total };
    out.bounds = (left, top.max(if rh > 0.0 { ry } else { top }), width, height);
    Ok(out)
}

#[cfg(test)]
mod tests;
