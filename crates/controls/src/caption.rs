//! The title bar minwine draws itself (D1314): a child window's, as an MDI
//! child has one, and DrawCaption's. A top-level window's is the
//! compositor's. Where the icon and the buttons are, which hit-test code a
//! point has, and how a drag moves an edge.

/// WM_NCHITTEST's answers (Learn).
pub mod ht {
    pub const NOWHERE: i64 = 0;
    pub const CAPTION: i64 = 2;
    pub const SYSMENU: i64 = 3;
    pub const MINBUTTON: i64 = 8;
    pub const MAXBUTTON: i64 = 9;
    pub const LEFT: i64 = 10;
    pub const RIGHT: i64 = 11;
    pub const TOP: i64 = 12;
    pub const TOPLEFT: i64 = 13;
    pub const TOPRIGHT: i64 = 14;
    pub const BOTTOM: i64 = 15;
    pub const BOTTOMLEFT: i64 = 16;
    pub const BOTTOMRIGHT: i64 = 17;
    pub const BORDER: i64 = 18;
    pub const CLOSE: i64 = 20;
}

const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WS_MINIMIZE: u32 = 0x2000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x80;

/// Left, top, right, bottom.
pub type Edges = [i32; 4];

/// Is there a title bar in `style`?
pub fn has_caption(style: u32) -> bool {
    style & WS_CAPTION == WS_CAPTION
}

/// The buttons of a title bar in `bar`, by hit-test code, from the right:
/// close, maximize, minimize. Both sizing buttons are there when the style has
/// one of them. Squares of the bar's height with a margin of 2 (inferred).
pub fn buttons(bar: Edges, style: u32, ex: u32) -> impl Iterator<Item = (i64, Edges)> {
    let menu = style & WS_SYSMENU != 0;
    let sizing = menu && style & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX) != 0 && ex & WS_EX_TOOLWINDOW == 0;
    let side = (bar[3] - bar[1] - 4).max(0);
    let codes = [(ht::CLOSE, menu), (ht::MAXBUTTON, sizing), (ht::MINBUTTON, sizing)];
    codes.into_iter().filter(|(_, there)| *there).enumerate().filter_map(move |(i, (code, _))| {
        let right = bar[2] - 2 - i as i32 * (side + 2);
        let r = [right - side, bar[1] + 2, right, bar[1] + 2 + side];
        (side > 0 && r[0] >= bar[0]).then_some((code, r))
    })
}

/// Can the button with this code be pressed in `style`?
pub fn enabled(code: i64, style: u32) -> bool {
    match code {
        ht::MAXBUTTON => style & WS_MAXIMIZEBOX != 0,
        ht::MINBUTTON => style & WS_MINIMIZEBOX != 0,
        _ => true,
    }
}

/// The square for the window's icon at the left of the bar, for a window with a
/// window menu that is no tool window.
pub fn icon(bar: Edges, style: u32, ex: u32) -> Option<Edges> {
    let side = (bar[3] - bar[1] - 4).max(0);
    let there = style & WS_SYSMENU != 0 && ex & WS_EX_TOOLWINDOW == 0 && side > 0;
    (there && bar[0] + 2 + side <= bar[2]).then_some([bar[0] + 2, bar[1] + 2, bar[0] + 2 + side, bar[1] + 2 + side])
}

/// The title bar in a window of `size` whose frame (without a client edge) is
/// `frame` wide: under the border at the top, which is as wide as the one at
/// the bottom.
pub fn bar(size: (i32, i32), frame: Edges) -> Edges {
    [frame[0], frame[3], size.0 - frame[2], frame[1]]
}

fn within(r: Edges, x: i32, y: i32) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

/// The hit-test code of point (`x`, `y`) in the frame of a window with a
/// title bar or a sizing border; the caller has dealt with the client area.
pub fn hit(x: i32, y: i32, size: (i32, i32), frame: Edges, style: u32, ex: u32) -> i64 {
    if !within([0, 0, size.0, size.1], x, y) {
        return ht::NOWHERE;
    }
    // The bottom's width is the border's on every side.
    let border = frame[3];
    let edge = x < frame[0] || x >= size.0 - frame[2] || y < border || y >= size.1 - border;
    if edge {
        if style & WS_THICKFRAME == 0 || style & WS_MINIMIZE != 0 {
            return ht::BORDER;
        }
        // A corner reaches as far as the title bar is high.
        let corner = frame[1].max(2 * border);
        let column = if x < corner {
            0
        } else if x >= size.0 - corner {
            2
        } else {
            1
        };
        let row = if y < corner {
            0
        } else if y >= size.1 - corner {
            2
        } else {
            1
        };
        return match (row, column) {
            (0, 0) => ht::TOPLEFT,
            (0, 1) => ht::TOP,
            (0, _) => ht::TOPRIGHT,
            (1, 0) => ht::LEFT,
            (1, _) => ht::RIGHT,
            (_, 0) => ht::BOTTOMLEFT,
            (_, 1) => ht::BOTTOM,
            _ => ht::BOTTOMRIGHT,
        };
    }
    if !has_caption(style) || y >= frame[1] {
        return ht::BORDER;
    }
    let bar = bar(size, frame);
    if let Some((code, _)) = buttons(bar, style, ex).find(|(_, r)| within(*r, x, y)) {
        return code;
    }
    if icon(bar, style, ex).is_some_and(|r| within(r, x, y)) { ht::SYSMENU } else { ht::CAPTION }
}

/// The rectangle a drag by (`dx`, `dy`) from `r` gives: all of it moves for
/// the title bar's code, the edges the code names for a sizing border's.
pub fn drag(r: Edges, code: i64, dx: i32, dy: i32) -> Edges {
    let left = matches!(code, ht::LEFT | ht::TOPLEFT | ht::BOTTOMLEFT);
    let right = matches!(code, ht::RIGHT | ht::TOPRIGHT | ht::BOTTOMRIGHT);
    let top = matches!(code, ht::TOP | ht::TOPLEFT | ht::TOPRIGHT);
    let bottom = matches!(code, ht::BOTTOM | ht::BOTTOMLEFT | ht::BOTTOMRIGHT);
    let all = code == ht::CAPTION;
    let by = |v: i32, moves: bool, d: i32| if moves || all { v.saturating_add(d) } else { v };
    [by(r[0], left, dx), by(r[1], top, dy), by(r[2], right, dx), by(r[3], bottom, dy)]
}

/// WM_SIZING's WMSZ_* for a sizing border's code: 1 to 8, HTLEFT first.
pub fn sizing_edge(code: i64) -> Option<u32> {
    (ht::LEFT..=ht::BOTTOMRIGHT).contains(&code).then(|| (code - ht::LEFT + 1) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX.
    const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX;
    const FRAME: Edges = [8, 31, 8, 8];
    const SIZE: (i32, i32) = (300, 200);

    fn at(x: i32, y: i32) -> i64 {
        hit(x, y, SIZE, FRAME, STYLE, 0)
    }

    #[test]
    fn frame_points_have_their_codes() {
        assert_eq!(at(0, 0), ht::TOPLEFT);
        assert_eq!(at(150, 0), ht::TOP);
        assert_eq!(at(299, 0), ht::TOPRIGHT);
        assert_eq!(at(0, 100), ht::LEFT);
        assert_eq!(at(299, 100), ht::RIGHT);
        assert_eq!(at(0, 199), ht::BOTTOMLEFT);
        assert_eq!(at(150, 199), ht::BOTTOM);
        assert_eq!(at(299, 199), ht::BOTTOMRIGHT);
        assert_eq!(at(150, 20), ht::CAPTION);
        assert_eq!(at(15, 20), ht::SYSMENU);
        assert_eq!(at(-1, 5), ht::NOWHERE);
        assert_eq!(at(300, 5), ht::NOWHERE);
        // No sizing border: a plain one.
        assert_eq!(hit(0, 100, SIZE, FRAME, WS_CAPTION, 0), ht::BORDER);
        // No title bar: the frame's upper part is border.
        assert_eq!(hit(150, 20, SIZE, FRAME, WS_THICKFRAME, 0), ht::BORDER);
    }

    #[test]
    fn buttons_are_at_the_right_in_order() {
        let bar = bar(SIZE, FRAME);
        assert_eq!(bar, [8, 8, 292, 31]);
        let got: [Option<(i64, Edges)>; 4] = {
            let mut all = buttons(bar, STYLE, 0);
            core::array::from_fn(|_| all.next())
        };
        assert_eq!(got[0], Some((ht::CLOSE, [271, 10, 290, 29])));
        assert_eq!(got[1], Some((ht::MAXBUTTON, [250, 10, 269, 29])));
        assert_eq!(got[2], Some((ht::MINBUTTON, [229, 10, 248, 29])));
        assert_eq!(got[3], None);
        assert_eq!(at(280, 20), ht::CLOSE);
        assert_eq!(at(230, 20), ht::MINBUTTON);
        assert!(enabled(ht::MINBUTTON, STYLE) && !enabled(ht::MAXBUTTON, STYLE) && enabled(ht::CLOSE, STYLE));
        // A tool window has the close button only, a window without a menu none.
        assert_eq!(buttons(bar, STYLE, WS_EX_TOOLWINDOW).count(), 1);
        assert_eq!(buttons(bar, WS_CAPTION, 0).count(), 0);
        assert_eq!(icon(bar, STYLE, WS_EX_TOOLWINDOW), None);
        // A bar with no room has none.
        assert_eq!(buttons([0, 0, 10, 23], STYLE, 0).count(), 0);
        assert_eq!(buttons([0, 0, 100, 2], STYLE, 0).count(), 0);
        assert_eq!(icon([0, 0, 10, 23], STYLE, 0), None);
    }

    #[test]
    fn drags_move_the_edges_named() {
        let r = [10, 20, 110, 120];
        assert_eq!(drag(r, ht::CAPTION, 5, -5), [15, 15, 115, 115]);
        assert_eq!(drag(r, ht::LEFT, 5, -5), [15, 20, 110, 120]);
        assert_eq!(drag(r, ht::BOTTOMRIGHT, 5, -5), [10, 20, 115, 115]);
        assert_eq!(drag(r, ht::TOP, 5, -5), [10, 15, 110, 120]);
        assert_eq!(drag(r, ht::CLOSE, 5, -5), r);
        assert_eq!(drag([0, 0, i32::MAX, i32::MAX], ht::CAPTION, i32::MAX, 1)[2], i32::MAX);
        assert_eq!(sizing_edge(ht::LEFT), Some(1));
        assert_eq!(sizing_edge(ht::BOTTOMRIGHT), Some(8));
        assert_eq!(sizing_edge(ht::CAPTION), None);
    }
}
