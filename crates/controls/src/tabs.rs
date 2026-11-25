//! The tab control's layout (D440): where each tab sits for the TCS_*
//! styles, the rows of a multi-line control, the scrolled single line,
//! the display area TCM_ADJUSTRECT answers and hit testing.
//!
//! Learn documents the styles and messages; the pixel metrics (margins,
//! the selected tab's 2 extra pixels, the buttons' gap) are not
//! documented and follow the classic look.

use crate::theme::Rect;

pub const TCS_BOTTOM: u32 = 0x2;
pub const TCS_FLATBUTTONS: u32 = 0x8;
pub const TCS_FORCEICONLEFT: u32 = 0x10;
pub const TCS_FORCELABELLEFT: u32 = 0x20;
pub const TCS_HOTTRACK: u32 = 0x40;
pub const TCS_VERTICAL: u32 = 0x80;
pub const TCS_BUTTONS: u32 = 0x100;
pub const TCS_MULTILINE: u32 = 0x200;
pub const TCS_FIXEDWIDTH: u32 = 0x400;
pub const TCS_RAGGEDRIGHT: u32 = 0x800;
pub const TCS_FOCUSONBUTTONDOWN: u32 = 0x1000;
pub const TCS_OWNERDRAWFIXED: u32 = 0x2000;
pub const TCS_TOOLTIPS: u32 = 0x4000;
pub const TCS_FOCUSNEVER: u32 = 0x8000;

/// TCHITTESTINFO.flags.
pub const TCHT_NOWHERE: u32 = 1;
pub const TCHT_ONITEMICON: u32 = 2;
pub const TCHT_ONITEMLABEL: u32 = 4;

/// The tabs' edge: room for the selected tab, which is 2 pixels larger on
/// each side but the panel's.
pub const EDGE: i32 = 2;
/// The gap between two TCS_BUTTONS buttons.
pub const BUTTON_GAP: i32 = 3;
/// The gap between a tab's icon and its label.
pub const ICON_GAP: i32 = 3;
/// The default padding (TCM_SETPADDING), horizontal and vertical.
pub const PADDING: (i32, i32) = (6, 3);
/// The default minimum width of a tab (TCM_SETMINTABWIDTH -1).
pub const MIN_WIDTH: i32 = 42;

/// What the layout needs to know of the control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    /// The client area.
    pub width: i32,
    pub height: i32,
    pub style: u32,
    /// A row's height (a tab's height).
    pub tab_height: i32,
    /// TCM_SETITEMSIZE's width under TCS_FIXEDWIDTH (0: the label's).
    pub fixed_width: i32,
    /// TCM_SETMINTABWIDTH.
    pub min_width: i32,
    /// The first tab shown by a scrolled single line.
    pub first: usize,
    /// One scroll arrow's width.
    pub arrow: i32,
}

/// What the layout found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    pub rows: u32,
    /// A single line too long for the control: the scroll arrows show.
    pub scroll: bool,
    /// The first tab shown (0 unless scrolling).
    pub first: usize,
}

/// A tab's width from its label: the padding on both sides, the icon and
/// its gap (D440).
pub fn natural_width(text: i32, icon: i32, pad_x: i32) -> i32 {
    let icon = if icon > 0 { icon + if text > 0 { ICON_GAP } else { 0 } } else { 0 };
    2 * pad_x + icon + text
}

/// A row's height: the taller of the label and the icon, the padding and
/// the 3D edge.
pub fn tab_height(text: i32, icon: i32, pad_y: i32) -> i32 {
    text.max(icon) + 2 * pad_y + 2
}

fn vertical(m: &Metrics) -> bool {
    m.style & TCS_VERTICAL != 0
}

fn multiline(m: &Metrics) -> bool {
    m.style & (TCS_MULTILINE | TCS_VERTICAL) != 0
}

fn buttons(m: &Metrics) -> bool {
    m.style & TCS_BUTTONS != 0
}

/// The length tabs line up along: the width, or the height when vertical.
fn along(m: &Metrics) -> i32 {
    if vertical(m) { m.height } else { m.width }
}

fn gap(m: &Metrics) -> i32 {
    if buttons(m) { BUTTON_GAP } else { 0 }
}

/// The room for the tabs of one row.
fn room(m: &Metrics) -> i32 {
    if buttons(m) { along(m) } else { along(m) - 2 * EDGE }
}

/// One row's pitch: its height and, for buttons, their gap.
fn pitch(m: &Metrics) -> i32 {
    m.tab_height + gap(m)
}

/// The width tab `i` takes.
fn width(m: &Metrics, i: usize, natural: &dyn Fn(usize) -> i32) -> i32 {
    if m.style & TCS_FIXEDWIDTH != 0 && m.fixed_width > 0 { m.fixed_width } else { natural(i).max(m.min_width) }
}

/// The end (exclusive) and total width of the row that starts at `start`.
fn row_end(m: &Metrics, n: usize, start: usize, natural: &dyn Fn(usize) -> i32) -> (usize, i32) {
    let room = room(m);
    let mut x = 0;
    let mut i = start;
    while i < n {
        let w = width(m, i, natural);
        if i > start && x + w > room {
            break;
        }
        x += w + gap(m);
        i += 1;
    }
    (i, (x - gap(m)).max(0))
}

/// The rows of a multi-line control, and the row of tab `sel`.
fn rows_of(m: &Metrics, n: usize, sel: Option<usize>, natural: &dyn Fn(usize) -> i32) -> (u32, u32) {
    let (mut rows, mut sel_row, mut start) = (0u32, 0u32, 0usize);
    while start < n {
        let (end, _) = row_end(m, n, start, natural);
        if sel.is_some_and(|s| s >= start && s < end) {
            sel_row = rows;
        }
        rows += 1;
        start = end;
    }
    (rows.max(1), sel_row)
}

/// Lay the `n` tabs out: `place(i, rect)` gets each tab's rectangle in
/// client coordinates (a scrolled line's hidden tabs fall outside it).
/// `natural(i)` is tab `i`'s [`natural_width`].
///
/// - A single line starts after the edge; when it is longer than the
///   control it scrolls from `m.first`, and the arrows take its right end.
/// - A multi-line control (TCS_MULTILINE, or TCS_VERTICAL, which implies
///   it) breaks rows where the next tab no longer fits, and stretches the
///   tabs of every row to fill it unless TCS_RAGGEDRIGHT. Under TCS_TABS
///   the first row is next to the display area and the selected tab's row
///   is moved there, the rows rotating (the classic look; Learn describes
///   only the styles).
/// - TCS_BOTTOM puts the tabs at the bottom (TCS_RIGHT, the same bit, at
///   the right of a vertical control).
pub fn layout(
    m: &Metrics,
    n: usize,
    sel: Option<usize>,
    natural: &dyn Fn(usize) -> i32,
    place: &mut dyn FnMut(usize, Rect),
) -> Placed {
    let mut placed = Placed { rows: 1, scroll: false, first: 0 };
    let near = if buttons(m) { 0 } else { EDGE };
    let mut put = |i: usize, x: i32, row: u32, w: i32| {
        let y = near + row as i32 * pitch(m);
        let r = Rect { l: x, t: y, r: x + w, b: y + m.tab_height };
        place(i, orient(m, r));
    };
    if !multiline(m) {
        let total: i32 = (0..n).map(|i| width(m, i, natural) + gap(m)).sum::<i32>() - if n > 0 { gap(m) } else { 0 };
        placed.scroll = n > 0 && total > room(m);
        placed.first = if placed.scroll { m.first.min(n - 1) } else { 0 };
        let mut x = near - (0..placed.first).map(|i| width(m, i, natural) + gap(m)).sum::<i32>();
        for i in 0..n {
            let w = width(m, i, natural);
            put(i, x, 0, w);
            x += w + gap(m);
        }
        return placed;
    }
    let (rows, sel_row) = rows_of(m, n, sel, natural);
    placed.rows = rows;
    let rotate = !buttons(m) && rows > 1;
    let stretch = m.style & TCS_RAGGEDRIGHT == 0 && rows > 1;
    let (mut start, mut row) = (0usize, 0u32);
    while start < n {
        let (end, used) = row_end(m, n, start, natural);
        let count = (end - start) as i32;
        let extra = if stretch { (room(m) - used).max(0) } else { 0 };
        // Tabs: the first row is the panel's neighbour, the others go away
        // from it; rotating brings the selected row next to the panel.
        // Buttons: rows from the top down.
        let at = if buttons(m) {
            row
        } else {
            let distance = if rotate { (row + rows - sel_row) % rows } else { row };
            rows - 1 - distance
        };
        let mut x = near;
        for (k, i) in (start..end).enumerate() {
            let k = k as i32;
            let add = extra / count + if k == count - 1 { extra % count } else { 0 };
            let w = width(m, i, natural) + add;
            put(i, x, at, w);
            x += w + gap(m);
        }
        start = end;
        row += 1;
    }
    placed
}

/// A top-tabs rectangle turned for the style: mirrored for TCS_BOTTOM,
/// transposed for TCS_VERTICAL.
fn orient(m: &Metrics, r: Rect) -> Rect {
    let r = if vertical(m) { Rect { l: r.t, t: r.l, r: r.b, b: r.r } } else { r };
    if m.style & TCS_BOTTOM == 0 {
        return r;
    }
    if vertical(m) {
        Rect { l: m.width - r.r, t: r.t, r: m.width - r.l, b: r.b }
    } else {
        Rect { l: r.l, t: m.height - r.b, r: r.r, b: m.height - r.t }
    }
}

/// The depth of the tabs' area from the side they are on: the rows and
/// the edge.
pub fn tabs_depth(m: &Metrics, rows: u32) -> i32 {
    let rows = rows.max(1) as i32;
    if buttons(m) { rows * pitch(m) } else { EDGE + rows * m.tab_height }
}

/// TCM_ADJUSTRECT: the display area of window rectangle `r` (`larger`
/// false), or the window rectangle of display area `r` (`larger` true).
/// The panel under the tabs has a 2-pixel raised edge and a 2-pixel
/// margin; TCS_BUTTONS has no panel.
pub fn adjust(m: &Metrics, rows: u32, r: Rect, larger: bool) -> Rect {
    let depth = tabs_depth(m, rows);
    let (side, near) = if buttons(m) { (0, depth) } else { (2 * EDGE, depth + EDGE) };
    // (left, top, right, bottom) insets for tabs on top.
    let mut d = [side, near, side, side];
    if vertical(m) {
        d = [near, side, side, side];
        if m.style & TCS_BOTTOM != 0 {
            d = [side, side, near, side];
        }
    } else if m.style & TCS_BOTTOM != 0 {
        d = [side, side, side, near];
    }
    let s = if larger { -1 } else { 1 };
    Rect { l: r.l + s * d[0], t: r.t + s * d[1], r: r.r - s * d[2], b: r.b - s * d[3] }
}

/// The panel's rectangle (drawn with a raised edge) in a client of the
/// metrics' size.
pub fn panel(m: &Metrics, rows: u32) -> Rect {
    let full = Rect { l: 0, t: 0, r: m.width, b: m.height };
    let d = adjust(m, rows, full, false);
    Rect { l: d.l - EDGE, t: d.t - EDGE, r: d.r + EDGE, b: d.b + EDGE }
}

/// The scroll arrows of a scrolled single line: left and right, at the
/// right end of the tabs' row.
pub fn arrows(m: &Metrics) -> (Rect, Rect) {
    let h = m.tab_height.min(m.arrow.max(1));
    let top = if m.style & TCS_BOTTOM != 0 { m.height - EDGE - h } else { EDGE + m.tab_height - h };
    let right = Rect { l: m.width - m.arrow, t: top, r: m.width, b: top + h };
    let left = Rect { l: right.l - m.arrow, t: top, r: right.l, b: top + h };
    (left, right)
}

/// Whether a scrolled line starting at `first` leaves tabs cut at its
/// right (the right arrow can move on).
pub fn more_right(m: &Metrics, n: usize, first: usize, natural: &dyn Fn(usize) -> i32) -> bool {
    let shown = room(m) - 2 * m.arrow;
    let total: i32 = (first..n).map(|i| width(m, i, natural) + gap(m)).sum::<i32>() - gap(m);
    total > shown
}

/// TCM_HITTEST's flags for point (`x`, `y`) on tab rectangle `r` whose
/// icon is `icon` pixels wide: on the icon, on the label, or nowhere.
pub fn hit_flags(r: Rect, icon: i32, pad_x: i32, x: i32, y: i32) -> u32 {
    if x < r.l || x >= r.r || y < r.t || y >= r.b {
        return TCHT_NOWHERE;
    }
    if icon > 0 && x >= r.l + pad_x && x < r.l + pad_x + icon { TCHT_ONITEMICON } else { TCHT_ONITEMLABEL }
}

/// Whether a point is on a rectangle.
pub fn contains(r: Rect, x: i32, y: i32) -> bool {
    x >= r.l && x < r.r && y >= r.t && y < r.b
}

/// The tab shown at point (`x`, `y`), for rectangles `rect(i)`: the
/// selected tab is drawn larger and over its neighbours, so it is tried
/// first with its inflated rectangle.
pub fn hit(n: usize, sel: Option<usize>, style: u32, rect: &dyn Fn(usize) -> Rect, x: i32, y: i32) -> Option<usize> {
    if let Some(s) = sel.filter(|&s| s < n) {
        let r = selected_rect(style, rect(s));
        if contains(r, x, y) {
            return Some(s);
        }
    }
    (0..n).find(|&i| contains(rect(i), x, y))
}

/// The selected tab's drawn rectangle: under TCS_TABS 2 pixels larger on
/// the three sides away from the panel (Learn's TCM_GETITEMRECT gives the
/// unselected size).
pub fn selected_rect(style: u32, r: Rect) -> Rect {
    if style & TCS_BUTTONS != 0 {
        return r;
    }
    let e = EDGE;
    match (style & TCS_VERTICAL != 0, style & TCS_BOTTOM != 0) {
        (false, false) => Rect { l: r.l - e, t: r.t - e, r: r.r + e, b: r.b + 1 },
        (false, true) => Rect { l: r.l - e, t: r.t - 1, r: r.r + e, b: r.b + e },
        (true, false) => Rect { l: r.l - e, t: r.t - e, r: r.r + 1, b: r.b + e },
        (true, true) => Rect { l: r.l - 1, t: r.t - e, r: r.r + e, b: r.b + e },
    }
}
