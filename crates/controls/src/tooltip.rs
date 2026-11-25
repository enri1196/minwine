//! The tooltip's timing and placement (D440).
//!
//! Learn (TTM_SETDELAYTIME): by default the initial delay is the
//! double-click time, the autopop time ten times it and the reshow time a
//! fifth of it; TTDT_AUTOMATIC with a positive time sets the three in
//! those proportions, and a negative one restores the defaults. The tip
//! shows below the cursor, kept on the screen.

use crate::theme::Rect;

pub const TTDT_AUTOMATIC: u32 = 0;
pub const TTDT_RESHOW: u32 = 1;
pub const TTDT_AUTOPOP: u32 = 2;
pub const TTDT_INITIAL: u32 = 3;

pub const TTS_ALWAYSTIP: u32 = 0x1;
pub const TTS_NOPREFIX: u32 = 0x2;
pub const TTS_BALLOON: u32 = 0x40;

pub const TTF_IDISHWND: u32 = 0x1;
pub const TTF_CENTERTIP: u32 = 0x2;
pub const TTF_SUBCLASS: u32 = 0x10;
pub const TTF_TRACK: u32 = 0x20;
pub const TTF_ABSOLUTE: u32 = 0x80;
pub const TTF_TRANSPARENT: u32 = 0x100;
pub const TTF_DI_SETITEM: u32 = 0x8000;

/// The space between the text and the tip's border (TTM_GETMARGIN's
/// default is 0; this is the text's own inset).
pub const INSET: (i32, i32) = (4, 2);
/// How far below the cursor's point the tip goes.
pub const BELOW_CURSOR: i32 = 20;

/// The three delays in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delays {
    pub initial: u32,
    pub autopop: u32,
    pub reshow: u32,
}

impl Delays {
    /// TTDT_AUTOMATIC's proportions from an initial time.
    pub fn automatic(initial: u32) -> Delays {
        Delays { initial, autopop: initial.saturating_mul(10), reshow: initial / 5 }
    }

    /// TTM_SETDELAYTIME `which` with `time` (negative: the default from the
    /// double-click time `dbl`).
    pub fn set(&mut self, which: u32, time: i32, dbl: u32) {
        let d = Delays::automatic(dbl);
        match which {
            TTDT_AUTOMATIC => *self = if time < 0 { d } else { Delays::automatic(time as u32) },
            TTDT_RESHOW => self.reshow = if time < 0 { d.reshow } else { time as u32 },
            TTDT_AUTOPOP => self.autopop = if time < 0 { d.autopop } else { time as u32 },
            TTDT_INITIAL => self.initial = if time < 0 { d.initial } else { time as u32 },
            _ => {}
        }
    }

    /// TTM_GETDELAYTIME (TTDT_AUTOMATIC answers the initial time).
    pub fn get(&self, which: u32) -> u32 {
        match which {
            TTDT_RESHOW => self.reshow,
            TTDT_AUTOPOP => self.autopop,
            _ => self.initial,
        }
    }
}

/// The tip's size for text of `text` pixels with margins `margin`
/// (TTM_SETMARGIN): the text, its inset, the margins and the 1-pixel
/// border.
pub fn size(text: (i32, i32), margin: Rect) -> (i32, i32) {
    (text.0 + 2 * INSET.0 + margin.l + margin.r + 2, text.1 + 2 * INSET.1 + margin.t + margin.b + 2)
}

/// The text's rectangle in a tip of `size`.
pub fn text_rect(size: (i32, i32), margin: Rect) -> Rect {
    Rect {
        l: 1 + INSET.0 + margin.l,
        t: 1 + INSET.1 + margin.t,
        r: size.0 - 1 - INSET.0 - margin.r,
        b: size.1 - 1 - INSET.1 - margin.b,
    }
}

/// Where a tip of `size` goes for a point: below and at the cursor
/// (`below` true), or at the point itself (a tracking tip's position);
/// moved back onto `screen`.
pub fn place(point: (i32, i32), size: (i32, i32), below: bool, screen: Rect) -> Rect {
    let (mut x, mut y) = (point.0, point.1 + if below { BELOW_CURSOR } else { 0 });
    if x + size.0 > screen.r {
        x = screen.r - size.0;
    }
    if y + size.1 > screen.b {
        // Above the cursor instead.
        y = if below { point.1 - size.1 } else { screen.b - size.1 };
    }
    x = x.max(screen.l);
    y = y.max(screen.t);
    Rect { l: x, t: y, r: x + size.0, b: y + size.1 }
}

/// A centred tip (TTF_CENTERTIP): below tool rectangle `tool`, centred on
/// it, on `screen`.
pub fn centred(tool: Rect, size: (i32, i32), screen: Rect) -> Rect {
    let x = tool.l + (tool.width() - size.0) / 2;
    place((x, tool.b), size, false, screen)
}
