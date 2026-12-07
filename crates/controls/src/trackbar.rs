//! The trackbar's logic (D743): its range and position rules, the
//! automatic tick marks, the keys' notification codes, and its layout in
//! the classic look (the channel, the slider, the tick marks, hit
//! testing and the position under a point).
//!
//! Learn ("About Trackbar Controls", the TBM_* pages) gives the rules for
//! the position, the range and the tick marks; the pixel metrics are not
//! documented and are minwine's classic-look choices (D743).

use crate::theme::Rect;

pub const TBS_AUTOTICKS: u32 = 0x1;
pub const TBS_VERT: u32 = 0x2;
/// TBS_TOP for a horizontal trackbar, TBS_LEFT for a vertical one.
pub const TBS_TOP: u32 = 0x4;
pub const TBS_BOTH: u32 = 0x8;
pub const TBS_NOTICKS: u32 = 0x10;
pub const TBS_ENABLESELRANGE: u32 = 0x20;
pub const TBS_FIXEDLENGTH: u32 = 0x40;
pub const TBS_NOTHUMB: u32 = 0x80;
pub const TBS_TOOLTIPS: u32 = 0x100;
pub const TBS_REVERSED: u32 = 0x200;
pub const TBS_DOWNISLEFT: u32 = 0x400;
pub const TBS_NOTIFYBEFOREMOVE: u32 = 0x800;
pub const TBS_TRANSPARENTBKGND: u32 = 0x1000;

pub const TB_LINEUP: u32 = 0;
pub const TB_LINEDOWN: u32 = 1;
pub const TB_PAGEUP: u32 = 2;
pub const TB_PAGEDOWN: u32 = 3;
pub const TB_THUMBPOSITION: u32 = 4;
pub const TB_THUMBTRACK: u32 = 5;
pub const TB_TOP: u32 = 6;
pub const TB_BOTTOM: u32 = 7;
pub const TB_ENDTRACK: u32 = 8;

/// NM_CUSTOMDRAW's items (dwItemSpec).
pub const TBCD_TICS: u64 = 1;
pub const TBCD_THUMB: u64 = 2;
pub const TBCD_CHANNEL: u64 = 3;

/// TBM_SETTIPSIDE's sides.
pub const TBTS_TOP: u32 = 0;
pub const TBTS_LEFT: u32 = 1;
pub const TBTS_BOTTOM: u32 = 2;
pub const TBTS_RIGHT: u32 = 3;

/// The range a trackbar is created with (D743, inferred).
pub const DEFAULT_MIN: i32 = 0;
pub const DEFAULT_MAX: i32 = 100;

/// The classic look's metrics (D743, inferred; Learn gives none): the
/// slider's width along the channel and its default length across it, the
/// channel's thickness, the space from each end to where the slider's
/// centre can go, the space kept across the client's edges, and the tick
/// marks' length and their gap from the slider.
pub const THUMB_WIDTH: i32 = 11;
pub const THUMB_LENGTH: i32 = 20;
pub const CHANNEL: i32 = 4;
pub const MARGIN: i32 = 8;
pub const EDGE: i32 = 2;
pub const TIC_LENGTH: i32 = 3;
pub const TIC_GAP: i32 = 2;

/// At most this many automatic tick marks (`limit trackbar-tics`).
pub const MAX_AUTO_TICS: usize = 65_536;

/// `pos` clamped into the range: below the minimum is the minimum, above
/// the maximum the maximum (Learn, TBM_SETPOS and TBM_SETRANGE). A minimum
/// above the maximum is kept as given; the minimum wins.
pub fn clamp(pos: i32, min: i32, max: i32) -> i32 {
    if pos < min {
        min
    } else if pos > max {
        max.max(min)
    } else {
        pos
    }
}

/// The page size for a range: a fifth of it, at least 1 (D743, inferred).
pub fn default_page(min: i32, max: i32) -> i32 {
    ((i64::from(max) - i64::from(min)) / 5).clamp(1, i64::from(i32::MAX)) as i32
}

/// TBS_AUTOTICKS' tick marks other than the first and the last: min + k *
/// `freq` for each k that stays strictly inside the range (Learn's
/// TBM_GETTICPOS illustration), at most [`MAX_AUTO_TICS`]; none for a
/// frequency below 1.
pub fn auto_tics(min: i32, max: i32, freq: i32) -> impl Iterator<Item = i32> {
    let f = i64::from(freq);
    (1i64..)
        .map(move |k| i64::from(min) + k * f)
        .take_while(move |&p| f >= 1 && p < i64::from(max))
        .take(MAX_AUTO_TICS)
        .map(|p| p as i32)
}

/// TBM_GETNUMTICS: 0 under TBS_NOTICKS, else the interior marks and the
/// first and last (Learn).
pub fn num_tics(style: u32, interior: usize) -> usize {
    if style & TBS_NOTICKS != 0 { 0 } else { interior + 2 }
}

/// The notification code a key sends (Learn, "Trackbar Notification
/// Messages"; TBS_DOWNISLEFT makes down left and up right), or `None`
/// for a key the trackbar does not take.
pub fn key_code(vk: u32, style: u32) -> Option<u32> {
    let swap = style & TBS_DOWNISLEFT != 0;
    Some(match vk {
        0x25 => TB_LINEUP,
        0x27 => TB_LINEDOWN,
        0x26 if swap => TB_LINEDOWN,
        0x28 if swap => TB_LINEUP,
        0x26 => TB_LINEUP,
        0x28 => TB_LINEDOWN,
        0x21 => TB_PAGEUP,
        0x22 => TB_PAGEDOWN,
        0x24 => TB_TOP,
        0x23 => TB_BOTTOM,
        _ => return None,
    })
}

/// Where `code` moves the slider from `pos`, clamped.
pub fn step(code: u32, pos: i32, min: i32, max: i32, line: i32, page: i32) -> i32 {
    let p = i64::from(pos);
    let to = match code {
        TB_LINEUP => p - i64::from(line),
        TB_LINEDOWN => p + i64::from(line),
        TB_PAGEUP => p - i64::from(page),
        TB_PAGEDOWN => p + i64::from(page),
        TB_TOP => i64::from(min),
        TB_BOTTOM => i64::from(max),
        _ => p,
    };
    clamp(to.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32, min, max)
}

/// What a point of the client is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The slider.
    Thumb,
    /// Before the slider along the channel (left or above): TB_PAGEUP.
    Before,
    /// After it (right or below): TB_PAGEDOWN.
    After,
}

/// Which way a slider points, if it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    /// Up (horizontal) or left (vertical).
    Before,
    /// Down (horizontal) or right (vertical).
    After,
}

/// A trackbar's geometry: its style, its client size, its range and
/// TBM_SETTHUMBLENGTH's length under TBS_FIXEDLENGTH.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub style: u32,
    pub width: i32,
    pub height: i32,
    pub min: i32,
    pub max: i32,
    /// TBM_SETTHUMBLENGTH's value (0: the default).
    pub fixed_length: i32,
}

impl Layout {
    pub fn vertical(&self) -> bool {
        self.style & TBS_VERT != 0
    }

    fn along(&self) -> i32 {
        if self.vertical() { self.height } else { self.width }
    }

    fn across(&self) -> i32 {
        if self.vertical() { self.width } else { self.height }
    }

    /// Whether tick marks are drawn before (above, left) and after (below,
    /// right) the slider (Learn, "Trackbar Control Styles").
    pub fn tic_sides(&self) -> (bool, bool) {
        if self.style & TBS_NOTICKS != 0 {
            (false, false)
        } else if self.style & TBS_BOTH != 0 {
            (true, true)
        } else if self.style & TBS_TOP != 0 {
            (true, false)
        } else {
            (false, true)
        }
    }

    /// The way the slider points: toward its tick marks, unless TBS_BOTH.
    pub fn points(&self) -> Option<Point> {
        if self.style & TBS_BOTH != 0 {
            None
        } else if self.style & TBS_TOP != 0 {
            Some(Point::Before)
        } else {
            Some(Point::After)
        }
    }

    fn band(on: bool) -> i32 {
        if on { TIC_LENGTH + TIC_GAP } else { 0 }
    }

    /// The slider's length across the channel (TBM_GETTHUMBLENGTH):
    /// TBM_SETTHUMBLENGTH's under TBS_FIXEDLENGTH, else the default, at
    /// most the room the client leaves, at least 1.
    pub fn thumb_length(&self) -> i32 {
        if self.style & TBS_FIXEDLENGTH != 0 && self.fixed_length > 0 {
            return self.fixed_length;
        }
        let (a, b) = self.tic_sides();
        let room = self.across() - 2 * EDGE - Self::band(a) - Self::band(b);
        THUMB_LENGTH.min(room).max(1)
    }

    /// The slider's extent across the channel: centred in the room the
    /// tick marks leave.
    fn thumb_across(&self) -> (i32, i32) {
        let (a, b) = self.tic_sides();
        let start = EDGE + Self::band(a);
        let end = self.across() - EDGE - Self::band(b);
        let len = self.thumb_length();
        let c0 = start + (end - start - len) / 2;
        (c0, c0 + len)
    }

    /// A rectangle from its extents along and across the channel.
    pub fn rect(&self, a0: i32, a1: i32, c0: i32, c1: i32) -> Rect {
        if self.vertical() { Rect { l: c0, t: a0, r: c1, b: a1 } } else { Rect { l: a0, t: c0, r: a1, b: c1 } }
    }

    /// The first and last places the slider's centre goes.
    fn travel(&self) -> (i32, i32) {
        let l = MARGIN;
        let r = (self.along() - MARGIN - 1).max(l);
        (l, r)
    }

    /// TBM_GETCHANNELRECT: from just before the first place to just after
    /// the last, [`CHANNEL`] thick, centred on the slider.
    pub fn channel(&self) -> Rect {
        let (l, r) = self.travel();
        let (c0, c1) = self.thumb_across();
        let mid = (c0 + c1) / 2;
        self.rect(l - 1, r + 2, mid - CHANNEL / 2, mid - CHANNEL / 2 + CHANNEL)
    }

    /// Where position `pos` is along the channel, in client coordinates.
    pub fn coord(&self, pos: i32) -> i32 {
        let (l, r) = self.travel();
        if self.max <= self.min {
            return l;
        }
        let pos = clamp(pos, self.min, self.max);
        let span = i64::from(self.max) - i64::from(self.min);
        // Rounded, so that [`pos_at`](Self::pos_at) finds the position again
        // whenever the channel has a pixel for each position.
        l + (((i64::from(pos) - i64::from(self.min)) * i64::from(r - l) + span / 2) / span) as i32
    }

    /// The position nearest to coordinate `c` along the channel, clamped.
    pub fn pos_at(&self, c: i32) -> i32 {
        let (l, r) = self.travel();
        if self.max <= self.min || r <= l {
            return self.min;
        }
        let span = i64::from(self.max) - i64::from(self.min);
        let d = i64::from(c.clamp(l, r) - l);
        let w = i64::from(r - l);
        let p = i64::from(self.min) + (d * span + w / 2) / w;
        clamp(p as i32, self.min, self.max)
    }

    /// TBM_GETTHUMBRECT: the slider at `pos`.
    pub fn thumb(&self, pos: i32) -> Rect {
        let x = self.coord(pos);
        let (c0, c1) = self.thumb_across();
        self.rect(x - THUMB_WIDTH / 2, x - THUMB_WIDTH / 2 + THUMB_WIDTH, c0, c1)
    }

    /// The tick mark at `pos`: one line on each side that has tick marks
    /// ([`tic_sides`](Self::tic_sides)), `None` for a side without.
    pub fn tic(&self, pos: i32) -> [Option<Rect>; 2] {
        let x = self.coord(pos);
        let (c0, c1) = self.thumb_across();
        let (a, b) = self.tic_sides();
        [
            a.then(|| self.rect(x, x + 1, c0 - TIC_GAP - TIC_LENGTH, c0 - TIC_GAP)),
            b.then(|| self.rect(x, x + 1, c1 + TIC_GAP, c1 + TIC_GAP + TIC_LENGTH)),
        ]
    }

    /// The coordinate along the channel of client point (`x`, `y`).
    pub fn along_of(&self, x: i32, y: i32) -> i32 {
        if self.vertical() { y } else { x }
    }

    /// What client point (`x`, `y`) is over with the slider at `pos`.
    pub fn hit(&self, pos: i32, x: i32, y: i32) -> Hit {
        let t = self.thumb(pos);
        if self.style & TBS_NOTHUMB == 0 && x >= t.l && x < t.r && y >= t.t && y < t.b {
            return Hit::Thumb;
        }
        if self.along_of(x, y) < self.coord(pos) { Hit::Before } else { Hit::After }
    }

    /// The client rectangle of the tick marks' areas, for NM_CUSTOMDRAW's
    /// TBCD_TICS stage: the whole client.
    pub fn client(&self) -> Rect {
        Rect { l: 0, t: 0, r: self.width, b: self.height }
    }
}
