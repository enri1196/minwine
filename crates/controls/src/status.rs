//! The status bar's layout (D440): its height, its parts' rectangles from
//! SB_SETPARTS' right edges, the tab-separated text's three alignments and
//! the size grip.
//!
//! Learn: SB_SETPARTS takes right edges, -1 extending a part to the
//! window's edge, at most 256 parts; SB_SETMINHEIGHT's height is the given
//! one plus twice the vertical border; SB_SETTEXT's tabs centre the text
//! after the first and right-align the text after the second.

use crate::theme::Rect;

pub const SBARS_SIZEGRIP: u32 = 0x100;
pub const SBARS_TOOLTIPS: u32 = 0x800;
pub const SBT_NOBORDERS: u32 = 0x100;
pub const SBT_POPOUT: u32 = 0x200;
pub const SBT_RTLREADING: u32 = 0x400;
pub const SBT_NOTABPARSING: u32 = 0x800;
pub const SBT_OWNERDRAW: u32 = 0x1000;
/// SB_SETTEXT's simple-mode part.
pub const SB_SIMPLEID: u32 = 0xFF;
pub const MAX_PARTS: usize = 256;

/// SB_GETBORDERS: the horizontal border, the vertical border and the gap
/// between parts (the classic look's).
pub const BORDERS: [i32; 3] = [0, 2, 2];
/// The space the text keeps from a part's edge (inside its 1-pixel 3D
/// border).
pub const TEXT_MARGIN: i32 = 3;

/// The window height for font height `text` and SB_SETMINHEIGHT `min`: the
/// text and its 3D border, or the minimum, plus twice the vertical border.
pub fn height(text: i32, min: i32) -> i32 {
    (text + 2 * TEXT_MARGIN.min(2)).max(min) + 2 * BORDERS[1]
}

/// The size grip's side: the bar's height less its top border.
pub fn grip(height: i32) -> i32 {
    (height - BORDERS[1]).max(0)
}

/// Part `i` of the parts' right edges `edge(k)`, `n` of them, in a client
/// `width` by `height`: from the previous part's edge and the gap to its
/// own edge, -1 (or an edge past the window) the window's right. A simple
/// bar's one part is the whole width.
pub fn part(width: i32, height: i32, n: usize, edge: &dyn Fn(usize) -> i32, i: usize) -> Rect {
    let (t, b) = (BORDERS[1], height);
    if n == 0 {
        return Rect { l: BORDERS[0], t, r: width - BORDERS[0], b };
    }
    let right = |k: usize| {
        let e = edge(k);
        if e < 0 || e > width { width } else { e }
    };
    let l = if i == 0 { BORDERS[0] } else { (right(i - 1) + BORDERS[2]).min(width) };
    Rect { l, t, r: right(i).max(l), b }
}

/// The three runs of a part's text: before the first tab (left-aligned),
/// between the first and the second (centred) and after the second
/// (right-aligned), as index ranges of `text`. With SBT_NOTABPARSING the
/// whole text is the first run. The units come one by one, as comctl32
/// copies them out of its heap copy, and are read only up to the second
/// tab.
pub fn runs<I>(text: I, parse: bool) -> [(usize, usize); 3]
where
    I: IntoIterator<Item = u16>,
    I::IntoIter: ExactSizeIterator,
{
    let text = text.into_iter();
    let n = text.len();
    if !parse {
        return [(0, n), (n, n), (n, n)];
    }
    let mut tabs = text.enumerate().filter(|&(_, c)| c == 9).map(|(i, _)| i);
    let Some(a) = tabs.next() else { return [(0, n), (n, n), (n, n)] };
    let second = tabs.next();
    match second {
        None => [(0, a), (a + 1, n), (n, n)],
        Some(b) => [(0, a), (a + 1, b), (b + 1, n)],
    }
}

/// Whether point (`x`, `y`) is on the size grip of a `width` by `height`
/// client.
pub fn on_grip(width: i32, height: i32, x: i32, y: i32) -> bool {
    let g = grip(height);
    x >= width - g && x < width && y >= height - g && y < height
}

/// The part under `x`, for `n` parts (simple: part 0), or `None`.
pub fn part_at(width: i32, height: i32, n: usize, edge: &dyn Fn(usize) -> i32, x: i32) -> Option<usize> {
    if n == 0 {
        return Some(0);
    }
    (0..n).find(|&i| {
        let r = part(width, height, n, edge, i);
        x >= r.l && x < r.r
    })
}
