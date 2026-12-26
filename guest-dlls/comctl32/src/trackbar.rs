//! `msctls_trackbar32` (D743): the range, the position, tick marks, the
//! selection, buddies and the position tooltip; WM_HSCROLL/WM_VSCROLL with
//! the TB_* codes from keys and the mouse, TRBN_THUMBPOSCHANGING,
//! NM_RELEASEDCAPTURE, NM_CUSTOMDRAW and the classic look.
//!
//! The rules and the layout are `controls::trackbar`'s; this file holds
//! the window procedure, the block and the drawing.

use controls::theme::Rect;
use controls::trackbar::{self as tl, Hit, Layout, Point};
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{GuestPtr, start_of};
use nt_types::abi::{NmCustomDraw, NmTrbThumbPosChanging, TtToolInfoW};

use crate::ctl::*;
use crate::imports as im;
use crate::tip::TTM_ADDTOOLW;

/// "msctls_trackbar32".
pub(crate) const CLASS: &[u16] = &[109, 115, 99, 116, 108, 115, 95, 116, 114, 97, 99, 107, 98, 97, 114, 51, 50, 0];

const WM_ENABLE: u32 = 0x0A;
const WM_KEYUP: u32 = 0x101;
const WM_CTLCOLORSTATIC: u32 = 0x138;
const WM_QUERYUISTATE: u32 = 0x129;

const TBM_GETPOS: u32 = 0x400;
const TBM_GETRANGEMIN: u32 = 0x401;
const TBM_GETRANGEMAX: u32 = 0x402;
const TBM_GETTIC: u32 = 0x403;
const TBM_SETTIC: u32 = 0x404;
const TBM_SETPOS: u32 = 0x405;
const TBM_SETRANGE: u32 = 0x406;
const TBM_SETRANGEMIN: u32 = 0x407;
const TBM_SETRANGEMAX: u32 = 0x408;
const TBM_CLEARTICS: u32 = 0x409;
const TBM_SETSEL: u32 = 0x40A;
const TBM_SETSELSTART: u32 = 0x40B;
const TBM_SETSELEND: u32 = 0x40C;
const TBM_GETPTICS: u32 = 0x40E;
const TBM_GETTICPOS: u32 = 0x40F;
const TBM_GETNUMTICS: u32 = 0x410;
const TBM_GETSELSTART: u32 = 0x411;
const TBM_GETSELEND: u32 = 0x412;
const TBM_CLEARSEL: u32 = 0x413;
const TBM_SETTICFREQ: u32 = 0x414;
const TBM_SETPAGESIZE: u32 = 0x415;
const TBM_GETPAGESIZE: u32 = 0x416;
const TBM_SETLINESIZE: u32 = 0x417;
const TBM_GETLINESIZE: u32 = 0x418;
const TBM_GETTHUMBRECT: u32 = 0x419;
const TBM_GETCHANNELRECT: u32 = 0x41A;
const TBM_SETTHUMBLENGTH: u32 = 0x41B;
const TBM_GETTHUMBLENGTH: u32 = 0x41C;
const TBM_SETTOOLTIPS: u32 = 0x41D;
const TBM_GETTOOLTIPS: u32 = 0x41E;
const TBM_SETTIPSIDE: u32 = 0x41F;
const TBM_SETBUDDY: u32 = 0x420;
const TBM_GETBUDDY: u32 = 0x421;
const TBM_SETPOSNOTIFY: u32 = 0x422;

/// TRBN_FIRST - 1.
const TRBN_THUMBPOSCHANGING: i32 = -1502;

const TTM_TRACKACTIVATE: u32 = 0x411;
const TTM_TRACKPOSITION: u32 = 0x412;
const TTM_GETBUBBLESIZE: u32 = 0x41E;
const TTM_UPDATETIPTEXTW: u32 = 0x439;
/// TTF_IDISHWND | TTF_TRACK | TTF_ABSOLUTE.
const TIP_FLAGS: u32 = 0x1 | 0x20 | 0x80;

const COLOR_3DDKSHADOW: i32 = 21;
const TIMER_PAGE: u32 = 1;
/// The page repeat's interval while the button is held (D743, inferred).
const REPEAT_MS: u32 = 100;

/// What the button that is held does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tracking {
    Nothing,
    /// Drags the slider, TB_THUMBTRACK not sent yet.
    Drag,
    /// The same, TB_THUMBTRACK sent.
    Dragged,
    /// Pages again and again, the cursor before or after the slider.
    PageUp,
    PageDown,
}

impl Tracking {
    fn drags(self) -> bool {
        matches!(self, Tracking::Drag | Tracking::Dragged)
    }
}

impl Word for Tracking {
    fn from_word(w: u64) -> Tracking {
        match w {
            1 => Tracking::Drag,
            2 => Tracking::Dragged,
            3 => Tracking::PageUp,
            4 => Tracking::PageDown,
            _ => Tracking::Nothing,
        }
    }
    fn word(self) -> u64 {
        self as u64
    }
}

nt_types::abi_struct! {
    #[layout(size = 192, no_padding)]
    /// The trackbar's block: [`ControlCommon`], then the trackbar's own fields
    /// in 8-byte slots. A program can reach it through the window's extra
    /// bytes, so its size stays (D688 rule 3).
    #[repr(C)]
    pub(crate) struct Trackbar {
        common: ControlCommon = 0,
        min: Slot<i32> = 32,
        max: Slot<i32> = 40,
        pos: Slot<i32> = 48,
        line: Slot<i32> = 56,
        page: Slot<i32> = 64,
        freq: Slot<i32> = 72,
        sel_start: Slot<i32> = 80,
        sel_end: Slot<i32> = 88,
        /// TBM_SETTHUMBLENGTH's length (0: the default).
        thumb_len: Slot<i32> = 96,
        /// The interior tick marks (`i32` positions): TBM_GETPTICS' array.
        tics: ItemSlots = 104,
        tracking: Slot<Tracking> = 128,
        /// A drag: the cursor's distance from the slider's centre.
        grab: Slot<i32> = 136,
        /// The tooltip (TBS_TOOLTIPS' or TBM_SETTOOLTIPS').
        tip: Slot<Tip> = 144,
        /// The tooltip is the trackbar's own.
        own_tip: Slot<bool> = 152,
        /// TBM_SETTIPSIDE's side.
        tip_side: Slot<Option<u32>> = 160,
        /// TBM_SETBUDDY's windows, left or above and right or below.
        buddy_before: Slot<Hwnd> = 168,
        buddy_after: Slot<Hwnd> = 176,
        /// Never written: zero.
        _rest: u64 = 184,
    }
}

impl Ctl<Trackbar> {
    fn tics(self) -> Items<i32> {
        Items::new(field!(self.block, Trackbar.tics))
    }

    fn vertical(self) -> bool {
        self.has(tl::TBS_VERT)
    }

    fn layout(self) -> Layout {
        let c = self.client();
        Layout {
            style: self.style(),
            width: c.width(),
            height: c.height(),
            min: get!(self, Trackbar.min),
            max: get!(self, Trackbar.max),
            fixed_length: get!(self, Trackbar.thumb_len),
        }
    }

    fn pos(self) -> i32 {
        get!(self, Trackbar.pos)
    }

    /// TBS_AUTOTICKS' marks again (D743): the array replaced.
    fn auto_tics(self) {
        if !self.has(tl::TBS_AUTOTICKS) {
            return;
        }
        let a = self.tics();
        a.clear();
        let marks = tl::auto_tics(get!(self, Trackbar.min), get!(self, Trackbar.max), get!(self, Trackbar.freq));
        for p in marks {
            match a.insert(a.len()) {
                Some(at) => at.write(p),
                None => break,
            }
        }
    }

    /// A new range: the position clamped into it (Learn), the page size a
    /// fifth of it and the automatic marks again (D743).
    fn set_range(self, min: i32, max: i32, redraw: bool) {
        set!(self, Trackbar.min, min);
        set!(self, Trackbar.max, max);
        set!(self, Trackbar.pos, tl::clamp(self.pos(), min, max));
        set!(self, Trackbar.page, tl::default_page(min, max));
        self.auto_tics();
        self.redraw_if(redraw);
    }

    fn redraw_if(self, yes: bool) {
        if yes {
            self.redraw();
        }
    }

    // -------------------------------------------------------- notifications

    /// WM_HSCROLL, or WM_VSCROLL under TBS_VERT, to the parent: the code, the
    /// position in the high word for TB_THUMBTRACK and TB_THUMBPOSITION, the
    /// trackbar in lParam (Learn).
    fn scroll(self, code: u32, at: i32) -> Alive {
        let id = if self.vertical() { WM_VSCROLL } else { WM_HSCROLL };
        let at = if code == tl::TB_THUMBTRACK || code == tl::TB_THUMBPOSITION { at as u16 } else { 0 };
        self.forward(Message::new(id, WParam::pair(code as u16, at), LParam::window(self.window)))?;
        self.alive()
    }

    /// A move the user causes: TRBN_THUMBPOSCHANGING first under
    /// TBS_NOTIFYBEFOREMOVE (a nonzero answer keeps the slider and sends
    /// nothing more, D743), then the position and the scroll notification.
    fn user_move(self, code: u32, to: i32) -> Alive<bool> {
        if self.has(tl::TBS_NOTIFYBEFOREMOVE) {
            let mut nm =
                NmTrbThumbPosChanging { pos: to as u32, reason: code as i32, ..NmTrbThumbPosChanging::default() };
            if !self.notify(&mut nm, TRBN_THUMBPOSCHANGING)?.is_zero() {
                return Ok(false);
            }
        }
        if field!(self.block, Trackbar.pos).swap(to) != to {
            self.redraw();
        }
        self.scroll(code, to)?;
        Ok(true)
    }

    /// A step by code: where it goes from the position now.
    fn step(self, code: u32) -> Alive {
        let (min, max) = (get!(self, Trackbar.min), get!(self, Trackbar.max));
        let to = tl::step(code, self.pos(), min, max, get!(self, Trackbar.line), get!(self, Trackbar.page));
        self.user_move(code, to)?;
        Ok(())
    }

    // -------------------------------------------------------- the mouse

    fn press(self, (x, y): (i32, i32)) -> Alive {
        if !self.has_focus() {
            self.focus();
            self.alive()?;
        }
        if !self.is_enabled() {
            return Ok(());
        }
        let l = self.layout();
        let hit = l.hit(self.pos(), x, y);
        if hit == Hit::Thumb {
            set!(self, Trackbar.tracking, Tracking::Drag);
            set!(self, Trackbar.grab, l.along_of(x, y) - l.coord(self.pos()));
            self.capture();
            self.alive()?;
            self.show_tip()?;
            self.redraw();
            return Ok(());
        }
        let (tracking, code) =
            if hit == Hit::Before { (Tracking::PageUp, tl::TB_PAGEUP) } else { (Tracking::PageDown, tl::TB_PAGEDOWN) };
        set!(self, Trackbar.tracking, tracking);
        self.capture();
        self.alive()?;
        self.step(code)?;
        self.set_timer(TIMER_PAGE, REPEAT_MS);
        Ok(())
    }

    fn drag(self, (x, y): (i32, i32)) -> Alive {
        if !get!(self, Trackbar.tracking).drags() {
            return Ok(());
        }
        let l = self.layout();
        let to = l.pos_at(l.along_of(x, y) - get!(self, Trackbar.grab));
        if to != self.pos() && self.user_move(tl::TB_THUMBTRACK, to)? {
            set!(self, Trackbar.tracking, Tracking::Dragged);
            self.show_tip()?;
        }
        Ok(())
    }

    /// The page repeat: another page while the slider has not reached the
    /// cursor (D743, inferred).
    fn repeat(self) -> Alive {
        let (want, code) = match get!(self, Trackbar.tracking) {
            Tracking::PageUp => (Hit::Before, tl::TB_PAGEUP),
            Tracking::PageDown => (Hit::After, tl::TB_PAGEDOWN),
            _ => {
                self.kill_timer(TIMER_PAGE);
                return Ok(());
            }
        };
        let (x, y) = self.cursor();
        if self.layout().hit(self.pos(), x, y) == want { self.step(code) } else { Ok(()) }
    }

    /// The button released or the capture lost: TB_THUMBPOSITION after a drag
    /// that sent TB_THUMBTRACK, TB_ENDTRACK always (Learn), then
    /// NM_RELEASEDCAPTURE.
    fn end_track(self) -> Alive {
        let was = field!(self.block, Trackbar.tracking).swap(Tracking::Nothing);
        if was == Tracking::Nothing {
            return Ok(());
        }
        self.kill_timer(TIMER_PAGE);
        self.hide_tip()?;
        if was == Tracking::Dragged {
            self.scroll(tl::TB_THUMBPOSITION, self.pos())?;
        }
        self.scroll(tl::TB_ENDTRACK, 0)?;
        self.notify_code(NM_RELEASEDCAPTURE)?;
        self.redraw();
        Ok(())
    }

    // -------------------------------------------------------- the tooltip

    /// The trackbar as a tool of its tooltip, with the NUL-terminated `text`.
    fn tool(self, text: &[u16]) -> TtToolInfoW {
        TtToolInfoW {
            cb_size: size_of::<TtToolInfoW>() as u32,
            flags: TIP_FLAGS,
            hwnd: self.window.raw(),
            id: self.window.raw(),
            text: start_of(text).arg(),
            ..TtToolInfoW::default()
        }
    }

    /// Say something about the trackbar to its tooltip, which may ask the
    /// trackbar's parent.
    fn tell_tip(self, id: u32, wp: WParam, mut tool: TtToolInfoW) -> Alive<LResult> {
        let answer = get!(self, Trackbar.tip).send(id, wp, LParam::at(GuestPtr::of(&mut tool)));
        self.alive()?;
        Ok(answer)
    }

    /// Show the position by `tip`.
    fn set_tip(self, tip: Tip) -> Alive {
        set!(self, Trackbar.tip, tip);
        if !tip.is_none() {
            self.tell_tip(TTM_ADDTOOLW, WParam::ZERO, self.tool(&[0]))?;
        }
        Ok(())
    }

    fn has_tip(self) -> bool {
        self.has(tl::TBS_TOOLTIPS) && !get!(self, Trackbar.tip).is_none()
    }

    /// TBM_SETTIPSIDE's side, or the default one.
    fn tip_side(self) -> u32 {
        get!(self, Trackbar.tip_side).unwrap_or(if self.vertical() { tl::TBTS_LEFT } else { tl::TBTS_TOP })
    }

    /// The position tooltip while the slider is dragged (Learn, "Trackbar
    /// Tooltips"): a tracking tip beside the slider, on TBM_SETTIPSIDE's side.
    fn show_tip(self) -> Alive {
        if !self.has_tip() {
            return Ok(());
        }
        let text = decimal(self.pos());
        self.tell_tip(TTM_UPDATETIPTEXTW, WParam::ZERO, self.tool(&text))?;
        let size = self.tell_tip(TTM_GETBUBBLESIZE, WParam::ZERO, self.tool(&text))?.uint();
        let (w, h) = ((size & 0xFFFF) as i32, (size >> 16) as i32);
        let t = self.rect_in(Hwnd::NULL, self.layout().thumb(self.pos()));
        let (cx, cy) = ((t.l + t.r) / 2, (t.t + t.b) / 2);
        let (x, y) = match self.tip_side() {
            tl::TBTS_LEFT => (t.l - w - 2, cy - h / 2),
            tl::TBTS_RIGHT => (t.r + 2, cy - h / 2),
            tl::TBTS_BOTTOM => (cx - w / 2, t.b + 2),
            _ => (cx - w / 2, t.t - h - 2),
        };
        get!(self, Trackbar.tip).send(TTM_TRACKPOSITION, WParam::ZERO, LParam::pair(x, y));
        self.alive()?;
        self.tell_tip(TTM_TRACKACTIVATE, WParam::number(1), self.tool(&text))?;
        Ok(())
    }

    fn hide_tip(self) -> Alive {
        if self.has_tip() {
            let tool = TtToolInfoW { text: 0, ..self.tool(&[]) };
            self.tell_tip(TTM_TRACKACTIVATE, WParam::ZERO, tool)?;
        }
        Ok(())
    }

    /// The tooltip goes if it is the trackbar's own.
    fn drop_tip(self) {
        let tip = get!(self, Trackbar.tip);
        if get!(self, Trackbar.own_tip) && !tip.is_none() {
            tip.destroy();
        }
    }

    // -------------------------------------------------------- buddies

    /// The buddies moved beside the trackbar, centred on it across the
    /// channel's direction (D743, inferred).
    fn place_buddies(self) -> Alive {
        let vertical = self.vertical();
        for before in [true, false] {
            let buddy = if before { get!(self, Trackbar.buddy_before) } else { get!(self, Trackbar.buddy_after) };
            if buddy.is_null() || !buddy.exists() {
                continue;
            }
            let t = self.bounds_in(buddy.parent_window());
            let r = buddy.bounds();
            let (l, t) = match (vertical, before) {
                (false, true) => (t.l - r.width(), t.t + (t.height() - r.height()) / 2),
                (false, false) => (t.r, t.t + (t.height() - r.height()) / 2),
                (true, true) => (t.l + (t.width() - r.width()) / 2, t.t - r.height()),
                (true, false) => (t.l + (t.width() - r.width()) / 2, t.b),
            };
            // SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE.
            buddy.place(Hwnd::NULL, Rect { l, t, r: l, b: t }, 0x1 | 0x4 | 0x10);
            self.alive()?;
        }
        Ok(())
    }

    // -------------------------------------------------------- drawing

    /// The background: the parent's under TBS_TRANSPARENTBKGND (Learn), else
    /// the brush the parent answers WM_CTLCOLORSTATIC with, the button face
    /// when it answers none (D743, inferred).
    fn background(self, dc: HDc) -> Alive {
        let c = self.client();
        if self.has(tl::TBS_TRANSPARENTBKGND) {
            dc.parent_background(self.window);
            return self.alive();
        }
        let ask = Message::new(WM_CTLCOLORSTATIC, WParam::number(dc.wide()), LParam::window(self.window));
        let brush = HBrush::from_wide(self.forward(ask)?.wide());
        if brush.is_null() {
            dc.fill(c, COLOR_BTNFACE)
        } else {
            dc.fill_with(c, brush)
        }
        self.alive()
    }

    /// The selection, if there is one to show.
    fn selection(self) -> Option<(i32, i32)> {
        let (s, e) = (get!(self, Trackbar.sel_start), get!(self, Trackbar.sel_end));
        (self.has(tl::TBS_ENABLESELRANGE) && e > s).then_some((s, e))
    }

    fn draw_channel(self, dc: HDc, l: &Layout) {
        let r = l.channel();
        dc.fill(r, COLOR_BTNHIGHLIGHT);
        dc.edge(r, EDGE_SUNKEN, BF_RECT);
        if let Some((s, e)) = self.selection() {
            let mid = if l.vertical() { (r.l + r.r) / 2 } else { (r.t + r.b) / 2 };
            dc.fill(l.rect(l.coord(s), l.coord(e) + 1, mid - 1, mid + 1), COLOR_HIGHLIGHT);
        }
    }

    fn draw_tics(self, dc: HDc, l: &Layout) {
        let mark = |p: i32| l.tic(p).into_iter().flatten().for_each(|r| dc.fill(r, COLOR_BTNTEXT));
        mark(l.min);
        self.tics().places().for_each(|at| mark(at.read()));
        mark(l.max);
        let ends = self.selection().map(|(s, e)| [s, e]).into_iter().flatten();
        for p in ends {
            for (i, r) in l.tic(p).into_iter().enumerate() {
                if let Some(r) = r {
                    triangle(dc, l, r, i == 0);
                }
            }
        }
    }

    /// The slider's `CDIS_*`.
    fn thumb_state(self) -> u32 {
        [
            (get!(self, Trackbar.tracking).drags(), CDIS_SELECTED),
            (!self.is_enabled(), CDIS_DISABLED),
            (self.has_focus(), CDIS_FOCUS),
        ]
        .into_iter()
        .fold(0, |a, (on, bit)| if on { a | bit } else { a })
    }

    fn paint(self, dc: HDc) -> Alive {
        self.background(dc)?;
        let mut nm = NmCustomDraw::default();
        let c = self.client();
        let first = self.custom_draw(&mut nm, CDDS_PREPAINT, dc, c, Drawn::ALL)?;
        if first & CDRF_SKIPDEFAULT != 0 {
            return Ok(());
        }
        for item in [tl::TBCD_CHANNEL, tl::TBCD_TICS, tl::TBCD_THUMB] {
            // The layout again after each stage the parent saw (it may change
            // the trackbar).
            let l = self.layout();
            let (r, state) = match item {
                tl::TBCD_CHANNEL => (l.channel(), 0),
                tl::TBCD_TICS if self.has(tl::TBS_NOTICKS) => continue,
                tl::TBCD_TICS => (l.client(), 0),
                _ if self.has(tl::TBS_NOTHUMB) => continue,
                _ => (l.thumb(self.pos()), self.thumb_state()),
            };
            let drawn = Drawn { item, state, data: LParam::ZERO };
            let answer = if first & CDRF_NOTIFYITEMDRAW != 0 {
                self.custom_draw(&mut nm, CDDS_ITEM | CDDS_PREPAINT, dc, r, drawn)?
            } else {
                0
            };
            if answer & CDRF_SKIPDEFAULT == 0 {
                let l = self.layout();
                match item {
                    tl::TBCD_CHANNEL => self.draw_channel(dc, &l),
                    tl::TBCD_TICS => self.draw_tics(dc, &l),
                    _ => draw_thumb(dc, &l, l.thumb(self.pos())),
                }
            }
            if answer & CDRF_NOTIFYPOSTPAINT != 0 {
                self.custom_draw(&mut nm, CDDS_ITEM | CDDS_POSTPAINT, dc, r, drawn)?;
            }
        }
        // A focus rectangle, unless the keyboard cues hide it (UISF_HIDEFOCUS).
        if self.has_focus() && self.ask(WM_QUERYUISTATE).uint() & 1 == 0 {
            dc.focus_rect(self.client());
        }
        if first & CDRF_NOTIFYPOSTPAINT != 0 {
            self.custom_draw(&mut nm, CDDS_POSTPAINT, dc, c, Drawn::ALL)?;
        }
        Ok(())
    }

    // -------------------------------------------------------- messages

    /// WM_CREATE: the defaults Learn's row for it names (D743).
    fn made(self) -> Alive {
        set!(self, Trackbar.line, 1);
        set!(self, Trackbar.freq, 1);
        self.set_range(tl::DEFAULT_MIN, tl::DEFAULT_MAX, false);
        if self.has(tl::TBS_TOOLTIPS) {
            let tip = Tip::make(self.window);
            set!(self, Trackbar.own_tip, true);
            self.set_tip(tip)?;
        }
        Ok(())
    }

    /// TBM_SETPOS and TBM_SETPOSNOTIFY.
    fn set_pos(self, to: i32, redraw: bool) -> (i32, bool) {
        let to = tl::clamp(to, get!(self, Trackbar.min), get!(self, Trackbar.max));
        let moved = field!(self.block, Trackbar.pos).swap(to) != to;
        self.redraw_if(moved && redraw);
        (to, moved)
    }

    /// TBM_SETTIC: another mark at `at`.
    fn set_tic(self, at: i32) -> bool {
        if at < get!(self, Trackbar.min) || at > get!(self, Trackbar.max) {
            return false;
        }
        let Some(mark) = self.tics().insert(self.tics().len()) else { return false };
        mark.write(at);
        self.redraw();
        true
    }

    /// TBM_SETBUDDY's place for the buddy on one side.
    fn buddy(self, before: bool) -> GuestPtr<Slot<Hwnd>> {
        if before { field!(self.block, Trackbar.buddy_before) } else { field!(self.block, Trackbar.buddy_after) }
    }
}

/// A selection end's triangle on the tick-mark side of `tic`.
fn triangle(dc: HDc, l: &Layout, tic: Rect, before: bool) {
    let (a, c0, c1) = if l.vertical() { (tic.t, tic.l, tic.r) } else { (tic.l, tic.t, tic.b) };
    for k in 0..(c1 - c0) {
        // Widest next to the slider.
        let w = if before { k } else { c1 - c0 - 1 - k };
        dc.fill(l.rect(a - w, a + w + 1, c0 + k, c0 + k + 1), COLOR_BTNTEXT);
    }
}

/// The slider: the button face with a raised edge, pointing toward its
/// tick marks unless TBS_BOTH.
fn draw_thumb(dc: HDc, l: &Layout, t: Rect) {
    let vertical = l.vertical();
    let (a0, a1, c0, c1) = if vertical { (t.t, t.b, t.l, t.r) } else { (t.l, t.r, t.t, t.b) };
    let Some(point) = l.points() else {
        dc.fill(t, COLOR_BTNFACE);
        dc.edge(t, EDGE_RAISED, BF_RECT);
        return;
    };
    let p = ((a1 - a0) / 2).min((c1 - c0) / 2).max(0);
    let (body, open) = match (point, vertical) {
        (Point::After, false) => (l.rect(a0, a1, c0, c1 - p), BF_LEFT | BF_TOP | BF_RIGHT),
        (Point::Before, false) => (l.rect(a0, a1, c0 + p, c1), BF_LEFT | BF_BOTTOM | BF_RIGHT),
        (Point::After, true) => (l.rect(a0, a1, c0, c1 - p), BF_LEFT | BF_TOP | BF_BOTTOM),
        (Point::Before, true) => (l.rect(a0, a1, c0 + p, c1), BF_TOP | BF_RIGHT | BF_BOTTOM),
    };
    dc.fill(body, COLOR_BTNFACE);
    dc.edge(body, EDGE_RAISED, open);
    // The point, a row at a time: its first pixel lit, its last dark.
    for k in 0..p {
        let c = if point == Point::After { c1 - p + k } else { c0 + p - 1 - k };
        let (s, e) = (a0 + k, a1 - k);
        if e <= s {
            break;
        }
        dc.fill(l.rect(s, e, c, c + 1), COLOR_BTNFACE);
        dc.fill(l.rect(s, s + 1, c, c + 1), COLOR_BTNHIGHLIGHT);
        dc.fill(l.rect(e - 1, e, c, c + 1), COLOR_3DDKSHADOW);
    }
}

/// `v` in decimal, NUL-terminated.
fn decimal(v: i32) -> [u16; 12] {
    let mut digits = [0u16; 11];
    let mut n = 0;
    let mut u = v.unsigned_abs();
    loop {
        digits[n] = b'0' as u16 + (u % 10) as u16;
        n += 1;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if v < 0 {
        digits[n] = b'-' as u16;
        n += 1;
    }
    let mut out = [0u16; 12];
    out.iter_mut().zip(digits[..n].iter().rev()).for_each(|(o, &d)| *o = d);
    out
}

impl Control for Trackbar {
    const CLASS: &'static [u16] = CLASS;
    // CS_DBLCLKS (D743, as D440's classes).
    const STYLE: u32 = 0x8;

    fn message(c: Ctl<Trackbar>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        Ok(match m.id {
            WM_CREATE => {
                c.made()?;
                LResult::ZERO
            }
            WM_DESTROY => {
                c.drop_tip();
                set!(c, Trackbar.tip, Tip::NONE);
                c.tics().clear();
                LResult::ZERO
            }
            WM_PAINT | WM_PRINTCLIENT => return c.painted(wp, |dc| c.paint(dc)),
            WM_ERASEBKGND => {
                c.background(HDc::from_wide(wp.wide()))?;
                LResult::TRUE
            }
            WM_SIZE => {
                c.place_buddies()?;
                c.redraw();
                LResult::ZERO
            }
            WM_STYLECHANGED => {
                c.auto_tics();
                c.redraw();
                LResult::ZERO
            }
            WM_ENABLE | WM_SETFOCUS | WM_KILLFOCUS => {
                c.redraw();
                LResult::ZERO
            }
            WM_SETFONT => {
                c.set_font(HFont::from_wide(wp.wide()));
                LResult::ZERO
            }
            // DLGC_WANTARROWS (Learn).
            WM_GETDLGCODE => LResult::from(0x1),
            WM_KEYDOWN => {
                if c.is_enabled()
                    && let Some(code) = tl::key_code(wp.uint(), c.style())
                {
                    c.step(code)?;
                }
                LResult::ZERO
            }
            WM_KEYUP => {
                if tl::key_code(wp.uint(), c.style()).is_some() {
                    c.scroll(tl::TB_ENDTRACK, 0)?;
                }
                LResult::ZERO
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                c.press(lp.point())?;
                LResult::ZERO
            }
            WM_MOUSEMOVE => {
                c.drag(lp.point())?;
                LResult::ZERO
            }
            WM_TIMER if wp == WParam::number(TIMER_PAGE.into()) => {
                c.repeat()?;
                LResult::ZERO
            }
            WM_LBUTTONUP => {
                if get!(c, Trackbar.tracking) != Tracking::Nothing {
                    c.end_track()?;
                    if c.has_capture() {
                        im::ReleaseCapture();
                    }
                }
                LResult::ZERO
            }
            WM_CAPTURECHANGED => {
                c.end_track()?;
                LResult::ZERO
            }
            WM_NOTIFY => return c.forward(m),
            TBM_GETPOS => LResult::from(c.pos() as u32),
            TBM_GETRANGEMIN => LResult::from(get!(c, Trackbar.min) as u32),
            TBM_GETRANGEMAX => LResult::from(get!(c, Trackbar.max) as u32),
            TBM_SETPOS => {
                c.set_pos(lp.int(), wp.is_true());
                LResult::ZERO
            }
            TBM_SETPOSNOTIFY => {
                let (to, _) = c.set_pos(lp.int(), true);
                c.scroll(tl::TB_THUMBPOSITION, to)?;
                LResult::ZERO
            }
            TBM_SETRANGE => {
                c.set_range(lp.low().into(), lp.high().into(), wp.is_true());
                LResult::ZERO
            }
            TBM_SETRANGEMIN => {
                c.set_range(lp.int(), get!(c, Trackbar.max), wp.is_true());
                LResult::ZERO
            }
            TBM_SETRANGEMAX => {
                c.set_range(get!(c, Trackbar.min), lp.int(), wp.is_true());
                LResult::ZERO
            }
            TBM_SETLINESIZE => LResult::from(field!(c.block, Trackbar.line).swap(lp.int()) as u32),
            TBM_SETPAGESIZE => LResult::from(field!(c.block, Trackbar.page).swap(lp.int()) as u32),
            TBM_GETLINESIZE => LResult::from(get!(c, Trackbar.line) as u32),
            TBM_GETPAGESIZE => LResult::from(get!(c, Trackbar.page) as u32),
            TBM_SETTIC => c.set_tic(lp.int()).into(),
            TBM_GETTIC => match c.tics().get(wp.wide() as usize) {
                Some(at) => LResult::from(at as u32),
                None => LResult::signed(-1),
            },
            TBM_GETTICPOS => match c.tics().get(wp.wide() as usize) {
                Some(at) => LResult::from(c.layout().coord(at) as u32),
                None => LResult::signed(-1),
            },
            TBM_GETNUMTICS => LResult::number(tl::num_tics(c.style(), c.tics().len()) as u64),
            TBM_GETPTICS if c.tics().is_empty() => LResult::ZERO,
            TBM_GETPTICS => LResult::at(c.tics().base()),
            TBM_CLEARTICS => {
                c.tics().clear();
                c.redraw_if(wp.is_true());
                LResult::ZERO
            }
            TBM_SETTICFREQ => {
                if c.has(tl::TBS_AUTOTICKS) {
                    set!(c, Trackbar.freq, wp.int());
                    c.auto_tics();
                    c.redraw();
                }
                LResult::ZERO
            }
            TBM_SETSEL | TBM_SETSELSTART | TBM_SETSELEND => {
                if !c.has(tl::TBS_ENABLESELRANGE) {
                    return Ok(LResult::ZERO);
                }
                match m.id {
                    TBM_SETSEL => {
                        set!(c, Trackbar.sel_start, lp.low().into());
                        set!(c, Trackbar.sel_end, lp.high().into());
                    }
                    TBM_SETSELSTART => set!(c, Trackbar.sel_start, lp.int()),
                    _ => set!(c, Trackbar.sel_end, lp.int()),
                }
                c.redraw_if(wp.is_true());
                LResult::ZERO
            }
            TBM_GETSELSTART => LResult::from(get!(c, Trackbar.sel_start) as u32),
            TBM_GETSELEND => LResult::from(get!(c, Trackbar.sel_end) as u32),
            TBM_CLEARSEL => {
                set!(c, Trackbar.sel_start, 0);
                set!(c, Trackbar.sel_end, 0);
                c.redraw_if(wp.is_true());
                LResult::ZERO
            }
            TBM_GETTHUMBRECT | TBM_GETCHANNELRECT => {
                let l = c.layout();
                if !lp.is_zero() {
                    lp.ptr().write(to_abi(if m.id == TBM_GETTHUMBRECT { l.thumb(c.pos()) } else { l.channel() }));
                }
                LResult::ZERO
            }
            TBM_SETTHUMBLENGTH => {
                if c.has(tl::TBS_FIXEDLENGTH) {
                    set!(c, Trackbar.thumb_len, wp.int());
                    c.redraw();
                }
                LResult::ZERO
            }
            TBM_GETTHUMBLENGTH => LResult::from(c.layout().thumb_length() as u32),
            TBM_SETTOOLTIPS => {
                let tip = Tip::new(wp.to_window());
                if get!(c, Trackbar.tip) != tip {
                    c.drop_tip();
                }
                set!(c, Trackbar.own_tip, false);
                c.set_tip(tip)?;
                LResult::ZERO
            }
            TBM_GETTOOLTIPS if c.has(tl::TBS_TOOLTIPS) => LResult::window(get!(c, Trackbar.tip).hwnd()),
            TBM_GETTOOLTIPS => LResult::ZERO,
            TBM_SETTIPSIDE => {
                let old = c.tip_side();
                set!(c, Trackbar.tip_side, Some(wp.uint() & 3));
                LResult::from(old)
            }
            TBM_SETBUDDY => {
                let old = c.buddy(wp.is_true()).swap(Hwnd::from_wide(lp.wide()));
                c.place_buddies()?;
                LResult::window(old)
            }
            TBM_GETBUDDY => LResult::window(c.buddy(wp.is_true()).get()),
            CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => LResult::TRUE,
            WM_NCDESTROY | WM_GETFONT | WM_NOTIFYFORMAT | CCM_GETVERSION | CCM_SETWINDOWTHEME => c.default(m),
            _ => c.default_proc(m),
        })
    }
}
