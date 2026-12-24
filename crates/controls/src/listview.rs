//! `SysListView32`'s and `SysHeader32`'s rules (D1124): where the items of
//! each view are, how the keys and the mouse move and select, and the
//! stable sort LVM_SORTITEMS needs.

use crate::theme::Rect;

/// LVS_TYPEMASK's values (and LV_VIEW_*'s first four, in their own order).
pub const LVS_ICON: u32 = 0;
pub const LVS_REPORT: u32 = 1;
pub const LVS_SMALLICON: u32 = 2;
pub const LVS_LIST: u32 = 3;

/// The items of a list view on its client area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    /// `LVS_*`: the view.
    pub view: u32,
    /// Where the items are: the client area under the header.
    pub area: Rect,
    /// An item's size; in the report view, the columns' width and a row's
    /// height.
    pub item: (i32, i32),
    pub count: i32,
    /// How far the items are moved up and left, in pixels.
    pub scroll: (i32, i32),
}

/// A key that moves the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
}

impl Grid {
    fn w(&self) -> i32 {
        self.item.0.max(1)
    }

    fn h(&self) -> i32 {
        self.item.1.max(1)
    }

    /// Whole items beside each other and above each other in the area.
    pub fn whole(&self) -> (i32, i32) {
        let down = (self.area.height() / self.h()).max(1);
        let across = if self.view == LVS_REPORT { 1 } else { (self.area.width() / self.w()).max(1) };
        (across, down)
    }

    /// How many items a line holds: a row of the icon views, a column of the
    /// list view, one in the report view.
    fn line(&self) -> i32 {
        let (across, down) = self.whole();
        if self.view == LVS_LIST { down } else { across }
    }

    /// Item `i`'s rectangle in client coordinates.
    pub fn rect(&self, i: i32) -> Rect {
        let (n, k) = (i / self.line(), i % self.line());
        let (col, row) = if self.view == LVS_LIST { (n, k) } else { (k, n) };
        let l = self.area.l - self.scroll.0 + col * self.w();
        let t = self.area.t - self.scroll.1 + row * self.h();
        Rect { l, t, r: l + self.w(), b: t + self.h() }
    }

    /// The item whose rectangle holds (`x`, `y`).
    pub fn at(&self, x: i32, y: i32) -> Option<i32> {
        if x < self.area.l || x >= self.area.r || y < self.area.t || y >= self.area.b {
            return None;
        }
        let col = (x - self.area.l + self.scroll.0).div_euclid(self.w());
        let row = (y - self.area.t + self.scroll.1).div_euclid(self.h());
        let line = self.line();
        let (n, k) = if self.view == LVS_LIST { (col, row) } else { (row, col) };
        if k < 0 || k >= line || n < 0 {
            return None;
        }
        let i = n.checked_mul(line)?.checked_add(k)?;
        (i < self.count).then_some(i)
    }

    /// The first item that can show and the one after the last.
    pub fn visible(&self) -> (i32, i32) {
        let (at, size, length) = if self.view == LVS_LIST {
            (self.scroll.0, self.w(), self.area.width())
        } else {
            (self.scroll.1, self.h(), self.area.height())
        };
        let first = at.div_euclid(size).max(0);
        let last = (at + length.max(0) + size - 1).div_euclid(size).max(0);
        let line = self.line();
        (first.saturating_mul(line).min(self.count), last.saturating_mul(line).min(self.count))
    }

    /// All the items' width and height.
    pub fn extent(&self) -> (i32, i32) {
        let lines = (self.count + self.line() - 1) / self.line();
        match self.view {
            LVS_REPORT => (self.item.0, self.count.saturating_mul(self.h())),
            LVS_LIST => (lines.saturating_mul(self.w()), 0),
            _ => (0, lines.saturating_mul(self.h())),
        }
    }

    /// `scroll` moved to where the items reach: whole rows in the report
    /// view, whole columns in the list view.
    pub fn clamp(&self, scroll: (i32, i32)) -> (i32, i32) {
        let e = self.extent();
        let whole = |v: i32, size: i32, up: bool| if up { (v + size - 1) / size * size } else { v / size * size };
        let mut most = ((e.0 - self.area.width()).max(0), (e.1 - self.area.height()).max(0));
        let mut to = scroll;
        match self.view {
            LVS_REPORT => {
                most.1 = whole(most.1, self.h(), true);
                to.1 = whole(to.1.max(0), self.h(), false);
            }
            LVS_LIST => {
                most.0 = whole(most.0, self.w(), true);
                to.0 = whole(to.0.max(0), self.w(), false);
            }
            _ => {}
        }
        (to.0.clamp(0, most.0), to.1.clamp(0, most.1))
    }

    /// The scrolling at which item `i` shows, `whole` or in part.
    pub fn show(&self, i: i32, whole: bool) -> (i32, i32) {
        let r = self.rect(i);
        let a = self.area;
        let (mut x, mut y) = self.scroll;
        let part = |lo: i32, hi: i32, from: i32, to: i32| !whole && hi > from && lo < to;
        if self.view == LVS_LIST {
            if !part(r.l, r.r, a.l, a.r) {
                if r.l < a.l {
                    x += r.l - a.l;
                } else if r.r > a.r {
                    x += whole_up((r.r - a.r).min(r.l - a.l), self.w());
                }
            }
        } else if !part(r.t, r.b, a.t, a.b) {
            if r.t < a.t {
                y += r.t - a.t;
            } else if r.b > a.b {
                let by = (r.b - a.b).min(r.t - a.t);
                y += if self.view == LVS_REPORT { whole_up(by, self.h()) } else { by };
            }
        }
        self.clamp((x, y))
    }

    /// Where a key takes the focus from item `i` (Learn, "Default List-View
    /// Message Processing"); it stays when there is nothing that way.
    pub fn step(&self, i: i32, key: Move) -> i32 {
        let last = self.count - 1;
        if last < 0 {
            return -1;
        }
        let line = self.line();
        let (across, down) = self.whole();
        let list = self.view == LVS_LIST;
        let by = |n: i32| {
            let to = i + n;
            if to < 0 || to > last { i } else { to }
        };
        match key {
            _ if i < 0 => 0,
            Move::Home => 0,
            Move::End => last,
            Move::Up if list => by(-1),
            Move::Down if list => by(1),
            Move::Left if list => by(-line),
            Move::Right if list => by(line),
            Move::Up => by(-line),
            Move::Down => by(line),
            Move::Left | Move::Right if self.view == LVS_REPORT => i,
            Move::Left => by(-1),
            Move::Right => by(1),
            Move::PageUp | Move::PageDown => {
                let page = (if list { across * down } else { line * down } - line).max(1);
                (if key == Move::PageUp { i - page } else { i + page }).clamp(0, last)
            }
        }
    }
}

fn whole_up(v: i32, size: i32) -> i32 {
    (v + size - 1) / size * size
}

/// What a click or a key does to the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    /// Only this item, which becomes the mark a range starts from.
    Only,
    /// This item changes; the others stay. It becomes the mark.
    Toggle,
    /// From the mark to this item, and no other.
    Range,
    /// The focus moves, the selection stays.
    Keep,
}

/// A click with `ctrl` and `shift` held; `single` is LVS_SINGLESEL.
pub fn click(ctrl: bool, shift: bool, single: bool) -> Select {
    match (ctrl, shift) {
        _ if single && !ctrl => Select::Only,
        (true, _) if single => Select::Toggle,
        (_, true) => Select::Range,
        (true, false) => Select::Toggle,
        _ => Select::Only,
    }
}

/// A moving key with `ctrl` and `shift` held.
pub fn moved(ctrl: bool, shift: bool, single: bool) -> Select {
    match (ctrl, shift) {
        _ if single => Select::Only,
        (_, true) => Select::Range,
        (true, false) => Select::Keep,
        _ => Select::Only,
    }
}

/// Sort `n` values with `after(a, b)` ("a belongs after b"), keeping the
/// order of equal ones. `get(spare, i)` and `set(spare, i, v)` reach the
/// values and as many spare places. A comparison that contradicts itself
/// gives some order of the same values.
pub fn merge_sort(
    n: usize,
    get: impl Fn(bool, usize) -> u32,
    set: impl Fn(bool, usize, u32),
    mut after: impl FnMut(u32, u32) -> bool,
) {
    let mut run = 1;
    while run < n {
        for from in (0..n).step_by(2 * run) {
            let (mid, end) = ((from + run).min(n), (from + 2 * run).min(n));
            let (mut a, mut b) = (from, mid);
            for out in from..end {
                let second = b < end && (a == mid || after(get(false, a), get(false, b)));
                let place = if second { &mut b } else { &mut a };
                set(true, out, get(false, *place));
                *place += 1;
            }
        }
        for i in 0..n {
            set(false, i, get(true, i));
        }
        run *= 2;
    }
}

/// The two pixels on each side of a header divider that drag it.
pub const DIVIDER: i32 = 4;

/// What is under `x` on a header whose items, in the order shown, are
/// `(index, width)`: the item, and whether `x` is on the divider at its
/// right. A hidden item (width 0) is found by its divider only.
pub fn header_hit(items: impl Iterator<Item = (i32, i32)>, x: i32) -> Option<(i32, bool)> {
    let mut l = 0;
    let mut divider = None;
    for (i, w) in items {
        let r = l + w;
        if x >= r - DIVIDER.min(w / 2) && x < r + DIVIDER {
            divider = Some((i, true));
        } else if x >= l && x < r {
            return divider.or(Some((i, false)));
        }
        l = r;
    }
    divider
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    fn grid(view: u32, item: (i32, i32), count: i32) -> Grid {
        Grid { view, area: Rect { l: 0, t: 20, r: 100, b: 75 }, item, count, scroll: (0, 0) }
    }

    #[test]
    fn a_report_is_rows_under_the_header() {
        let mut g = grid(LVS_REPORT, (150, 10), 12);
        assert_eq!(g.rect(2), Rect { l: 0, t: 40, r: 150, b: 50 });
        assert_eq!((g.at(5, 45), g.at(5, 10), g.at(100, 45)), (Some(2), None, None));
        assert_eq!((g.visible(), g.whole(), g.extent()), ((0, 6), (1, 5), (150, 120)));
        // The last row shows whole at the end.
        assert_eq!(g.clamp((99, 999)), (50, 70));
        assert_eq!(g.show(5, true), (0, 10));
        assert_eq!(g.show(5, false), (0, 0));
        g.scroll = g.show(11, true);
        assert_eq!((g.scroll, g.visible()), ((0, 70), (7, 12)));
        assert_eq!(g.show(3, true), (0, 30));
        assert_eq!(g.at(5, 74), None);
        assert_eq!(g.at(5, 69), Some(11));
        assert_eq!(
            [Move::Up, Move::Down, Move::Left, Move::PageUp, Move::Home].map(|k| g.step(11, k)),
            [10, 11, 11, 7, 0]
        );
        assert_eq!(g.step(-1, Move::Down), 0);
        assert_eq!(grid(LVS_REPORT, (1, 1), 0).step(0, Move::End), -1);
    }

    #[test]
    fn a_list_goes_down_and_then_right() {
        let mut g = grid(LVS_LIST, (40, 10), 13);
        assert_eq!(g.rect(6), Rect { l: 40, t: 30, r: 80, b: 40 });
        assert_eq!((g.at(45, 35), g.at(45, 72), g.extent()), (Some(6), None, (120, 0)));
        assert_eq!([Move::Up, Move::Right, Move::Left, Move::End].map(|k| g.step(6, k)), [5, 11, 1, 12]);
        assert_eq!(g.show(12, true), (40, 0));
        g.scroll = (40, 0);
        assert_eq!(g.visible(), (5, 13));
        assert_eq!(g.show(0, true), (0, 0));
    }

    #[test]
    fn icons_go_right_and_then_down() {
        let g = grid(LVS_ICON, (30, 40), 7);
        assert_eq!(g.rect(4), Rect { l: 30, t: 60, r: 60, b: 100 });
        assert_eq!((g.at(35, 70), g.at(95, 30)), (Some(4), None));
        assert_eq!((g.extent(), g.clamp((9, 999)), g.show(6, true)), ((0, 120), (0, 65), (0, 65)));
        assert_eq!([Move::Down, Move::Up, Move::Right].map(|k| g.step(4, k)), [4, 1, 5]);
    }

    #[test]
    fn empty_and_tiny_lists_do_not_divide_by_nothing() {
        let g = Grid::default();
        assert_eq!((g.at(0, 0), g.visible(), g.clamp((5, 5)), g.extent()), (None, (0, 0), (0, 0), (0, 0)));
        let g = Grid { view: LVS_REPORT, item: (i32::MAX, i32::MAX), count: i32::MAX - 1, ..g };
        assert_eq!(g.extent().1, i32::MAX);
    }

    #[test]
    fn clicks_and_keys_select_as_documented() {
        assert_eq!(
            [(false, false), (true, false), (false, true), (true, true)]
                .map(|(c, s)| (click(c, s, false), moved(c, s, false))),
            [
                (Select::Only, Select::Only),
                (Select::Toggle, Select::Keep),
                (Select::Range, Select::Range),
                (Select::Range, Select::Range)
            ]
        );
        assert_eq!((click(false, true, true), click(true, false, true)), (Select::Only, Select::Toggle));
    }

    #[test]
    fn the_sort_is_stable_and_keeps_every_value() {
        let v = [31, 12, 22, 11, 32, 21, 13].map(Cell::new);
        let spare = [0; 7].map(Cell::new);
        let place = |s: bool, i: usize| if s { &spare[i] } else { &v[i] };
        let sort = |n, after: &dyn Fn(u32, u32) -> bool| {
            merge_sort(n, |s, i| place(s, i).get(), |s, i, x| place(s, i).set(x), after);
            v.each_ref().map(Cell::get)
        };
        assert_eq!(sort(7, &|a, b| a / 10 > b / 10), [12, 11, 13, 22, 21, 31, 32]);
        let mut any = sort(7, &|_, _| true);
        any.sort_unstable();
        assert_eq!(any, [11, 12, 13, 21, 22, 31, 32]);
        sort(0, &|_, _| true);
    }

    #[test]
    fn a_header_s_dividers_are_at_the_right_of_its_items() {
        let hit = |x| header_hit([(0, 50), (2, 0), (1, 30)].into_iter(), x);
        assert_eq!(
            [10, 47, 52, 60, 79, 90].map(hit),
            [Some((0, false)), Some((0, true)), Some((2, true)), Some((1, false)), Some((1, true)), None]
        );
    }
}
