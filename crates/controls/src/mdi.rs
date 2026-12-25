//! The places and names an MDI client gives its child windows (D1314):
//! the default place of a new child, cascading, tiling, the rows of
//! minimized windows, and the text of the window menu's items.
//!
//! Learn describes the results ("the windows appear in a stack", "overlapping
//! none of the windows", "along the bottom of the client window"); the
//! numbers here are minwine's own (inferred), chosen to give them.

/// MDIS_ALLCHILDSTYLES, a style of the client window.
pub const ALL_CHILD_STYLES: u32 = 0x1;
/// The flags of WM_MDITILE, WM_MDICASCADE, TileWindows and CascadeWindows.
pub const TILE_HORIZONTAL: u32 = 0x1;
pub const SKIP_DISABLED: u32 = 0x2;
pub const Z_ORDER: u32 = 0x4;

/// The most children the window menu lists; one more item opens the list of
/// all of them (Learn: "up to ten menu items").
pub const LISTED: usize = 9;

const WS_MAXIMIZE: u32 = 0x0100_0000;
const WS_MINIMIZE: u32 = 0x2000_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
/// WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN | WS_CAPTION |
/// WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX.
const CHILD_STYLES: u32 = 0x56CF_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;

/// A window's place in its parent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub cx: i32,
    pub cy: i32,
}

/// The style of a new child that asks for `style`: Learn lets a program choose
/// four of them only, unless the client has MDIS_ALLCHILDSTYLES (`all`).
pub fn child_style(style: u32, all: bool) -> u32 {
    if all {
        style | WS_CHILD | WS_CLIPSIBLINGS
    } else {
        style & (WS_MINIMIZE | WS_MAXIMIZE | WS_HSCROLL | WS_VSCROLL) | CHILD_STYLES
    }
}

/// How many windows of a stack fit an area side before it starts again at the
/// corner: a quarter of the side is left for the steps.
fn steps(side: i32, step: i32) -> usize {
    (side.max(0) / 4 / step.max(1)) as usize + 1
}

/// The place of window `i` of a stack in `area`, each `step` right of and
/// below the one before: the first at the upper left corner, all of three
/// quarters of the area's size.
pub fn cascade(i: usize, area: Place, step: i32) -> Place {
    let n = steps(area.cx, step).min(steps(area.cy, step));
    let at = (i % n) as i32 * step.max(1);
    let size = |side: i32| side.max(0) - side.max(0) / 4;
    Place { x: area.x.saturating_add(at), y: area.y.saturating_add(at), cx: size(area.cx), cy: size(area.cy) }
}

/// The largest whole number whose square is at most `n`.
fn root(n: usize) -> usize {
    (1..=n).take_while(|r| r.checked_mul(*r).is_some_and(|q| q <= n)).last().unwrap_or(0)
}

/// Where part `i` of `n` equal parts of a side of `length` starts.
fn part(i: usize, n: usize, length: i32) -> i32 {
    (i64::from(length.max(0)) * i as i64 / n.max(1) as i64) as i32
}

/// The place of window `i` of `n` tiled in `area`: columns of windows for
/// vertical tiling, the last ones with a window more when they do not divide
/// evenly; rows for `horizontal`. The windows cover the area and none covers
/// another.
pub fn tile(i: usize, n: usize, area: Place, horizontal: bool) -> Place {
    if i >= n {
        return Place::default();
    }
    // Lines hold `per` windows each, the last `more` one more.
    let per = root(n);
    let lines = n / per;
    let more = n % per;
    // The windows of the lines before the longer ones.
    let short = (lines - more.min(lines)) * per;
    let (line, at, holds) = if i < short {
        (i / per, i % per, per)
    } else {
        let k = i - short;
        ((lines - more) + k / (per + 1), k % (per + 1), per + 1)
    };
    let (across, along) = if horizontal { (area.cy, area.cx) } else { (area.cx, area.cy) };
    let (a0, a1) = (part(line, lines, across), part(line + 1, lines, across));
    let (b0, b1) = (part(at, holds, along), part(at + 1, holds, along));
    let (x, y, cx, cy) = if horizontal { (b0, a0, b1 - b0, a1 - a0) } else { (a0, b0, a1 - a0, b1 - b0) };
    Place { x: area.x.saturating_add(x), y: area.y.saturating_add(y), cx, cy }
}

/// The place of minimized window `i` in a client of `client` (width, height):
/// rows from the lower left corner, each window `cell` of the minimized
/// size with its spacing apart (SM_CXMINSPACING, SM_CYMINSPACING), `size` its own.
pub fn icon(i: usize, client: (i32, i32), size: (i32, i32), cell: (i32, i32)) -> Place {
    let cell = (cell.0.max(size.0).max(1), cell.1.max(size.1).max(1));
    let columns = (client.0 / cell.0).max(1) as usize;
    let (column, row) = ((i % columns) as i32, (i / columns).min(1 << 16) as i32);
    let below = row.saturating_mul(cell.1).saturating_add(size.1);
    Place { x: column.saturating_mul(cell.0), y: client.1.saturating_sub(below), cx: size.0, cy: size.1 }
}

/// The range of a client's scroll bar along one side of `length`, when a child
/// reaches outside it: from the least edge to the greatest, the client itself
/// included. `None` when every child is inside.
pub fn scroll_range(edges: impl Iterator<Item = (i32, i32)>, length: i32) -> Option<(i32, i32)> {
    let (low, high) = edges.fold((0, length), |(l, h), (a, b)| (l.min(a), h.max(b)));
    (low < 0 || high > length).then_some((low, high))
}

/// Write the window menu's item for child `i` (from 0) with title `title`:
/// `&1 Title`, an `&` of the title doubled so that it shows. The units
/// written; `out` ends the text where it is full.
pub fn item_text(i: usize, title: &[u16], out: &mut [u16]) -> usize {
    let amp = u16::from(b'&');
    let head = [amp, u16::from(b'1') + (i % LISTED) as u16, u16::from(b' ')];
    let body = title.iter().take_while(|u| **u != 0).flat_map(|&u| {
        let twice = u == amp;
        core::iter::once(u).chain(twice.then_some(u))
    });
    let mut n = 0;
    for (to, u) in out.iter_mut().zip(head.into_iter().chain(body)) {
        *to = u;
        n += 1;
    }
    n
}

/// What the client does with command `id` of the frame's WM_COMMAND, its first
/// child's identifier being `first`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// The child with this identifier is chosen.
    Child(u32),
    /// The list of all children.
    More,
    /// A system command for the maximized child, whose window menu and
    /// buttons are in the frame's menu bar.
    System(u32),
    /// None of the client's.
    Other,
}

/// See [`Command`]. Identifiers past SC_SIZE are system commands, which is why
/// Learn wants the children's below them.
pub fn command(id: u32, first: u32) -> Command {
    const SC_SIZE: u32 = 0xF000;
    if id >= SC_SIZE {
        Command::System(id & 0xFFF0)
    } else if first != 0 && (first..first.saturating_add(LISTED as u32)).contains(&id) {
        Command::Child(id)
    } else if first != 0 && id == first.saturating_add(LISTED as u32) {
        Command::More
    } else {
        Command::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    const AREA: Place = Place { x: 10, y: 20, cx: 800, cy: 600 };

    #[test]
    fn styles_are_limited_without_all_child_styles() {
        // WS_POPUP and WS_DISABLED are none of the four Learn lists.
        assert_eq!(child_style(0x8800_0000 | WS_VSCROLL | WS_MAXIMIZE, false), CHILD_STYLES | WS_VSCROLL | WS_MAXIMIZE);
        assert_eq!(child_style(0, false), CHILD_STYLES);
        assert_eq!(child_style(0x0080_0000, true), 0x0080_0000 | WS_CHILD | WS_CLIPSIBLINGS);
    }

    #[test]
    fn a_stack_starts_at_the_corner_and_stays_inside() {
        assert_eq!(cascade(0, AREA, 30), Place { x: 10, y: 20, cx: 600, cy: 450 });
        assert_eq!(cascade(1, AREA, 30), Place { x: 40, y: 50, cx: 600, cy: 450 });
        for i in 0..100 {
            let p = cascade(i, AREA, 30);
            assert!(p.x >= 10 && p.y >= 20 && p.x + p.cx <= 810 && p.y + p.cy <= 620, "{i}: {p:?}");
        }
        // Bad areas and steps end with a place all the same.
        assert_eq!(cascade(5, Place { cx: -4, cy: 0, ..AREA }, 0), Place { x: 10, y: 20, cx: 0, cy: 0 });
        let _ = cascade(usize::MAX, Place { x: i32::MAX, y: i32::MAX, cx: i32::MAX, cy: i32::MAX }, 1);
    }

    #[test]
    fn tiles_cover_the_area_without_overlap() {
        for horizontal in [false, true] {
            for n in 1..40usize {
                let all: Vec<Place> = (0..n).map(|i| tile(i, n, AREA, horizontal)).collect();
                let surface: i64 = all.iter().map(|p| i64::from(p.cx) * i64::from(p.cy)).sum();
                assert_eq!(surface, 800 * 600, "{n} {horizontal}");
                for (i, a) in all.iter().enumerate() {
                    assert!(a.cx > 0 && a.cy > 0);
                    assert!(a.x >= 10 && a.y >= 20 && a.x + a.cx <= 810 && a.y + a.cy <= 620);
                    for b in &all[i + 1..] {
                        let apart = a.x + a.cx <= b.x || b.x + b.cx <= a.x || a.y + a.cy <= b.y || b.y + b.cy <= a.y;
                        assert!(apart, "{n}: {a:?} {b:?}");
                    }
                }
            }
        }
        // Two windows are side by side, or one above the other.
        assert_eq!(tile(1, 2, AREA, false), Place { x: 410, y: 20, cx: 400, cy: 600 });
        assert_eq!(tile(1, 2, AREA, true), Place { x: 10, y: 320, cx: 800, cy: 300 });
        assert_eq!(tile(2, 2, AREA, true), Place::default());
        assert_eq!(tile(0, 0, AREA, true), Place::default());
        assert_eq!(tile(0, 1, Place { cx: -5, cy: -5, ..AREA }, true), Place { x: 10, y: 20, cx: 0, cy: 0 });
    }

    #[test]
    fn icons_fill_rows_from_the_lower_left() {
        let at = |i| icon(i, (400, 300), (160, 28), (170, 30));
        assert_eq!(at(0), Place { x: 0, y: 272, cx: 160, cy: 28 });
        assert_eq!(at(1), Place { x: 170, y: 272, cx: 160, cy: 28 });
        assert_eq!(at(2), Place { x: 0, y: 242, cx: 160, cy: 28 });
        // A client narrower than one window has one column.
        assert_eq!(icon(3, (50, 100), (160, 28), (0, 0)), Place { x: 0, y: -12, cx: 160, cy: 28 });
        let _ = icon(usize::MAX, (i32::MIN, i32::MIN), (i32::MAX, i32::MAX), (i32::MAX, i32::MAX));
    }

    #[test]
    fn scroll_bars_only_for_children_outside() {
        assert_eq!(scroll_range([(0, 100), (20, 400)].into_iter(), 400), None);
        assert_eq!(scroll_range([(-30, 100)].into_iter(), 400), Some((-30, 400)));
        assert_eq!(scroll_range([(-30, 100), (300, 470)].into_iter(), 400), Some((-30, 470)));
        assert_eq!(scroll_range(core::iter::empty(), 0), None);
    }

    #[test]
    fn menu_items_show_a_number_and_the_whole_title() {
        let title: Vec<u16> = "Salt & Pepper\0x".encode_utf16().collect();
        let mut out = [0u16; 40];
        let n = item_text(2, &title, &mut out);
        assert_eq!(std::string::String::from_utf16_lossy(&out[..n]), "&3 Salt && Pepper");
        let mut short = [0u16; 5];
        assert_eq!(item_text(0, &title, &mut short), 5);
        assert_eq!(item_text(0, &title, &mut []), 0);
    }

    #[test]
    fn commands_are_children_the_list_or_the_systems() {
        assert_eq!(command(500, 500), Command::Child(500));
        assert_eq!(command(508, 500), Command::Child(508));
        assert_eq!(command(509, 500), Command::More);
        assert_eq!(command(510, 500), Command::Other);
        assert_eq!(command(499, 500), Command::Other);
        assert_eq!(command(0xF063, 500), Command::System(0xF060));
        assert_eq!(command(3, 0), Command::Other);
        assert_eq!(command(u32::MAX, u32::MAX), Command::System(0xFFF0));
    }
}
