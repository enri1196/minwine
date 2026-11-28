//! The rebar's layout (D440): bands in rows, each a gripper, a header
//! and its child window, the chevron of a band narrower than its ideal
//! width, and the rebar's height.
//!
//! Learn documents the band fields (REBARBANDINFO) and styles; the
//! gripper's and chevron's widths and the borders are the classic look's.

use crate::theme::Rect;

pub const RBBS_BREAK: u32 = 0x1;
pub const RBBS_FIXEDSIZE: u32 = 0x2;
pub const RBBS_CHILDEDGE: u32 = 0x4;
pub const RBBS_HIDDEN: u32 = 0x8;
pub const RBBS_NOVERT: u32 = 0x10;
pub const RBBS_FIXEDBMP: u32 = 0x20;
pub const RBBS_VARIABLEHEIGHT: u32 = 0x40;
pub const RBBS_GRIPPERALWAYS: u32 = 0x80;
pub const RBBS_NOGRIPPER: u32 = 0x100;
pub const RBBS_USECHEVRON: u32 = 0x200;
pub const RBBS_HIDETITLE: u32 = 0x400;
pub const RBBS_TOPALIGN: u32 = 0x800;

pub const RBS_TOOLTIPS: u32 = 0x100;
pub const RBS_VARHEIGHT: u32 = 0x200;
pub const RBS_BANDBORDERS: u32 = 0x400;
pub const RBS_FIXEDORDER: u32 = 0x800;
pub const RBS_AUTOSIZE: u32 = 0x2000;
pub const RBS_VERTICALGRIPPER: u32 = 0x4000;
pub const RBS_DBLCLKTOGGLE: u32 = 0x8000;

/// The gripper with its margins.
pub const GRIPPER: i32 = 10;
/// The chevron button's width.
pub const CHEVRON: i32 = 14;
/// RBBS_CHILDEDGE's margin above and below the child.
pub const CHILD_EDGE: i32 = 2;
/// RBS_BANDBORDERS' line between rows and between bands.
pub const BORDER: i32 = 2;
/// The space left and right of a header's text.
pub const HEADER_MARGIN: i32 = 4;

/// One band as the layout sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Band {
    pub style: u32,
    /// cx: the band's length (header included).
    pub cx: i32,
    pub min_cx: i32,
    pub min_cy: i32,
    pub max_cy: i32,
    /// cyChild under RBBS_VARIABLEHEIGHT (0: none).
    pub cy: i32,
    pub ideal: i32,
    /// The header's text and image width (0: none), or cxHeader when set.
    pub header: i32,
    pub has_child: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    pub width: i32,
    pub style: u32,
    /// The bands shown (not RBBS_HIDDEN), for the gripper rule.
    pub shown: usize,
}

/// A band's height: its child's minimum height (or cyChild between the
/// minimum and maximum under RBBS_VARIABLEHEIGHT), with RBBS_CHILDEDGE's
/// margins.
pub fn band_height(b: &Band) -> i32 {
    let mut h = b.min_cy;
    if b.style & RBBS_VARIABLEHEIGHT != 0 && b.cy > 0 {
        h = b.cy.max(b.min_cy);
        if b.max_cy > 0 {
            h = h.min(b.max_cy.max(b.min_cy));
        }
    }
    if b.style & RBBS_CHILDEDGE != 0 {
        h += 2 * CHILD_EDGE;
    }
    h.max(if b.has_child { 0 } else { 4 })
}

/// Whether a band has a gripper: never under RBBS_NOGRIPPER, always under
/// RBBS_GRIPPERALWAYS, otherwise when more than one band shows (Learn,
/// REBARBANDINFO).
pub fn gripper(m: &Metrics, b: &Band) -> bool {
    b.style & RBBS_NOGRIPPER == 0 && (b.style & RBBS_GRIPPERALWAYS != 0 || m.shown > 1)
}

/// The header's width: the gripper and the text or image.
pub fn header(m: &Metrics, b: &Band) -> i32 {
    let g = if gripper(m, b) { GRIPPER } else { 0 };
    let t = if b.header > 0 && b.style & RBBS_HIDETITLE == 0 { b.header + 2 * HEADER_MARGIN } else { 0 };
    g + t
}

/// A band's narrowest: its header and its child's minimum width.
pub fn min_width(m: &Metrics, b: &Band) -> i32 {
    header(m, b) + b.min_cx
}

/// Where layout put one band.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    pub band: Rect,
    pub child: Rect,
    /// The chevron, when the band shows one.
    pub chevron: Option<Rect>,
    pub row: u32,
}

/// Lay the `n` bands out: `place(i, placed)` gets each shown band. A row
/// ends before a band with RBBS_BREAK. A band is its cx long, at least its
/// minimum; the last band of a row takes the rest of the row, and a row
/// too long shrinks its bands from the last towards their minimums.
/// Without RBS_VARHEIGHT every row is as high as the highest band. A band
/// narrower than its ideal width under RBBS_USECHEVRON shows a chevron.
/// The answer is the rebar's height and rows.
pub fn layout(m: &Metrics, n: usize, band: &dyn Fn(usize) -> Band, place: &mut dyn FnMut(usize, Placed)) -> (i32, u32) {
    let shown = |i: usize| band(i).style & RBBS_HIDDEN == 0;
    let border = if m.style & RBS_BANDBORDERS != 0 { BORDER } else { 0 };
    let all_h = (0..n).filter(|&i| shown(i)).map(|i| band_height(&band(i))).max().unwrap_or(0);
    let (mut start, mut y, mut rows) = (0usize, 0i32, 0u32);
    // Skip leading hidden bands.
    while start < n && !shown(start) {
        start += 1;
    }
    while start < n {
        // The row: up to the next shown band with RBBS_BREAK.
        let mut end = start + 1;
        while end < n && (!shown(end) || band(end).style & RBBS_BREAK == 0) {
            end += 1;
        }
        let in_row = |i: usize| (start..end).contains(&i) && shown(i);
        let count = (start..end).filter(|&i| in_row(i)).count() as i32;
        let room = m.width - border * (count - 1).max(0);
        // Widths: each band's cx at least its minimum; the last the rest.
        let want = |i: usize| band(i).cx.max(min_width(m, &band(i)));
        let slack = |i: usize| (want(i) - min_width(m, &band(i))).max(0);
        let total: i32 = (start..end).filter(|&i| in_row(i)).map(want).sum();
        let cut = (total - room).max(0);
        let last = (start..end).rev().find(|&i| in_row(i)).unwrap_or(start);
        let row_h = if m.style & RBS_VARHEIGHT != 0 {
            (start..end).filter(|&i| in_row(i)).map(|i| band_height(&band(i))).max().unwrap_or(0)
        } else {
            all_h
        };
        // A row too long gives back from its last bands first: band i
        // gives what the bands after it could not.
        let given = |i: usize| {
            let after: i32 = (i + 1..end).filter(|&k| in_row(k)).map(slack).sum();
            (cut - after).max(0).min(slack(i))
        };
        let mut x = 0;
        for i in (start..end).filter(|&i| in_row(i)) {
            let b = band(i);
            let mut w = want(i) - given(i);
            if i == last {
                w = (m.width - x).max(min_width(m, &b));
            }
            let h = header(m, &b);
            let r = Rect { l: x, t: y, r: x + w, b: y + row_h };
            let edge = if b.style & RBBS_CHILDEDGE != 0 { CHILD_EDGE } else { 0 };
            let mut child = Rect { l: r.l + h, t: r.t + edge, r: r.r, b: r.b - edge };
            if b.style & RBBS_VARIABLEHEIGHT == 0 && b.style & RBBS_TOPALIGN == 0 {
                // The child keeps its height, centred in the row.
                let ch = band_height(&b) - 2 * edge;
                let top = r.t + (row_h - band_height(&b)) / 2 + edge;
                child.t = top;
                child.b = top + ch;
            }
            let mut chevron = None;
            if b.style & RBBS_USECHEVRON != 0 && b.ideal > 0 && child.width() < b.ideal {
                let c = Rect { l: r.r - CHEVRON, t: r.t, r: r.r, b: r.b };
                child.r = (c.l).max(child.l);
                chevron = Some(c);
            }
            place(i, Placed { band: r, child, chevron, row: rows });
            x += w + border;
        }
        y += row_h + border;
        rows += 1;
        start = end;
        while start < n && !shown(start) {
            start += 1;
        }
    }
    let height = if rows > 0 { y - border } else { 0 };
    (height, rows)
}
