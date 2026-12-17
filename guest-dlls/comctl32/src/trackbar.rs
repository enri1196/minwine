//! `msctls_trackbar32` (D743): the range, the position, tick marks, the
//! selection, buddies and the position tooltip; WM_HSCROLL/WM_VSCROLL with
//! the TB_* codes from keys and the mouse, TRBN_THUMBPOSCHANGING,
//! NM_RELEASEDCAPTURE, NM_CUSTOMDRAW and the classic look.
//!
//! The rules and the layout are `controls::trackbar`'s; this file holds
//! the window procedure, the block and the drawing.

use crate::ctl::{self, *};
use crate::imports as im;
use controls::theme::Rect;
use controls::trackbar::{self as tl, Hit, Layout, Point};
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{NmCustomDraw, NmTrbThumbPosChanging, TtToolInfoW};
use nt_types::{Ptr, SPtr};

/// "msctls_trackbar32".
pub(crate) const CLASS: [u16; 18] = [109, 115, 99, 116, 108, 115, 95, 116, 114, 97, 99, 107, 98, 97, 114, 51, 50, 0];

const WM_ENABLE: u32 = 0x0A;
const WM_KEYUP: u32 = 0x101;
const WM_VSCROLL: u32 = 0x115;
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
const CDIS_FOCUS: u32 = 0x10;
const TIMER_PAGE: u64 = 1;
/// The page repeat's interval while the button is held (D743, inferred).
const REPEAT_MS: u32 = 100;

/// `tracking`: no button held; a drag of the slider (no TB_THUMBTRACK
/// sent yet, or one sent); a page repeat.
const T_NONE: u64 = 0;
const T_DRAG: u64 = 1;
const T_DRAGGED: u64 = 2;
const T_PAGE: u64 = 3;

nt_types::abi_struct! {
    #[layout(size = 192, no_padding)]
    /// The trackbar's block (`ctl.rs`): [`ControlCommon`], then the
    /// trackbar's own fields in 8-byte slots (positions as `i32`s in the
    /// slots' low halves). A program can reach it through the window's
    /// extra bytes; it is reached through `GuestPtr` projections and each
    /// field is read again where it is used (D688 rule 1): the
    /// notifications go to the parent, which may send messages back or
    /// destroy the control.
    #[repr(C)]
    struct Trackbar {
        common: ControlCommon = 0,
        min: u64 = 32,
        max: u64 = 40,
        pos: u64 = 48,
        line: u64 = 56,
        page: u64 = 64,
        freq: u64 = 72,
        sel_start: u64 = 80,
        sel_end: u64 = 88,
        /// TBM_SETTHUMBLENGTH's length (0: the default).
        thumb_len: u64 = 96,
        /// The interior tick marks (`u32` positions): TBM_GETPTICS' array.
        tics: ItemSlots = 104,
        /// `T_*`.
        tracking: u64 = 128,
        /// A drag: the cursor's distance from the slider's centre. A page
        /// repeat: 1 before the slider, 2 after it.
        grab: u64 = 136,
        /// The tooltip (TBS_TOOLTIPS' or TBM_SETTOOLTIPS').
        tip: u64 = 144,
        /// 1 when the tooltip is the trackbar's own.
        own_tip: u64 = 152,
        /// TBM_SETTIPSIDE's side, plus 1 (0: the default).
        tip_side: u64 = 160,
        /// TBM_SETBUDDY's windows, left or above and right or below.
        buddy_before: u64 = 168,
        buddy_after: u64 = 176,
        /// Never written: zero.
        _rest: u64 = 184,
    }
}

type Block = GuestPtr<Trackbar>;

macro_rules! get {
    ($b:expr, $f:ident) => {{
        let b: Block = $b;
        if b.is_null() { 0 } else { field!(b, Trackbar.$f).read() }
    }};
}

macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let b: Block = $b;
        let v: u64 = $v;
        if !b.is_null() {
            field!(b, Trackbar.$f).write(v);
        }
    }};
}

/// An `i32` field.
macro_rules! geti {
    ($b:expr, $f:ident) => {
        get!($b, $f) as u32 as i32
    };
}

macro_rules! seti {
    ($b:expr, $f:ident, $v:expr) => {{
        let v: i32 = $v;
        set!($b, $f, u64::from(v as u32))
    }};
}

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

fn tics(b: Block) -> Items<u32> {
    Items::new(field!(b, Trackbar.tics))
}

fn tic_count(b: Block) -> usize {
    if b.is_null() { 0 } else { tics(b).len() }
}

fn layout(h: u64, b: Block) -> Layout {
    let c = ctl::client(h);
    Layout {
        style: ctl::style(h),
        width: c.width(),
        height: c.height(),
        min: geti!(b, min),
        max: geti!(b, max),
        fixed_length: geti!(b, thumb_len),
    }
}

fn pos(b: Block) -> i32 {
    geti!(b, pos)
}

/// TBS_AUTOTICKS' marks again (D743): the array replaced.
fn auto_tics(h: u64, b: Block) {
    if b.is_null() || ctl::style(h) & tl::TBS_AUTOTICKS == 0 {
        return;
    }
    let a = tics(b);
    a.clear();
    for p in tl::auto_tics(geti!(b, min), geti!(b, max), geti!(b, freq)) {
        match a.insert(a.len()) {
            Some(at) => at.write(p as u32),
            None => break,
        }
    }
}

/// A new range: the position clamped into it (Learn), the page size a
/// fifth of it and the automatic marks again (D743).
fn set_range(h: u64, b: Block, min: i32, max: i32, redraw: bool) {
    seti!(b, min, min);
    seti!(b, max, max);
    seti!(b, pos, tl::clamp(pos(b), min, max));
    seti!(b, page, tl::default_page(min, max));
    auto_tics(h, b);
    if redraw {
        ctl::redraw(h);
    }
}

// ------------------------------------------------------------ notifications

/// WM_HSCROLL, or WM_VSCROLL under TBS_VERT, to the parent: the code, the
/// position in the high word for TB_THUMBTRACK and TB_THUMBPOSITION, the
/// trackbar in lParam (Learn).
fn scroll(h: u64, code: u32, at: i32) {
    let parent = common(ctl::block(h), cc::parent);
    if parent == 0 {
        return;
    }
    let m = if ctl::style(h) & tl::TBS_VERT != 0 { WM_VSCROLL } else { WM_HSCROLL };
    let high = if code == tl::TB_THUMBTRACK || code == tl::TB_THUMBPOSITION { u64::from(at as u16) << 16 } else { 0 };
    im::SendMessageW(parent, m, u64::from(code) | high, h);
}

/// A move the user causes: TRBN_THUMBPOSCHANGING first under
/// TBS_NOTIFYBEFOREMOVE (a nonzero answer keeps the slider and sends
/// nothing more, D743), then the position and the scroll notification.
fn user_move(h: u64, code: u32, to: i32) -> bool {
    if ctl::style(h) & tl::TBS_NOTIFYBEFOREMOVE != 0 {
        let mut nm = NmTrbThumbPosChanging { pos: to as u32, reason: code as i32, ..NmTrbThumbPosChanging::default() };
        if ctl::notify(h, GuestPtr::of(&mut nm).addr(), TRBN_THUMBPOSCHANGING) != 0 {
            return false;
        }
    }
    let b = block(h);
    if b.is_null() {
        return false;
    }
    if to != pos(b) {
        seti!(b, pos, to);
        ctl::redraw(h);
    }
    scroll(h, code, to);
    true
}

/// A step by code: where it goes from the position now.
fn step(h: u64, code: u32) {
    let b = block(h);
    if b.is_null() {
        return;
    }
    let to = tl::step(code, pos(b), geti!(b, min), geti!(b, max), geti!(b, line), geti!(b, page));
    user_move(h, code, to);
}

// ------------------------------------------------------------ the mouse

fn press(h: u64, b: Block, lp: u64) {
    if im::GetFocus() != h {
        im::SetFocus(h);
    }
    let b2 = block(h);
    if b2.is_null() || b2.addr() != b.addr() || im::IsWindowEnabled(h) == 0 {
        return;
    }
    let (x, y) = ctl::point(lp);
    let l = layout(h, b);
    match l.hit(pos(b), x, y) {
        Hit::Thumb => {
            set!(b, tracking, T_DRAG);
            set!(b, grab, u64::from((l.along_of(x, y) - l.coord(pos(b))) as u32));
            im::SetCapture(h);
            show_tip(h, b);
            ctl::redraw(h);
        }
        side => {
            set!(b, tracking, T_PAGE);
            set!(b, grab, if side == Hit::Before { 1 } else { 2 });
            im::SetCapture(h);
            step(h, if side == Hit::Before { tl::TB_PAGEUP } else { tl::TB_PAGEDOWN });
            im::SetTimer(h, TIMER_PAGE, REPEAT_MS, 0);
        }
    }
}

fn drag(h: u64, b: Block, lp: u64) {
    let t = get!(b, tracking);
    if t != T_DRAG && t != T_DRAGGED {
        return;
    }
    let (x, y) = ctl::point(lp);
    let l = layout(h, b);
    let to = l.pos_at(l.along_of(x, y) - geti!(b, grab));
    if to != pos(b) && user_move(h, tl::TB_THUMBTRACK, to) {
        set!(block(h), tracking, T_DRAGGED);
        show_tip(h, block(h));
    }
}

/// The page repeat: another page while the slider has not reached the
/// cursor (D743, inferred).
fn repeat(h: u64, b: Block) {
    if get!(b, tracking) != T_PAGE {
        im::KillTimer(h, TIMER_PAGE);
        return;
    }
    let (x, y) = ctl::cursor_in(h);
    let want = if get!(b, grab) == 1 { Hit::Before } else { Hit::After };
    if layout(h, b).hit(pos(b), x, y) == want {
        step(h, if want == Hit::Before { tl::TB_PAGEUP } else { tl::TB_PAGEDOWN });
    }
}

/// The button released or the capture lost: TB_THUMBPOSITION after a drag
/// that sent TB_THUMBTRACK, TB_ENDTRACK always (Learn), then
/// NM_RELEASEDCAPTURE.
fn end_track(h: u64, b: Block) {
    let t = get!(b, tracking);
    if t == T_NONE {
        return;
    }
    set!(b, tracking, T_NONE);
    im::KillTimer(h, TIMER_PAGE);
    hide_tip(h, b);
    if t == T_DRAGGED {
        scroll(h, tl::TB_THUMBPOSITION, pos(block(h)));
    }
    scroll(h, tl::TB_ENDTRACK, 0);
    ctl::notify_code(h, NM_RELEASEDCAPTURE);
    ctl::redraw(h);
}

// ------------------------------------------------------------ the tooltip

fn tool(h: u64, text: u64) -> TtToolInfoW {
    TtToolInfoW {
        cb_size: size_of::<TtToolInfoW>() as u32,
        flags: TIP_FLAGS,
        hwnd: nt_types::narrow(h),
        id: nt_types::narrow(h),
        text: nt_types::narrow(text),
        ..TtToolInfoW::default()
    }
}

fn add_tool(tip: u64, h: u64) {
    if tip == 0 {
        return;
    }
    let empty = [0u16; 1];
    let mut ti = tool(h, empty.as_ptr() as u64);
    im::SendMessageW(tip, TTM_ADDTOOLW, 0, GuestPtr::of(&mut ti).addr());
}

/// The position tooltip while the slider is dragged (Learn, "Trackbar
/// Tooltips"): a tracking tip beside the slider, on TBM_SETTIPSIDE's side.
fn show_tip(h: u64, b: Block) {
    let tip = get!(b, tip);
    if tip == 0 || ctl::style(h) & tl::TBS_TOOLTIPS == 0 {
        return;
    }
    let mut text = [0u16; 12];
    decimal(pos(b), &mut text);
    let mut ti = tool(h, text.as_ptr() as u64);
    let tp = GuestPtr::of(&mut ti).addr();
    im::SendMessageW(tip, TTM_UPDATETIPTEXTW, 0, tp);
    let size = im::SendMessageW(tip, TTM_GETBUBBLESIZE, 0, tp);
    let (w, hh) = (i32::from(size as u16), i32::from((size >> 16) as u16));
    let l = layout(h, b);
    let t = l.thumb(pos(b));
    let mut pts = [t.l, t.t, t.r, t.b];
    im::MapWindowPoints(h, 0, ptr::addr_of(&mut pts), 2);
    let (cx, cy) = ((pts[0] + pts[2]) / 2, (pts[1] + pts[3]) / 2);
    let side = match get!(b, tip_side) {
        0 if l.vertical() => tl::TBTS_LEFT,
        0 => tl::TBTS_TOP,
        s => s as u32 - 1,
    };
    let (x, y) = match side {
        tl::TBTS_LEFT => (pts[0] - w - 2, cy - hh / 2),
        tl::TBTS_RIGHT => (pts[2] + 2, cy - hh / 2),
        tl::TBTS_BOTTOM => (cx - w / 2, pts[3] + 2),
        _ => (cx - w / 2, pts[1] - hh - 2),
    };
    im::SendMessageW(tip, TTM_TRACKPOSITION, 0, ctl::pack(x, y));
    im::SendMessageW(tip, TTM_TRACKACTIVATE, 1, tp);
}

fn hide_tip(h: u64, b: Block) {
    let tip = get!(b, tip);
    if tip == 0 || ctl::style(h) & tl::TBS_TOOLTIPS == 0 {
        return;
    }
    let mut ti = tool(h, 0);
    im::SendMessageW(tip, TTM_TRACKACTIVATE, 0, GuestPtr::of(&mut ti).addr());
}

/// `v` in decimal into `out`, NUL-terminated.
fn decimal(v: i32, out: &mut [u16; 12]) {
    let mut digits = [0u16; 11];
    let mut n = 0;
    let mut u = (v as i64).unsigned_abs();
    loop {
        digits[n] = b'0' as u16 + (u % 10) as u16;
        n += 1;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    let mut k = 0;
    if v < 0 {
        out[0] = b'-' as u16;
        k = 1;
    }
    for i in (0..n).rev() {
        out[k] = digits[i];
        k += 1;
    }
    out[k] = 0;
}

// ------------------------------------------------------------ buddies

/// The buddies moved beside the trackbar, centred on it across the
/// channel's direction (D743, inferred).
fn place_buddies(h: u64, b: Block) {
    let vertical = ctl::style(h) & tl::TBS_VERT != 0;
    for (buddy, before) in [(get!(b, buddy_before), true), (get!(b, buddy_after), false)] {
        if buddy == 0 || im::IsWindow(buddy) == 0 {
            continue;
        }
        let parent = im::GetParent(buddy);
        let mut t = [0i32; 4];
        im::GetWindowRect(h, ptr::addr_of(&mut t));
        im::MapWindowPoints(0, parent, ptr::addr_of(&mut t), 2);
        let mut r = [0i32; 4];
        im::GetWindowRect(buddy, ptr::addr_of(&mut r));
        let (bw, bh) = (r[2] - r[0], r[3] - r[1]);
        let (x, y) = match (vertical, before) {
            (false, true) => (t[0] - bw, t[1] + (t[3] - t[1] - bh) / 2),
            (false, false) => (t[2], t[1] + (t[3] - t[1] - bh) / 2),
            (true, true) => (t[0] + (t[2] - t[0] - bw) / 2, t[1] - bh),
            (true, false) => (t[0] + (t[2] - t[0] - bw) / 2, t[3]),
        };
        // SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE.
        im::SetWindowPos(buddy, 0, x, y, 0, 0, 0x1 | 0x4 | 0x10);
    }
}

// ------------------------------------------------------------ drawing

/// The background: the parent's under TBS_TRANSPARENTBKGND (Learn), else
/// the brush the parent answers WM_CTLCOLORSTATIC with, the button face
/// when it answers none (D743, inferred).
fn background(h: u64, hdc: u64) {
    let c = ctl::client(h);
    if ctl::style(h) & tl::TBS_TRANSPARENTBKGND != 0 {
        ctl::parent_background(h, hdc);
        return;
    }
    let parent = common(ctl::block(h), cc::parent);
    let brush = if parent != 0 { im::SendMessageW(parent, WM_CTLCOLORSTATIC, hdc, h) } else { 0 };
    if brush != 0 {
        let mut a = ctl::arr(c);
        im::FillRect(hdc, ptr::addr_of(&mut a), brush);
    } else {
        ctl::fill(hdc, c, COLOR_BTNFACE);
    }
}

fn draw_channel(h: u64, b: Block, hdc: u64, l: &Layout) {
    let r = l.channel();
    ctl::fill(hdc, r, COLOR_BTNHIGHLIGHT);
    ctl::edge(hdc, r, EDGE_SUNKEN, BF_RECT);
    if ctl::style(h) & tl::TBS_ENABLESELRANGE != 0 {
        let (s, e) = (geti!(b, sel_start), geti!(b, sel_end));
        if e > s {
            let (a0, a1) = (l.coord(s), l.coord(e) + 1);
            let mid = if l.vertical() { (r.l + r.r) / 2 } else { (r.t + r.b) / 2 };
            ctl::fill(hdc, l.rect(a0, a1, mid - 1, mid + 1), COLOR_HIGHLIGHT);
        }
    }
}

/// A selection end's triangle on the tick-mark side of `tic`.
fn triangle(hdc: u64, l: &Layout, tic: Rect, before: bool) {
    let (a, c0, c1) = if l.vertical() { (tic.t, tic.l, tic.r) } else { (tic.l, tic.t, tic.b) };
    for k in 0..(c1 - c0) {
        // Widest next to the slider.
        let w = if before { k } else { c1 - c0 - 1 - k };
        ctl::fill(hdc, l.rect(a - w, a + w + 1, c0 + k, c0 + k + 1), COLOR_BTNTEXT);
    }
}

fn draw_tics(h: u64, b: Block, hdc: u64, l: &Layout) {
    let sel = ctl::style(h) & tl::TBS_ENABLESELRANGE != 0;
    let (s, e) = (geti!(b, sel_start), geti!(b, sel_end));
    let mark = |p: i32| {
        for r in l.tic(p).into_iter().flatten() {
            ctl::fill(hdc, r, COLOR_BTNTEXT);
        }
    };
    mark(l.min);
    let a = tics(b);
    for i in 0..tic_count(b) {
        mark(a.at(i).read() as i32);
    }
    mark(l.max);
    if sel && e > s {
        for p in [s, e] {
            for (i, r) in l.tic(p).into_iter().enumerate() {
                if let Some(r) = r {
                    triangle(hdc, l, r, i == 0);
                }
            }
        }
    }
}

/// The slider: the button face with a raised edge, pointing toward its
/// tick marks unless TBS_BOTH.
fn draw_thumb(hdc: u64, l: &Layout, t: Rect) {
    let vertical = l.vertical();
    let (a0, a1, c0, c1) = if vertical { (t.t, t.b, t.l, t.r) } else { (t.l, t.r, t.t, t.b) };
    let Some(point) = l.points() else {
        ctl::fill(hdc, t, COLOR_BTNFACE);
        ctl::edge(hdc, t, EDGE_RAISED, BF_RECT);
        return;
    };
    let p = ((a1 - a0) / 2).min((c1 - c0) / 2).max(0);
    let (body, open) = match (point, vertical) {
        (Point::After, false) => (l.rect(a0, a1, c0, c1 - p), BF_LEFT | BF_TOP | BF_RIGHT),
        (Point::Before, false) => (l.rect(a0, a1, c0 + p, c1), BF_LEFT | BF_BOTTOM | BF_RIGHT),
        (Point::After, true) => (l.rect(a0, a1, c0, c1 - p), BF_LEFT | BF_TOP | BF_BOTTOM),
        (Point::Before, true) => (l.rect(a0, a1, c0 + p, c1), BF_TOP | BF_RIGHT | BF_BOTTOM),
    };
    ctl::fill(hdc, body, COLOR_BTNFACE);
    ctl::edge(hdc, body, EDGE_RAISED, open);
    // The point, a row at a time: its first pixel lit, its last dark.
    for k in 0..p {
        let c = if point == Point::After { c1 - p + k } else { c0 + p - 1 - k };
        let (s, e) = (a0 + k, a1 - k);
        if e <= s {
            break;
        }
        ctl::fill(hdc, l.rect(s, e, c, c + 1), COLOR_BTNFACE);
        ctl::fill(hdc, l.rect(s, s + 1, c, c + 1), COLOR_BTNHIGHLIGHT);
        ctl::fill(hdc, l.rect(e - 1, e, c, c + 1), COLOR_3DDKSHADOW);
    }
}

fn paint(h: u64, hdc: u64) {
    let b = block(h);
    if b.is_null() {
        return;
    }
    background(h, hdc);
    let mut nm = NmCustomDraw::default();
    let p = GuestPtr::of(&mut nm).addr();
    let c = ctl::client(h);
    let first = ctl::custom_draw(h, p, CDDS_PREPAINT, hdc, c, 0, 0, 0);
    if first & CDRF_SKIPDEFAULT != 0 {
        return;
    }
    for item in [tl::TBCD_CHANNEL, tl::TBCD_TICS, tl::TBCD_THUMB] {
        // The block and the layout read again after each stage the parent
        // saw (it may change or destroy the trackbar).
        let b = block(h);
        if b.is_null() {
            return;
        }
        let style = ctl::style(h);
        let l = layout(h, b);
        let (r, state) = match item {
            tl::TBCD_CHANNEL => (l.channel(), 0),
            tl::TBCD_TICS if style & tl::TBS_NOTICKS != 0 => continue,
            tl::TBCD_TICS => (l.client(), 0),
            _ if style & tl::TBS_NOTHUMB != 0 => continue,
            _ => {
                let t = get!(b, tracking);
                let mut s = 0;
                if t == T_DRAG || t == T_DRAGGED {
                    s |= CDIS_SELECTED;
                }
                if im::IsWindowEnabled(h) == 0 {
                    s |= CDIS_DISABLED;
                }
                if im::GetFocus() == h {
                    s |= CDIS_FOCUS;
                }
                (l.thumb(pos(b)), s)
            }
        };
        let answer = if first & CDRF_NOTIFYITEMDRAW != 0 {
            ctl::custom_draw(h, p, CDDS_ITEM | CDDS_PREPAINT, hdc, r, item, state, 0)
        } else {
            0
        };
        let b = block(h);
        if b.is_null() {
            return;
        }
        if answer & CDRF_SKIPDEFAULT == 0 {
            let l = layout(h, b);
            match item {
                tl::TBCD_CHANNEL => draw_channel(h, b, hdc, &l),
                tl::TBCD_TICS => draw_tics(h, b, hdc, &l),
                _ => draw_thumb(hdc, &l, l.thumb(pos(b))),
            }
        }
        if answer & CDRF_NOTIFYPOSTPAINT != 0 {
            ctl::custom_draw(h, p, CDDS_ITEM | CDDS_POSTPAINT, hdc, r, item, state, 0);
        }
    }
    // A focus rectangle, unless the keyboard cues hide it (UISF_HIDEFOCUS).
    if im::GetFocus() == h && im::SendMessageW(h, WM_QUERYUISTATE, 0, 0) & 1 == 0 {
        let mut a = ctl::arr(ctl::client(h));
        im::DrawFocusRect(hdc, ptr::addr_of(&mut a));
    }
    if first & CDRF_NOTIFYPOSTPAINT != 0 {
        ctl::custom_draw(h, p, CDDS_POSTPAINT, hdc, c, 0, 0, 0);
    }
}

// ------------------------------------------------------------ the class

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    // CS_DBLCLKS | CS_GLOBALCLASS (D743, as D440's classes).
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

fn redraw_if(h: u64, wp: u64) {
    if wp & 0xFFFF_FFFF != 0 {
        ctl::redraw(h);
    }
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let b = block(h);
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, (size_of::<Trackbar>() / 8) as u64) {
                return 0;
            }
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            // The defaults Learn's WM_CREATE row names (D743).
            seti!(b, line, 1);
            seti!(b, freq, 1);
            set_range(h, b, tl::DEFAULT_MIN, tl::DEFAULT_MAX, false);
            if ctl::style(h) & tl::TBS_TOOLTIPS != 0 {
                let tip = ctl::make_tooltip(h);
                set!(b, tip, tip);
                set!(b, own_tip, 1);
                add_tool(tip, h);
            }
            0
        }
        WM_DESTROY => {
            if get!(b, own_tip) != 0 && get!(b, tip) != 0 {
                im::DestroyWindow(get!(b, tip));
            }
            set!(b, tip, 0);
            if !b.is_null() {
                tics(b).clear();
            }
            0
        }
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            ctl::destroy_block(h);
            r
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, hdc)),
        WM_ERASEBKGND => {
            background(h, wp);
            1
        }
        WM_SIZE => {
            place_buddies(h, b);
            ctl::redraw(h);
            0
        }
        WM_STYLECHANGED => {
            auto_tics(h, b);
            ctl::redraw(h);
            0
        }
        WM_ENABLE | WM_SETFOCUS | WM_KILLFOCUS => {
            ctl::redraw(h);
            0
        }
        WM_SETFONT => {
            set_common(b.addr(), cc::font, wp);
            0
        }
        WM_GETFONT => common(b.addr(), cc::font),
        WM_GETDLGCODE => 0x1, // DLGC_WANTARROWS (Learn)
        WM_KEYDOWN => {
            if im::IsWindowEnabled(h) != 0
                && let Some(code) = tl::key_code(wp as u32, ctl::style(h))
            {
                step(h, code);
            }
            0
        }
        WM_KEYUP => {
            if tl::key_code(wp as u32, ctl::style(h)).is_some() {
                scroll(h, tl::TB_ENDTRACK, 0);
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            press(h, b, lp);
            0
        }
        WM_MOUSEMOVE => {
            drag(h, b, lp);
            0
        }
        WM_TIMER if wp == TIMER_PAGE => {
            repeat(h, b);
            0
        }
        WM_LBUTTONUP => {
            if get!(b, tracking) != T_NONE {
                end_track(h, b);
                if im::GetCapture() == h {
                    im::ReleaseCapture();
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            end_track(h, b);
            0
        }
        WM_NOTIFY => ctl::forward(h, m, wp, lp),
        WM_NOTIFYFORMAT => ctl::notify_format(h, b.addr(), lp),
        TBM_GETPOS => u64::from(pos(b) as u32),
        TBM_GETRANGEMIN => u64::from(geti!(b, min) as u32),
        TBM_GETRANGEMAX => u64::from(geti!(b, max) as u32),
        TBM_SETPOS | TBM_SETPOSNOTIFY => {
            if b.is_null() {
                return 0;
            }
            let to = tl::clamp(lp as u32 as i32, geti!(b, min), geti!(b, max));
            let moved = to != pos(b);
            seti!(b, pos, to);
            if m == TBM_SETPOSNOTIFY {
                if moved {
                    ctl::redraw(h);
                }
                scroll(h, tl::TB_THUMBPOSITION, to);
            } else if wp & 0xFFFF_FFFF != 0 && moved {
                ctl::redraw(h);
            }
            0
        }
        TBM_SETRANGE => {
            if !b.is_null() {
                set_range(h, b, i32::from(lp as u16), i32::from((lp >> 16) as u16), wp & 0xFFFF_FFFF != 0);
            }
            0
        }
        TBM_SETRANGEMIN | TBM_SETRANGEMAX => {
            if !b.is_null() {
                let v = lp as u32 as i32;
                let (min, max) = if m == TBM_SETRANGEMIN { (v, geti!(b, max)) } else { (geti!(b, min), v) };
                set_range(h, b, min, max, wp & 0xFFFF_FFFF != 0);
            }
            0
        }
        TBM_SETLINESIZE | TBM_SETPAGESIZE => {
            let old = if m == TBM_SETLINESIZE { get!(b, line) } else { get!(b, page) };
            if m == TBM_SETLINESIZE {
                seti!(b, line, lp as u32 as i32);
            } else {
                seti!(b, page, lp as u32 as i32);
            }
            old & 0xFFFF_FFFF
        }
        TBM_GETLINESIZE => get!(b, line) & 0xFFFF_FFFF,
        TBM_GETPAGESIZE => get!(b, page) & 0xFFFF_FFFF,
        TBM_SETTIC => {
            let v = lp as u32 as i32;
            if b.is_null() || v < geti!(b, min) || v > geti!(b, max) {
                return 0;
            }
            match tics(b).insert(tic_count(b)) {
                Some(at) => {
                    at.write(v as u32);
                    ctl::redraw(h);
                    1
                }
                None => 0,
            }
        }
        TBM_GETTIC => {
            let i = wp as usize;
            if i < tic_count(b) { u64::from(tics(b).at(i).read()) } else { u64::MAX }
        }
        TBM_GETTICPOS => {
            let i = wp as usize;
            if i < tic_count(b) {
                let v = tics(b).at(i).read() as i32;
                u64::from(layout(h, b).coord(v) as u32)
            } else {
                u64::MAX
            }
        }
        TBM_GETNUMTICS => tl::num_tics(ctl::style(h), tic_count(b)) as u64,
        TBM_GETPTICS => {
            if tic_count(b) == 0 {
                0
            } else {
                tics(b).base()
            }
        }
        TBM_CLEARTICS => {
            if !b.is_null() {
                tics(b).clear();
            }
            redraw_if(h, wp);
            0
        }
        TBM_SETTICFREQ => {
            if ctl::style(h) & tl::TBS_AUTOTICKS != 0 {
                seti!(b, freq, wp as u32 as i32);
                auto_tics(h, b);
                ctl::redraw(h);
            }
            0
        }
        TBM_SETSEL | TBM_SETSELSTART | TBM_SETSELEND => {
            if ctl::style(h) & tl::TBS_ENABLESELRANGE == 0 {
                return 0;
            }
            match m {
                TBM_SETSEL => {
                    seti!(b, sel_start, i32::from(lp as u16));
                    seti!(b, sel_end, i32::from((lp >> 16) as u16));
                }
                TBM_SETSELSTART => seti!(b, sel_start, lp as u32 as i32),
                _ => seti!(b, sel_end, lp as u32 as i32),
            }
            redraw_if(h, wp);
            0
        }
        TBM_GETSELSTART => get!(b, sel_start) & 0xFFFF_FFFF,
        TBM_GETSELEND => get!(b, sel_end) & 0xFFFF_FFFF,
        TBM_CLEARSEL => {
            seti!(b, sel_start, 0);
            seti!(b, sel_end, 0);
            redraw_if(h, wp);
            0
        }
        TBM_GETTHUMBRECT => {
            if lp != 0 && !b.is_null() {
                ctl::write_rect(lp, layout(h, b).thumb(pos(b)));
            }
            0
        }
        TBM_GETCHANNELRECT => {
            if lp != 0 && !b.is_null() {
                ctl::write_rect(lp, layout(h, b).channel());
            }
            0
        }
        TBM_SETTHUMBLENGTH => {
            if ctl::style(h) & tl::TBS_FIXEDLENGTH != 0 {
                seti!(b, thumb_len, wp as u32 as i32);
                ctl::redraw(h);
            }
            0
        }
        TBM_GETTHUMBLENGTH => u64::from(layout(h, b).thumb_length() as u32),
        TBM_SETTOOLTIPS => {
            if get!(b, own_tip) != 0 && get!(b, tip) != 0 && get!(b, tip) != wp {
                im::DestroyWindow(get!(b, tip));
            }
            set!(b, own_tip, 0);
            set!(b, tip, wp);
            add_tool(wp, h);
            0
        }
        TBM_GETTOOLTIPS => {
            if ctl::style(h) & tl::TBS_TOOLTIPS == 0 {
                0
            } else {
                get!(b, tip)
            }
        }
        TBM_SETTIPSIDE => {
            let old = match get!(b, tip_side) {
                0 if ctl::style(h) & tl::TBS_VERT != 0 => tl::TBTS_LEFT,
                0 => tl::TBTS_TOP,
                s => s as u32 - 1,
            };
            set!(b, tip_side, (wp & 3) + 1);
            u64::from(old)
        }
        TBM_SETBUDDY => {
            let old = if wp & 0xFFFF_FFFF != 0 { get!(b, buddy_before) } else { get!(b, buddy_after) };
            if wp & 0xFFFF_FFFF != 0 {
                set!(b, buddy_before, lp);
            } else {
                set!(b, buddy_after, lp);
            }
            place_buddies(h, b);
            old
        }
        TBM_GETBUDDY => {
            if wp & 0xFFFF_FFFF != 0 {
                get!(b, buddy_before)
            } else {
                get!(b, buddy_after)
            }
        }
        CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => 1,
        CCM_GETVERSION => {
            if crate::v6() {
                6
            } else {
                5
            }
        }
        CCM_SETWINDOWTHEME => 0,
        _ => im::DefWindowProcW(h, m, wp, lp),
    }
}
