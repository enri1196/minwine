//! Classic drawing as methods of a device context (D1348), and the guards that
//! put back what drawing changed.

use core::ops::Deref;

use controls::theme::Rect;
use nt_types::abi::{self, Point, Size, TextMetricW};

use crate::handle::*;
use crate::imports as im;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::window::{LParam, WParam, Window};

pub(crate) const COLOR_WINDOW: i32 = 5;
pub(crate) const COLOR_WINDOWTEXT: i32 = 8;
pub(crate) const COLOR_HIGHLIGHT: i32 = 13;
pub(crate) const COLOR_HIGHLIGHTTEXT: i32 = 14;
pub(crate) const COLOR_BTNFACE: i32 = 15;
pub(crate) const COLOR_BTNSHADOW: i32 = 16;
pub(crate) const COLOR_GRAYTEXT: i32 = 17;
pub(crate) const COLOR_BTNTEXT: i32 = 18;
pub(crate) const COLOR_BTNHIGHLIGHT: i32 = 20;
pub(crate) const COLOR_INFOTEXT: i32 = 23;
pub(crate) const COLOR_INFOBK: i32 = 24;

pub(crate) const BDR_RAISEDOUTER: u32 = 0x1;
pub(crate) const BDR_SUNKENOUTER: u32 = 0x2;
pub(crate) const BDR_RAISEDINNER: u32 = 0x4;
pub(crate) const EDGE_RAISED: u32 = 0x5;
pub(crate) const EDGE_SUNKEN: u32 = 0xA;
pub(crate) const EDGE_ETCHED: u32 = 0x6;
pub(crate) const BF_LEFT: u32 = 0x1;
pub(crate) const BF_TOP: u32 = 0x2;
pub(crate) const BF_RIGHT: u32 = 0x4;
pub(crate) const BF_BOTTOM: u32 = 0x8;
pub(crate) const BF_RECT: u32 = 0xF;
pub(crate) const BF_SOFT: u32 = 0x1000;

pub(crate) const DT_CENTER: u32 = 0x1;
pub(crate) const DT_RIGHT: u32 = 0x2;
pub(crate) const DT_VCENTER: u32 = 0x4;
pub(crate) const DT_WORDBREAK: u32 = 0x10;
pub(crate) const DT_SINGLELINE: u32 = 0x20;
pub(crate) const DT_NOCLIP: u32 = 0x100;
pub(crate) const DT_CALCRECT: u32 = 0x400;
pub(crate) const DT_NOPREFIX: u32 = 0x800;
pub(crate) const DT_END_ELLIPSIS: u32 = 0x8000;

pub(crate) const TRANSPARENT: i32 = 1;

/// A text's colour, and the one behind it.
#[derive(Clone, Copy)]
pub(crate) struct Colours {
    pub ink: u32,
    pub paper: u32,
}

/// A system colour (`COLOR_*`) as a `COLORREF`.
pub(crate) fn sys_color(index: i32) -> u32 {
    im::GetSysColor(index)
}

pub(crate) fn from_abi(r: abi::Rect) -> Rect {
    Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
}

pub(crate) fn to_abi(r: Rect) -> abi::Rect {
    abi::Rect { left: r.l, top: r.t, right: r.r, bottom: r.b }
}

/// A window's device context, let go when dropped.
pub(crate) struct WindowDc {
    window: Hwnd,
    dc: HDc,
}

impl WindowDc {
    /// `window`'s client area, or the screen for NULL.
    pub(crate) fn of(window: Hwnd) -> WindowDc {
        WindowDc { window, dc: im::GetDC(window) }
    }

    /// `window` with its frame.
    pub(crate) fn whole(window: Hwnd) -> WindowDc {
        WindowDc { window, dc: im::GetWindowDC(window) }
    }
}

impl Deref for WindowDc {
    type Target = HDc;
    fn deref(&self) -> &HDc {
        &self.dc
    }
}

impl Drop for WindowDc {
    fn drop(&mut self) {
        im::ReleaseDC(self.window, self.dc);
    }
}

/// A device context in memory, deleted when dropped.
pub(crate) struct MemoryDc(HDc);

impl MemoryDc {
    /// One like `dc` (the screen for NULL).
    pub(crate) fn like(dc: HDc) -> MemoryDc {
        MemoryDc(im::CreateCompatibleDC(dc))
    }

    /// `None` when there was no memory for it.
    pub(crate) fn checked(self) -> Option<MemoryDc> {
        (!self.0.is_null()).then_some(self)
    }

    /// Draw on `bitmap`, for as long as the context lives.
    pub(crate) fn keep(&self, bitmap: HBitmap) {
        im::SelectObject(self.0, bitmap.into());
    }
}

impl Deref for MemoryDc {
    type Target = HDc;
    fn deref(&self) -> &HDc {
        &self.0
    }
}

impl Drop for MemoryDc {
    fn drop(&mut self) {
        im::DeleteDC(self.0);
    }
}

/// An object selected into a device context; the one before it goes back when
/// this is dropped.
#[must_use = "the object is out again as soon as this is dropped"]
pub(crate) struct Selected {
    dc: HDc,
    old: HGdiObj,
}

impl Selected {
    /// Was the object one that the context could take?
    pub(crate) fn is_new(&self) -> bool {
        !self.old.is_null()
    }
}

impl Drop for Selected {
    fn drop(&mut self) {
        im::SelectObject(self.dc, self.old);
    }
}

/// A device context's state, put back when dropped.
#[must_use = "the state is back as soon as this is dropped"]
pub(crate) struct Saved {
    dc: HDc,
    state: i32,
}

impl Drop for Saved {
    fn drop(&mut self) {
        im::RestoreDC(self.dc, self.state);
    }
}

impl HDc {
    pub(crate) fn select(self, object: impl Into<HGdiObj>) -> Selected {
        Selected { dc: self, old: im::SelectObject(self, object.into()) }
    }

    pub(crate) fn save(self) -> Saved {
        Saved { dc: self, state: im::SaveDC(self) }
    }

    /// Draw only in `r` from now on.
    pub(crate) fn clip(self, r: Rect) {
        im::IntersectClipRect(self, r.l, r.t, r.r, r.b);
    }

    pub(crate) fn fill_with(self, r: Rect, brush: HBrush) {
        im::FillRect(self, GuestPtr::of(&mut to_abi(r)), brush);
    }

    /// Fill `r` with a system colour.
    pub(crate) fn fill(self, r: Rect, color: i32) {
        self.fill_with(r, im::GetSysColorBrush(color));
    }

    pub(crate) fn fill_rgb(self, r: Rect, rgb: u32) {
        self.fill_with(r, Own::solid(rgb).get());
    }

    pub(crate) fn edge(self, r: Rect, kind: u32, flags: u32) {
        im::DrawEdge(self, GuestPtr::of(&mut to_abi(r)), kind, flags);
    }

    /// `r`'s border in a system colour.
    pub(crate) fn frame(self, r: Rect, color: i32) {
        im::FrameRect(self, GuestPtr::of(&mut to_abi(r)), im::GetSysColorBrush(color));
    }

    pub(crate) fn focus_rect(self, r: Rect) {
        im::DrawFocusRect(self, GuestPtr::of(&mut to_abi(r)));
    }

    /// `DrawFrameControl`'s picture `state` of the kind `ty`.
    pub(crate) fn frame_control(self, r: Rect, ty: u32, state: u32) {
        im::DrawFrameControl(self, GuestPtr::of(&mut to_abi(r)), ty, state);
    }

    /// Text `s` in `r` with DrawText `format`, transparent.
    pub(crate) fn text(self, r: Rect, s: GuestSlice<u16>, format: u32, rgb: u32) {
        if s.is_null() || s.is_empty() {
            return;
        }
        im::SetBkMode(self, TRANSPARENT);
        im::SetTextColor(self, rgb);
        self.draw_text(r, s, format);
    }

    /// `DrawTextW` with the colours that are set: `r` as it leaves it
    /// (`DT_CALCRECT`), and the height.
    pub(crate) fn draw_text(self, r: Rect, s: GuestSlice<u16>, format: u32) -> (Rect, i32) {
        let mut r = to_abi(r);
        let height = im::DrawTextW(self, s.ptr(), s.len() as i32, GuestPtr::of(&mut r), format);
        (from_abi(r), height)
    }

    /// Disabled text: the highlight under, shifted, then the shadow.
    pub(crate) fn text_disabled(self, r: Rect, s: GuestSlice<u16>, format: u32) {
        let moved = Rect { l: r.l + 1, t: r.t + 1, r: r.r + 1, b: r.b + 1 };
        self.text(moved, s, format, sys_color(COLOR_BTNHIGHLIGHT));
        self.text(r, s, format, sys_color(COLOR_BTNSHADOW));
    }

    /// A string's width and height in the font that is selected.
    pub(crate) fn text_size(self, s: GuestSlice<u16>) -> (i32, i32) {
        let mut size = Size::default();
        im::GetTextExtentPoint32W(self, s.ptr(), s.len() as i32, GuestPtr::of(&mut size));
        (size.cx, size.cy)
    }

    /// The font that is selected.
    pub(crate) fn metrics(self) -> TextMetricW {
        let mut tm = TextMetricW::default();
        im::GetTextMetricsW(self, GuestPtr::of(&mut tm));
        tm
    }

    /// A line from (x0, y0) to (x1, y1) in a system colour.
    pub(crate) fn line(self, x0: i32, y0: i32, x1: i32, y1: i32, color: i32) {
        let pen = Own::pen(1, sys_color(color));
        let _pen = self.select(pen.get());
        im::MoveToEx(self, x0, y0, GuestPtr::null());
        im::LineTo(self, x1, y1);
    }

    /// A small down-pointing arrow centred on (cx, cy): rows of 7, 5, 3 and 1
    /// pixels.
    pub(crate) fn down_arrow(self, cx: i32, cy: i32, color: i32) {
        for i in 0..4 {
            let w = 3 - i;
            let y = cy - 2 + i;
            self.fill(Rect { l: cx - w, t: y, r: cx + w + 1, b: y + 1 }, color);
        }
    }

    /// The parent's background under the control `window`: WM_ERASEBKGND and
    /// WM_PRINTCLIENT sent to the parent with the DC's origin at the
    /// parent's client origin (as uxtheme's DrawThemeParentBackground).
    pub(crate) fn parent_background(self, window: Hwnd) {
        const WM_ERASEBKGND: u32 = 0x14;
        const WM_PRINTCLIENT: u32 = 0x318;
        let parent = window.parent_window();
        if parent.is_null() {
            return;
        }
        let origin = window.point_in(parent, (0, 0));
        let _saved = self.save();
        im::OffsetWindowOrgEx(self, origin.0, origin.1, GuestPtr::<Point>::null());
        let dc = WParam::number(self.wide());
        parent.send(WM_ERASEBKGND, dc, LParam::ZERO);
        // PRF_CLIENT.
        parent.send(WM_PRINTCLIENT, dc, LParam::number(4));
    }
}
