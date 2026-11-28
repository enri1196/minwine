//! Scroll bars' logic (D395): a bar's range, page and position as
//! `SetScrollInfo` keeps them (run r3 `ctl-sb-*`, `ctl-win-*`), when a
//! window's bar shows, and where a bar's parts are drawn and hit.

/// `SCROLLINFO.fMask` bits.
pub const SIF_RANGE: u32 = 0x1;
pub const SIF_PAGE: u32 = 0x2;
pub const SIF_POS: u32 = 0x4;
pub const SIF_DISABLENOSCROLL: u32 = 0x8;
pub const SIF_TRACKPOS: u32 = 0x10;
pub const SIF_ALL: u32 = 0x17;

/// `EnableScrollBar`'s arrows: ESB_DISABLE_LTUP and ESB_DISABLE_RTDN.
pub const DISABLE_LTUP: u32 = 1;
pub const DISABLE_RTDN: u32 = 2;
pub const DISABLE_BOTH: u32 = 3;

/// One scroll bar's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    pub min: i32,
    pub max: i32,
    pub page: u32,
    pub pos: i32,
    pub track: i32,
    /// DISABLE_LTUP and DISABLE_RTDN.
    pub disabled: u32,
}

impl Bar {
    /// A window's bar before any setting: 0 to 100 (run r3
    /// ctl-win-vscroll-default); a scroll bar control's is all zero
    /// (ctl-sb-default).
    pub fn window() -> Bar {
        Bar { max: 100, ..Bar::default() }
    }

    /// The range's length, `max - min + 1` (0 when inverted).
    pub fn span(&self) -> u32 {
        (i64::from(self.max) - i64::from(self.min) + 1).clamp(0, i64::from(u32::MAX)) as u32
    }

    /// The highest position: `max - page + 1`, not below `min` (run r3
    /// ctl-sb-after-set: 0 to 100, page 10, pos 95 is 91).
    pub fn max_pos(&self) -> i32 {
        if self.page == 0 {
            self.max
        } else {
            (i64::from(self.max) - i64::from(self.page) + 1).max(i64::from(self.min)) as i32
        }
    }

    /// SetScrollInfo's change under `mask`: the page fits in the range,
    /// the position in `[min, max_pos]` (run r3 ctl-sb-after-setrange:
    /// range 5 to 7 makes page 10 into 3 and pos 91 into 5); the tracking
    /// position follows. The new position.
    pub fn set(&mut self, mask: u32, min: i32, max: i32, page: u32, pos: i32) -> i32 {
        if mask & SIF_RANGE != 0 {
            self.min = min;
            self.max = if max < min { min } else { max };
        }
        if mask & SIF_PAGE != 0 {
            self.page = page;
        }
        self.page = self.page.min(self.span());
        if mask & SIF_POS != 0 {
            self.pos = pos;
        }
        self.pos = self.pos.clamp(self.min, self.max_pos().max(self.min));
        self.track = self.pos;
        self.pos
    }

    /// Can it scroll? A range longer than one position, not covered by
    /// the page (run r3 ctl-win-setinfo-page-covers: page 300 over 0 to
    /// 200 hides the bar).
    pub fn scrollable(&self) -> bool {
        self.max > self.min && self.page <= (i64::from(self.max) - i64::from(self.min)) as u32
    }
}

/// A window's scroll bars: SB_HORZ, SB_VERT and a scroll bar control's
/// own (SB_CTL); `window` once the window's two exist (a window shown or
/// set one: run r3 ctl-sb-wrong-bar, a control's own bar is not a
/// window bar, 1447).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bars {
    pub bar: [Bar; 3],
    pub window: bool,
}

impl Bars {
    /// The window's two bars made, at their defaults if new.
    pub fn make_window(&mut self) {
        if !self.window {
            self.bar[0] = Bar::window();
            self.bar[1] = Bar::window();
            self.window = true;
        }
    }
}

/// What setting a window's bar does to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Keep,
    Show,
    Hide,
}

/// A window's bar after a SetScrollInfo under `mask`, shown (`visible`) or
/// not: shown when it can scroll and hidden when it cannot; with
/// SIF_DISABLENOSCROLL a shown bar that cannot scroll is disabled instead,
/// and a hidden one stays hidden (run r3 ctl-win-style-disablenoscroll).
pub fn after_set(bar: &mut Bar, mask: u32, visible: bool) -> Shown {
    let can = bar.scrollable();
    if mask & SIF_DISABLENOSCROLL != 0 {
        if visible {
            bar.disabled = if can { 0 } else { DISABLE_BOTH };
        }
        return if can && !visible { Shown::Show } else { Shown::Keep };
    }
    bar.disabled = 0;
    match (can, visible) {
        (true, false) => Shown::Show,
        (false, true) => Shown::Hide,
        _ => Shown::Keep,
    }
}

/// A bar's parts along its length (pixels from its start).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// The arrows' length (each).
    pub arrow: i32,
    /// The thumb's start and end; equal when there is no thumb.
    pub thumb: (i32, i32),
    pub length: i32,
}

/// The smallest thumb (minwine's: eight pixels).
pub const MIN_THUMB: i32 = 8;

/// Lay out a bar `length` long and `thickness` thick: square arrows (half
/// the length each when it is shorter than two), a thumb sized by the page
/// (square with no page) placed by the position; none when the bar cannot
/// scroll, is disabled or has no room.
pub fn parts(bar: &Bar, length: i32, thickness: i32) -> Parts {
    let length = length.max(0);
    let arrow = thickness.min(length / 2).max(0);
    let track = length - 2 * arrow;
    let none = Parts { arrow, thumb: (arrow, arrow), length };
    if !bar.scrollable() || bar.disabled == DISABLE_BOTH || track < MIN_THUMB {
        return none;
    }
    let size = if bar.page == 0 {
        thickness.min(track)
    } else {
        (i64::from(track) * i64::from(bar.page) / i64::from(bar.span().max(1))) as i32
    }
    .clamp(MIN_THUMB.min(track), track);
    let span = i64::from(bar.max_pos()) - i64::from(bar.min);
    let at = if span <= 0 {
        0
    } else {
        ((i64::from(track - size) * (i64::from(bar.pos) - i64::from(bar.min))) / span) as i32
    };
    Parts { arrow, thumb: (arrow + at, arrow + at + size), length }
}

/// Where a point along the bar is: the scroll code it makes (SB_LINEUP 0,
/// SB_LINEDOWN 1, SB_PAGEUP 2, SB_PAGEDOWN 3, the thumb as SB_THUMBTRACK
/// 5).
pub fn hit(p: &Parts, at: i32) -> Option<u32> {
    if at < 0 || at >= p.length {
        None
    } else if at < p.arrow {
        Some(0)
    } else if at >= p.length - p.arrow {
        Some(1)
    } else if p.thumb.0 == p.thumb.1 {
        None
    } else if at < p.thumb.0 {
        Some(2)
    } else if at >= p.thumb.1 {
        Some(3)
    } else {
        Some(5)
    }
}

/// The position a thumb dragged to `start` (pixels from the bar's start)
/// stands for.
pub fn pos_at(bar: &Bar, p: &Parts, start: i32) -> i32 {
    let room = (p.length - 2 * p.arrow) - (p.thumb.1 - p.thumb.0);
    if room <= 0 {
        return bar.pos;
    }
    let off = i64::from((start - p.arrow).clamp(0, room));
    let span = i64::from(bar.max_pos()) - i64::from(bar.min);
    (i64::from(bar.min) + (off * span + i64::from(room) / 2) / i64::from(room)) as i32
}

/// A wheel turn of `delta` (WHEEL_DELTA 120 a notch) with `per_notch`
/// lines a notch (SPI_GETWHEELSCROLLLINES): the whole lines to scroll,
/// positive down, the rest kept in `rest` (120ths of a line). A third of a
/// notch scrolls a line (run r5 `ed-multi-wheel-40x3`, `ls-wheel-40x3`:
/// three turns of -40 scroll three lines, D449); a turn the other way
/// drops the rest first; no lines a notch scrolls nothing.
pub fn wheel_lines(rest: &mut i32, delta: i32, per_notch: u32) -> i32 {
    if per_notch == 0 {
        *rest = 0;
        return 0;
    }
    if (*rest > 0 && delta < 0) || (*rest < 0 && delta > 0) {
        *rest = 0;
    }
    let total = i64::from(*rest) + i64::from(delta) * i64::from(per_notch.min(0x7FFF));
    let lines = total / 120;
    *rest = (total - lines * 120) as i32;
    -(lines as i32)
}

/// Does a dragged thumb keep tracking with the pointer `off` pixels beside
/// a bar `thickness` thick (negative or positive, measured from the bar's
/// sides)? Past four thicknesses the thumb goes back to where the drag
/// began (run r5 `t-sb-ctl-thumb-away`: 150 pixels beside a 17-pixel bar
/// snaps back; the distance itself is minwine's, D449).
pub fn thumb_follows(off: i32, thickness: i32) -> bool {
    let margin = 4 * thickness.max(1);
    off > -margin && off < thickness.max(1) + margin
}
