//! The toolbar's layout (D440): the button size, each button's
//! rectangle for its style and state, wrapping, and the size TB_AUTOSIZE
//! and TB_GETMAXSIZE answer.
//!
//! The defaults are Learn's: buttons of 24 by 22 pixels and bitmaps of 16
//! by 15 unless set (TB_SETBUTTONSIZE, TB_SETBITMAPSIZE), padding of 7 by
//! 6 (TB_GETPADDING). The separator's 8 pixels and the drop-down arrow's
//! width are the classic look's.

use crate::theme::Rect;

pub const TBSTATE_CHECKED: u8 = 0x1;
pub const TBSTATE_PRESSED: u8 = 0x2;
pub const TBSTATE_ENABLED: u8 = 0x4;
pub const TBSTATE_HIDDEN: u8 = 0x8;
pub const TBSTATE_INDETERMINATE: u8 = 0x10;
pub const TBSTATE_WRAP: u8 = 0x20;
pub const TBSTATE_MARKED: u8 = 0x80;

pub const BTNS_SEP: u8 = 0x1;
pub const BTNS_CHECK: u8 = 0x2;
pub const BTNS_GROUP: u8 = 0x4;
pub const BTNS_DROPDOWN: u8 = 0x8;
pub const BTNS_AUTOSIZE: u8 = 0x10;
pub const BTNS_NOPREFIX: u8 = 0x20;
pub const BTNS_SHOWTEXT: u8 = 0x40;
pub const BTNS_WHOLEDROPDOWN: u8 = 0x80;

pub const TBSTYLE_TOOLTIPS: u32 = 0x100;
pub const TBSTYLE_WRAPABLE: u32 = 0x200;
pub const TBSTYLE_FLAT: u32 = 0x800;
pub const TBSTYLE_LIST: u32 = 0x1000;
pub const TBSTYLE_CUSTOMERASE: u32 = 0x2000;
pub const TBSTYLE_TRANSPARENT: u32 = 0x8000;
pub const CCS_NORESIZE: u32 = 0x4;
pub const CCS_NOPARENTALIGN: u32 = 0x8;
pub const CCS_NODIVIDER: u32 = 0x40;
pub const CCS_VERT: u32 = 0x80;

pub const TBSTYLE_EX_DRAWDDARROWS: u32 = 0x1;
pub const TBSTYLE_EX_MIXEDBUTTONS: u32 = 0x8;
pub const TBSTYLE_EX_HIDECLIPPEDBUTTONS: u32 = 0x10;
pub const TBSTYLE_EX_DOUBLEBUFFER: u32 = 0x80;

/// Learn's defaults.
pub const BUTTON_SIZE: (i32, i32) = (24, 22);
pub const BITMAP_SIZE: (i32, i32) = (16, 15);
pub const PADDING: (i32, i32) = (7, 6);
/// A separator's width when its iBitmap is 0.
pub const SEPARATOR: i32 = 8;
/// The drop-down arrow's part (TBSTYLE_EX_DRAWDDARROWS) and the arrow of
/// BTNS_WHOLEDROPDOWN.
pub const DROPDOWN: i32 = 14;
/// The divider a toolbar without CCS_NODIVIDER has at its top.
pub const DIVIDER: i32 = 2;
/// The gap between an image and the label to its right (TBSTYLE_LIST).
pub const LIST_GAP: i32 = 4;

/// One button as the layout sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Button {
    pub style: u8,
    pub state: u8,
    /// A separator's iBitmap (its width when not 0).
    pub bitmap: i32,
    /// TB_SETBUTTONINFO's TBIF_SIZE width (0: none).
    pub cx: i32,
    /// The label's width (0: none).
    pub text: i32,
}

/// The toolbar as the layout sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    /// The client width (wrapping).
    pub width: i32,
    pub style: u32,
    pub ex_style: u32,
    /// The button size [`button_size`] gives.
    pub button: (i32, i32),
    /// The bitmap size.
    pub bitmap: (i32, i32),
    pub padding: (i32, i32),
    /// TB_SETINDENT.
    pub indent: i32,
    /// TBMETRICS' cxButtonSpacing and cyButtonSpacing.
    pub spacing: (i32, i32),
    /// Labels exist: whether text is drawn at all.
    pub labels: bool,
}

/// The size of every button (TB_GETBUTTONSIZE): the size set, at least
/// the bitmap and its padding; with labels, under the image (or beside it
/// with TBSTYLE_LIST) the widest label and the text height.
pub fn button_size(
    set: (i32, i32),
    bitmap: (i32, i32),
    padding: (i32, i32),
    list: bool,
    label: (i32, i32),
) -> (i32, i32) {
    let (mut cx, mut cy) = (set.0.max(bitmap.0 + padding.0), set.1.max(bitmap.1 + padding.1));
    if label.0 > 0 {
        if list {
            cx = cx.max(bitmap.0 + LIST_GAP + label.0 + padding.0);
            cy = cy.max(label.1.max(bitmap.1) + padding.1);
        } else {
            cx = cx.max(label.0 + padding.0);
            cy = cy.max(bitmap.1 + label.1 + padding.1);
        }
    }
    (cx, cy)
}

/// Whether a button's label is drawn: under TBSTYLE_EX_MIXEDBUTTONS only
/// with BTNS_SHOWTEXT, the others keeping it for their tooltip (Learn).
pub fn shows_text(m: &Metrics, b: &Button) -> bool {
    b.text > 0 && (m.ex_style & TBSTYLE_EX_MIXEDBUTTONS == 0 || b.style & BTNS_SHOWTEXT != 0)
}

/// Whether a button has a separate drop-down arrow part.
pub fn split_arrow(m: &Metrics, b: &Button) -> bool {
    b.style & BTNS_DROPDOWN != 0 && m.ex_style & TBSTYLE_EX_DRAWDDARROWS != 0
}

/// A button's width.
pub fn width(m: &Metrics, b: &Button) -> i32 {
    if b.style & BTNS_SEP != 0 {
        return if b.bitmap > 0 { b.bitmap } else { SEPARATOR };
    }
    if b.cx > 0 {
        return b.cx;
    }
    let mut w = if b.style & BTNS_AUTOSIZE != 0 || m.ex_style & TBSTYLE_EX_MIXEDBUTTONS != 0 {
        let text = if shows_text(m, b) { b.text } else { 0 };
        if m.style & TBSTYLE_LIST != 0 {
            m.bitmap.0 + m.padding.0 + if text > 0 { LIST_GAP + text } else { 0 }
        } else {
            (m.bitmap.0 + m.padding.0).max(text + m.padding.0)
        }
    } else {
        m.button.0
    };
    if split_arrow(m, b) || b.style & BTNS_WHOLEDROPDOWN != 0 {
        w += DROPDOWN;
    }
    w
}

/// The first row's top: below the divider.
pub fn top(m: &Metrics) -> i32 {
    if m.style & CCS_NODIVIDER == 0 { DIVIDER } else { 0 }
}

/// Lay the `n` buttons out: `place(i, rect)` gets each shown button's
/// rectangle (a hidden one gets an empty one). Rows break after a
/// TBSTATE_WRAP button and, under TBSTYLE_WRAPABLE, where the next button
/// no longer fits. The answer is the rows and the size the buttons need.
pub fn layout(
    m: &Metrics,
    n: usize,
    button: &dyn Fn(usize) -> Button,
    place: &mut dyn FnMut(usize, Rect),
) -> (u32, i32, i32) {
    let (x0, y0) = (m.indent, top(m));
    let (mut x, mut y, mut rows, mut right) = (x0, y0, 1u32, x0);
    let row_h = m.button.1 + m.spacing.1;
    for i in 0..n {
        let b = button(i);
        if b.state & TBSTATE_HIDDEN != 0 {
            place(i, Rect { l: x, t: y, r: x, b: y });
            continue;
        }
        let w = width(m, &b);
        if m.style & TBSTYLE_WRAPABLE != 0 && x > x0 && x + w > m.width && b.style & BTNS_SEP == 0 {
            x = x0;
            y += row_h;
            rows += 1;
        }
        place(i, Rect { l: x, t: y, r: x + w, b: y + m.button.1 });
        x += w + m.spacing.0;
        right = right.max(x - m.spacing.0);
        if b.state & TBSTATE_WRAP != 0 && i + 1 < n {
            x = x0;
            y += row_h;
            rows += 1;
        }
    }
    (rows, right, y + m.button.1)
}

/// The height TB_AUTOSIZE gives a toolbar of `rows` rows.
pub fn height(m: &Metrics, rows: u32) -> i32 {
    top(m) + rows.max(1) as i32 * (m.button.1 + m.spacing.1) - m.spacing.1
}

/// The image's and the label's places in button rectangle `r` (without
/// its arrow part): the image centred above the label, or at the left
/// with TBSTYLE_LIST; `pressed` moves both down and right by a pixel.
pub fn content(m: &Metrics, r: Rect, text: bool, text_h: i32, pressed: bool) -> (Rect, Rect) {
    let d = i32::from(pressed);
    let (bw, bh) = m.bitmap;
    if m.style & TBSTYLE_LIST != 0 {
        let ix = r.l + m.padding.0 / 2 + d;
        let iy = r.t + (r.height() - bh) / 2 + d;
        let image = Rect { l: ix, t: iy, r: ix + bw, b: iy + bh };
        let lx = if text { image.r + LIST_GAP } else { image.r };
        return (image, Rect { l: lx, t: r.t + d, r: r.r - m.padding.0 / 2 + d, b: r.b + d });
    }
    let used = bh + if text { text_h } else { 0 };
    let iy = r.t + (r.height() - used) / 2 + d;
    let ix = r.l + (r.width() - bw) / 2 + d;
    let image = Rect { l: ix, t: iy, r: ix + bw, b: iy + bh };
    (image, Rect { l: r.l + d, t: image.b, r: r.r + d, b: image.b + text_h })
}

/// The arrow part of a button with a separate one.
pub fn arrow_part(r: Rect) -> Rect {
    Rect { l: r.r - DROPDOWN, ..r }
}
