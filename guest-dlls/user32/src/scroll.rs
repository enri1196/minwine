//! Scroll bars (M9 Task 26, D371, D395): a window's bars and the ScrollBar
//! class, their functions, DefWindowProc's drawing and tracking of a
//! window's bars, ScrollWindow(Ex), and DefWindowProc's frame of a child
//! window. Their state is the NT layer's (op::SCROLL), by
//! `controls::scroll`'s rules (run r3 `ctl-sb-*`, `ctl-win-*`).

use crate::old::ptr::GuestPtr;
use crate::old::rect::Rc;
use crate::old::{call_e, ptr};
use controls::scroll::{self as sb, Bar};
use guest_common::field;
use nt_types::abi::{Msg, ScrollBarInfo, ScrollInfo};
use nt_types::window::{self as op, ScrollState, scroll as sel};
use nt_types::{Ptr, SPtr, winevent as we};

const SB_HORZ: u32 = 0;
const SB_VERT: u32 = 1;
const SB_CTL: u32 = 2;
const SB_BOTH: u32 = 3;

const WM_PAINT: u32 = 0x0F;
const WM_ERASEBKGND: u32 = 0x14;
const WM_ENABLE: u32 = 0x0A;
const WM_GETDLGCODE: u32 = 0x87;
const WM_KEYDOWN: u32 = 0x100;
const WM_HSCROLL: u32 = 0x114;
const WM_VSCROLL: u32 = 0x115;
const WM_TIMER: u32 = 0x113;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_LBUTTONDOWN: u32 = 0x201;
const WM_LBUTTONUP: u32 = 0x202;
const WM_LBUTTONDBLCLK: u32 = 0x203;
const WM_CTLCOLORSCROLLBAR: u32 = 0x137;

const SBM_SETPOS: u32 = 0xE0;
const SBM_GETPOS: u32 = 0xE1;
const SBM_SETRANGE: u32 = 0xE2;
const SBM_GETRANGE: u32 = 0xE3;
const SBM_ENABLE_ARROWS: u32 = 0xE4;
const SBM_SETRANGEREDRAW: u32 = 0xE6;
const SBM_SETSCROLLINFO: u32 = 0xE9;
const SBM_GETSCROLLINFO: u32 = 0xEA;
const SBM_GETSCROLLBARINFO: u32 = 0xEB;

const SBS_VERT: u32 = 0x1;
const SBS_SIZEBOX: u32 = 0x8;
const SBS_SIZEGRIP: u32 = 0x10;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
const WS_BORDER: u32 = 0x0080_0000;
const WS_DLGFRAME: u32 = 0x0040_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_DISABLED: u32 = 0x0800_0000;
const WS_EX_DLGMODALFRAME: u32 = 0x1;
const WS_EX_CLIENTEDGE: u32 = 0x200;
const WS_EX_STATICEDGE: u32 = 0x2_0000;

/// SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE |
/// SWP_FRAMECHANGED (run r3 ctl-win-setinfo-hidden-bar-trace posing:0x37).
const SWP_FRAME: u32 = 0x37;
const SB_THUMBPOSITION: u32 = 4;
const SB_THUMBTRACK: u32 = 5;
const SB_TOP: u32 = 6;
const SB_BOTTOM: u32 = 7;
const SB_ENDSCROLL: u32 = 8;
const INVALID_SCROLLBAR_RANGE: u32 = 1448;
const INVALID_PARAMETER: u32 = 87;
const COLOR_SCROLLBAR: i32 = 0;
const COLOR_3DFACE: i32 = 15;
const COLOR_WINDOWFRAME: u64 = 6;
const STATE_SYSTEM_UNAVAILABLE: u32 = 0x1;
const STATE_SYSTEM_INVISIBLE: u32 = 0x8000;
/// The repeat timer while an arrow or the track is held.
const REPEAT_TIMER: u64 = 0xFFFF_5C01;
/// The first repeat (D395) and the repeats after it: run r5 holds an arrow
/// 700 ms for six SB_LINEDOWN, the press's and five repeats
/// (`sb-lines-ctl-arrow-hold 6`, `sb-lines-win-arrow-hold 6`, D449).
const FIRST_REPEAT_MS: u32 = 400;
const REPEAT_MS: u32 = 65;

const SCROLLBAR: &[u16] = &[83, 99, 114, 111, 108, 108, 66, 97, 114, 0];

/// Register ScrollBar: style 0x88, 80 extra bytes, the arrow (run r3
/// ctl-classinfo-scrollbar).
pub(crate) fn register(instance: u64) {
    let p = scrollbar_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    crate::old::controls::class(SCROLLBAR, 0x88, p as usize as u64, instance, crate::old::controls::ARROW, 80);
}

// ------------------------------------------------------------ state

/// A bar as the NT layer keeps it, and whether it shows.
#[derive(Clone, Copy)]
struct State {
    bar: Bar,
    shown: bool,
}

fn state(h: u64, bar: u32) -> Result<State, u32> {
    let mut v = ScrollState::default();
    let (ok, e) = call_e(op::SCROLL, &[sel::INFO, h, u64::from(bar), ptr::addr_of(&mut v)]);
    if ok == 0 {
        return Err(if e != 0 { e } else { INVALID_PARAMETER });
    }
    Ok(State {
        bar: Bar { min: v.min, max: v.max, page: v.page, pos: v.pos, track: v.track, disabled: v.disabled },
        shown: v.shown != 0,
    })
}

/// SetScrollInfo's change in the NT layer: the position, and whether the
/// bar was shown or hidden.
fn set(h: u64, bar: u32, mask: u32, min: i32, max: i32, page: u32, pos: i32) -> Result<(i32, bool), u32> {
    let mut changed = 0u32;
    let (v, e) = call_e(
        op::SCROLL,
        &[
            sel::SET,
            h,
            u64::from(bar),
            u64::from(mask),
            min as i64 as u64,
            max as i64 as u64,
            u64::from(page),
            pos as i64 as u64,
            ptr::addr_of(&mut changed),
        ],
    );
    if e != 0 {
        return Err(e);
    }
    Ok((v as u32 as i32, changed != 0))
}

fn style(h: u64) -> u32 {
    crate::old::GetWindowLongW(nt_types::narrow(h), -16)
}

/// After a window's bars were shown or hidden: its frame again (run r3
/// ctl-win-showscrollbar-both-trace: posing 0x37, nccalc, posed, size).
fn frame_changed(h: u64) {
    crate::old::geometry::set_window_pos(h, 0, 0, 0, 0, 0, SWP_FRAME, 0);
}

// ------------------------------------------------------------ SCROLLINFO

/// The mask, range, page and position: field by field, `cbSize` unread
/// (ctl-sb-setinfo-bad-cbsize) and `nTrackPos` not read.
fn read_info(si: u64) -> (u32, i32, i32, u32, i32) {
    let si = GuestPtr::<ScrollInfo>::new(si);
    (
        field!(si, ScrollInfo.mask).read(),
        field!(si, ScrollInfo.min).read(),
        field!(si, ScrollInfo.max).read(),
        field!(si, ScrollInfo.page).read(),
        field!(si, ScrollInfo.pos).read(),
    )
}

/// The fields `fMask` asks for, each a store of its own (D688 rule 10).
fn write_info(si: u64, b: &Bar) {
    let si = GuestPtr::<ScrollInfo>::new(si);
    let mask = field!(si, ScrollInfo.mask).read();
    if mask & sb::SIF_RANGE != 0 {
        field!(si, ScrollInfo.min).write(b.min);
        field!(si, ScrollInfo.max).write(b.max);
    }
    if mask & sb::SIF_PAGE != 0 {
        field!(si, ScrollInfo.page).write(b.page);
    }
    if mask & sb::SIF_POS != 0 {
        field!(si, ScrollInfo.pos).write(b.pos);
    }
    if mask & sb::SIF_TRACKPOS != 0 {
        field!(si, ScrollInfo.track_pos).write(b.track);
    }
}

/// A SCROLLINFO local for SetScrollInfo: `mask`'s fields set.
fn info(mask: u32, min: i32, max: i32, page: u32, pos: i32) -> ScrollInfo {
    ScrollInfo { cb_size: core::mem::size_of::<ScrollInfo>() as u32, mask, min, max, page, pos, track_pos: 0 }
}

// ------------------------------------------------------------ functions

/// GetScrollInfo: SBM_GETSCROLLINFO for SB_CTL; a window with no bars is
/// ERROR_NO_SCROLLBARS (run r3 ctl-win-no-scrollbars 0 1447).
#[unsafe(no_mangle)]
pub extern "system" fn GetScrollInfo(h: SPtr, bar: i32, si: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let si = nt_types::wide(si);
    if si == 0 {
        ptr::set_last_error(INVALID_PARAMETER);
        return 0;
    }
    if bar as u32 == SB_CTL {
        return crate::old::SendMessageW(nt_types::narrow(h), SBM_GETSCROLLINFO, 0, nt_types::narrow(si)) as u32;
    }
    match state(h, bar as u32) {
        Ok(s) => {
            write_info(si, &s.bar);
            1
        }
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// SetScrollInfo: the new position. A scroll bar control is sent
/// SBM_SETSCROLLINFO (run r3 ctl-sb-setinfo-trace); a window's bar shows or hides as
/// it can scroll, its frame recalculated, and the call ends with last
/// error 0 (ctl-win-setinfo 30 0). The size field is not checked
/// (ctl-sb-setinfo-bad-cbsize 91 5).
#[unsafe(no_mangle)]
pub extern "system" fn SetScrollInfo(h: SPtr, bar: i32, si: Ptr, redraw: u32) -> i32 {
    let h = nt_types::wide_s(h);
    let si = nt_types::wide(si);
    if si == 0 {
        ptr::set_last_error(INVALID_PARAMETER);
        return 0;
    }
    if bar as u32 == SB_CTL {
        return crate::old::SendMessageW(
            nt_types::narrow(h),
            SBM_SETSCROLLINFO,
            nt_types::narrow(u64::from(redraw)),
            nt_types::narrow(si),
        ) as i32;
    }
    let (mask, min, max, page, pos) = read_info(si);
    match set(h, bar as u32, mask, min, max, page, pos) {
        Ok((pos, changed)) => {
            if changed {
                frame_changed(h);
            } else if redraw != 0 {
                redraw_window_bars(h);
            }
            ptr::set_last_error(0);
            pos
        }
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetScrollPos(h: SPtr, bar: i32) -> i32 {
    let h = nt_types::wide_s(h);
    if bar as u32 == SB_CTL {
        return crate::old::SendMessageW(nt_types::narrow(h), SBM_GETPOS, 0, 0) as i32;
    }
    match state(h, bar as u32) {
        Ok(s) => s.bar.pos,
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// SetScrollPos: the previous position (run r3 ctl-sb-setpos 91 5).
#[unsafe(no_mangle)]
pub extern "system" fn SetScrollPos(h: SPtr, bar: i32, pos: i32, redraw: u32) -> i32 {
    let h = nt_types::wide_s(h);
    if bar as u32 == SB_CTL {
        return crate::old::SendMessageW(
            nt_types::narrow(h),
            SBM_SETPOS,
            nt_types::narrow(pos as i64 as u64),
            nt_types::narrow(u64::from(redraw)),
        ) as i32;
    }
    let old = match state(h, bar as u32) {
        Ok(s) => s.bar.pos,
        Err(e) => {
            ptr::set_last_error(e);
            return 0;
        }
    };
    let mut si = info(sb::SIF_POS, 0, 0, 0, pos);
    SetScrollInfo(nt_types::narrow(h), bar, nt_types::narrow(GuestPtr::of(&mut si).addr()), redraw);
    old
}

/// GetScrollRange: TRUE, the range in `min` and `max` (run r3
/// ctl-sb-range 0 100).
#[unsafe(no_mangle)]
pub extern "system" fn GetScrollRange(h: SPtr, bar: i32, min: Ptr, max: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let min = nt_types::wide(min);
    let max = nt_types::wide(max);
    if min == 0 || max == 0 {
        ptr::set_last_error(INVALID_PARAMETER);
        return 0;
    }
    if bar as u32 == SB_CTL {
        crate::old::SendMessageW(nt_types::narrow(h), SBM_GETRANGE, nt_types::narrow(min), nt_types::narrow(max));
        return 1;
    }
    match state(h, bar as u32) {
        Ok(s) => {
            ptr::write_u32(min, s.bar.min as u32);
            ptr::write_u32(max, s.bar.max as u32);
            1
        }
        Err(e) => {
            ptr::write_u32(min, 0);
            ptr::write_u32(max, 0);
            ptr::set_last_error(e);
            0
        }
    }
}

/// SetScrollRange: a range wider than a 32-bit position is
/// ERROR_INVALID_SCROLLBAR_RANGE (Windows documentation).
#[unsafe(no_mangle)]
pub extern "system" fn SetScrollRange(h: SPtr, bar: i32, min: i32, max: i32, redraw: u32) -> u32 {
    let h = nt_types::wide_s(h);
    if i64::from(max) - i64::from(min) > i64::from(i32::MAX) {
        ptr::set_last_error(INVALID_SCROLLBAR_RANGE);
        return 0;
    }
    if bar as u32 == SB_CTL {
        let m = if redraw != 0 { SBM_SETRANGEREDRAW } else { SBM_SETRANGE };
        crate::old::SendMessageW(
            nt_types::narrow(h),
            m,
            nt_types::narrow(min as i64 as u64),
            nt_types::narrow(max as i64 as u64),
        );
        return 1;
    }
    let mut si = info(sb::SIF_RANGE, min, max, 0, 0);
    SetScrollInfo(nt_types::narrow(h), bar, nt_types::narrow(GuestPtr::of(&mut si).addr()), redraw);
    u32::from(ptr::last_error() == 0)
}

/// ShowScrollBar: TRUE; a change recalculates the frame, none sends
/// nothing (run r3 ctl-win-showscrollbar-false-trace).
#[unsafe(no_mangle)]
pub extern "system" fn ShowScrollBar(h: SPtr, bar: i32, show: u32) -> u32 {
    let h = nt_types::wide_s(h);
    if bar as u32 == SB_CTL {
        crate::old::ShowWindow(nt_types::narrow(h), if show != 0 { 5 } else { 0 });
        return 1;
    }
    let (v, e) = call_e(op::SCROLL, &[sel::SHOW, h, u64::from(bar as u32), u64::from(show != 0)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if v != 0 {
        frame_changed(h);
    }
    1
}

/// EnableScrollBar: nonzero when an arrow changed.
#[unsafe(no_mangle)]
pub extern "system" fn EnableScrollBar(h: SPtr, bar: u32, arrows: u32) -> u32 {
    let h = nt_types::wide_s(h);
    if bar == SB_CTL {
        return crate::old::SendMessageW(nt_types::narrow(h), SBM_ENABLE_ARROWS, nt_types::narrow(u64::from(arrows)), 0)
            as u32;
    }
    let (v, e) = call_e(op::SCROLL, &[sel::ENABLE, h, u64::from(bar), u64::from(arrows)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if v != 0 {
        redraw_window_bars(h);
    }
    v as u32
}

/// GetScrollBarInfo: OBJID_HSCROLL, OBJID_VSCROLL, or OBJID_CLIENT of a
/// scroll bar control (sent SBM_GETSCROLLBARINFO); cbSize must be 60.
#[unsafe(no_mangle)]
pub extern "system" fn GetScrollBarInfo(h: SPtr, id: i32, sbi: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let sbi = nt_types::wide(sbi);
    if sbi == 0 || field!(GuestPtr::<ScrollBarInfo>::new(sbi), ScrollBarInfo.cb_size).read() != 60 {
        ptr::set_last_error(INVALID_PARAMETER);
        return 0;
    }
    match id {
        -4 => crate::old::SendMessageW(nt_types::narrow(h), SBM_GETSCROLLBARINFO, 0, nt_types::narrow(sbi)) as u32,
        -5 | -6 => {
            let bar = if id == -5 { SB_VERT } else { SB_HORZ };
            let s = match state(h, bar) {
                Ok(s) => s,
                Err(e) => {
                    ptr::set_last_error(e);
                    return 0;
                }
            };
            let Some(g) = WindowBars::of(h) else { return 0 };
            let mut r = if bar == SB_VERT { g.vert() } else { g.horz() };
            let mut wr = [0i32; 4];
            crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
            r = Rc { l: r.l + wr[0], t: r.t + wr[1], r: r.r + wr[0], b: r.b + wr[1] };
            fill_barinfo(sbi, r, bar == SB_VERT, &s);
            1
        }
        _ => {
            ptr::set_last_error(INVALID_PARAMETER);
            0
        }
    }
}

/// SCROLLBARINFO for a bar at screen rectangle `r`: every field but
/// `cbSize`, in order, each a store of its own (D688 rule 10).
fn fill_barinfo(sbi: u64, r: Rc, vertical: bool, s: &State) {
    let (len, thick) = if vertical { (r.b - r.t, r.r - r.l) } else { (r.r - r.l, r.b - r.t) };
    let p = sb::parts(&s.bar, len, thick);
    let sbi = GuestPtr::<ScrollBarInfo>::new(sbi);
    field!(sbi, ScrollBarInfo.rc_scroll_bar).write(r.abi());
    field!(sbi, ScrollBarInfo.dxy_line_button).write(p.arrow);
    field!(sbi, ScrollBarInfo.xy_thumb_top).write(p.thumb.0);
    field!(sbi, ScrollBarInfo.xy_thumb_bottom).write(p.thumb.1);
    field!(sbi, ScrollBarInfo.reserved).write(0);
    let mut st = [0u32; 6];
    if !s.shown {
        st[0] = STATE_SYSTEM_INVISIBLE;
    } else if s.bar.disabled == sb::DISABLE_BOTH {
        st[0] = STATE_SYSTEM_UNAVAILABLE;
    }
    if s.bar.disabled & sb::DISABLE_LTUP != 0 {
        st[1] = STATE_SYSTEM_UNAVAILABLE;
    }
    if s.bar.disabled & sb::DISABLE_RTDN != 0 {
        st[5] = STATE_SYSTEM_UNAVAILABLE;
    }
    if p.thumb.0 == p.thumb.1 {
        st[2] = STATE_SYSTEM_INVISIBLE;
        st[3] = STATE_SYSTEM_INVISIBLE;
        st[4] = STATE_SYSTEM_INVISIBLE;
    }
    field!(sbi, ScrollBarInfo.rgstate).write(st);
}

// ------------------------------------------------------------ drawing

fn fill(hdc: u64, r: Rc, brush: u64) {
    if r.empty() || brush == 0 {
        return;
    }
    let mut b = r.abi();
    let _ = call_e(op::GDI_FILL_RECT, &[hdc, ptr::addr_of(&mut b), brush]);
}

/// Draw a bar in `r`: its arrows, its track in `track`, its thumb.
fn draw_bar(hdc: u64, r: Rc, vertical: bool, bar: &Bar, track: u64, inactive: bool) {
    let (len, thick) = if vertical { (r.b - r.t, r.r - r.l) } else { (r.r - r.l, r.b - r.t) };
    if len <= 0 || thick <= 0 {
        return;
    }
    let p = sb::parts(bar, len, thick);
    let seg = |a: i32, b: i32| {
        if vertical { Rc { t: r.t + a, b: r.t + b, ..r } } else { Rc { l: r.l + a, r: r.l + b, ..r } }
    };
    let off = inactive || !bar.scrollable();
    let gray = |bit: u32| if off || bar.disabled & bit != 0 { 0x100 } else { 0 };
    let mut a = seg(0, p.arrow).abi();
    crate::old::draw::DrawFrameControl(
        nt_types::narrow(hdc),
        nt_types::narrow(ptr::addr_of(&mut a)),
        3,
        if vertical { 0 } else { 2 } | gray(sb::DISABLE_LTUP),
    );
    let mut b = seg(len - p.arrow, len).abi();
    crate::old::draw::DrawFrameControl(
        nt_types::narrow(hdc),
        nt_types::narrow(ptr::addr_of(&mut b)),
        3,
        if vertical { 1 } else { 3 } | gray(sb::DISABLE_RTDN),
    );
    fill(hdc, seg(p.arrow, len - p.arrow), track);
    if p.thumb.0 != p.thumb.1 && !off {
        let mut t = seg(p.thumb.0, p.thumb.1).abi();
        crate::old::draw::DrawFrameControl(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut t)), 4, 0x10);
    }
}

/// A window's bars in window coordinates.
struct WindowBars {
    client: Rc,
    vx: i32,
    hy: i32,
}

impl WindowBars {
    fn of(h: u64) -> Option<WindowBars> {
        let st = style(h);
        if st & (WS_VSCROLL | WS_HSCROLL) == 0 {
            return None;
        }
        let mut wr = [0i32; 4];
        if crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr))) == 0 {
            return None;
        }
        let mut pt = [0i32; 2];
        crate::old::geometry::ClientToScreen(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut pt)));
        let mut cr = [0i32; 4];
        crate::old::GetClientRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut cr)));
        let (x, y) = (pt[0] - wr[0], pt[1] - wr[1]);
        let d = crate::old::geometry::GetDpiForWindow(nt_types::narrow(h));
        let vx = if st & WS_VSCROLL != 0 { crate::old::geometry::GetSystemMetricsForDpi(2, d) } else { 0 };
        let hy = if st & WS_HSCROLL != 0 { crate::old::geometry::GetSystemMetricsForDpi(3, d) } else { 0 };
        Some(WindowBars { client: Rc { l: x, t: y, r: x + cr[2], b: y + cr[3] }, vx, hy })
    }

    fn vert(&self) -> Rc {
        let c = self.client;
        Rc { l: c.r, t: c.t, r: c.r + self.vx, b: c.b }
    }

    fn horz(&self) -> Rc {
        let c = self.client;
        Rc { l: c.l, t: c.b, r: c.r, b: c.b + self.hy }
    }

    fn corner(&self) -> Rc {
        let c = self.client;
        Rc { l: c.r, t: c.b, r: c.r + self.vx, b: c.b + self.hy }
    }
}

/// Draw a window's bars through its window DC.
fn draw_window_bars(h: u64, hdc: u64) {
    let Some(g) = WindowBars::of(h) else { return };
    let inactive = style(h) & WS_DISABLED != 0;
    let track = crate::old::draw::GetSysColorBrush(COLOR_SCROLLBAR);
    if g.vx > 0
        && let Ok(s) = state(h, SB_VERT)
    {
        draw_bar(hdc, g.vert(), true, &s.bar, track, inactive);
    }
    if g.hy > 0
        && let Ok(s) = state(h, SB_HORZ)
    {
        draw_bar(hdc, g.horz(), false, &s.bar, track, inactive);
    }
    if g.vx > 0 && g.hy > 0 {
        fill(hdc, g.corner(), crate::old::draw::GetSysColorBrush(COLOR_3DFACE));
    }
}

fn redraw_window_bars(h: u64) {
    if crate::old::state::IsWindowVisible(nt_types::narrow(h)) == 0 {
        return;
    }
    let hdc = crate::old::GetWindowDC(nt_types::narrow(h));
    if hdc != 0 {
        draw_window_bars(h, hdc);
        crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
    }
}

/// DefWindowProc's WM_NCPAINT beyond the menu bar: a child window's frame
/// (its border, dialog frame and edges, as `display::metrics::frame`
/// sizes them; a top-level window's frame is the compositor's) and the
/// window's scroll bars.
pub(crate) fn paint_nonclient(h: u64) {
    let st = style(h);
    let ex = crate::old::GetWindowLongW(nt_types::narrow(h), -20);
    let child = st & WS_CHILD != 0;
    let edges = st & (WS_BORDER | WS_DLGFRAME | WS_THICKFRAME) != 0
        || ex & (WS_EX_CLIENTEDGE | WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME) != 0;
    if !(child && edges) && st & (WS_VSCROLL | WS_HSCROLL) == 0 {
        return;
    }
    let hdc = crate::old::GetWindowDC(nt_types::narrow(h));
    if hdc == 0 {
        return;
    }
    if child && edges {
        let mut wr = [0i32; 4];
        crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
        let mut r = Rc { l: 0, t: 0, r: wr[2] - wr[0], b: wr[3] - wr[1] };
        let dlg = st & WS_DLGFRAME != 0 && st & 0x00C0_0000 != 0x00C0_0000 || ex & WS_EX_DLGMODALFRAME != 0;
        if st & WS_THICKFRAME != 0 || dlg {
            // EDGE_RAISED, then the face to three pixels.
            let mut b = r.abi();
            crate::old::draw::DrawEdge(
                nt_types::narrow(hdc),
                nt_types::narrow(ptr::addr_of(&mut b)),
                0x5,
                0xF | 0x2000,
            );
            r = Rc::from(b);
            let face = crate::old::draw::GetSysColorBrush(COLOR_3DFACE);
            fill(hdc, Rc { b: r.t + 1, ..r }, face);
            fill(hdc, Rc { t: r.b - 1, ..r }, face);
            fill(hdc, Rc { r: r.l + 1, ..r }, face);
            fill(hdc, Rc { l: r.r - 1, ..r }, face);
            r = Rc { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
        } else if st & WS_BORDER != 0 && ex & WS_EX_STATICEDGE == 0 {
            let frame = COLOR_WINDOWFRAME + 1;
            fill(hdc, Rc { b: r.t + 1, ..r }, frame);
            fill(hdc, Rc { t: r.b - 1, ..r }, frame);
            fill(hdc, Rc { r: r.l + 1, ..r }, frame);
            fill(hdc, Rc { l: r.r - 1, ..r }, frame);
            r = Rc { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
        }
        if ex & WS_EX_CLIENTEDGE != 0 {
            let mut b = r.abi();
            crate::old::draw::DrawEdge(
                nt_types::narrow(hdc),
                nt_types::narrow(ptr::addr_of(&mut b)),
                0xA,
                0xF | 0x2000,
            );
            r = Rc::from(b);
        }
        if ex & WS_EX_STATICEDGE != 0 {
            // BDR_SUNKENOUTER.
            let mut b = r.abi();
            crate::old::draw::DrawEdge(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut b)), 0x2, 0xF);
        }
        // Its title bar (D1314).
        crate::old::caption::paint(h, hdc);
    }
    draw_window_bars(h, hdc);
    crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
}

// ------------------------------------------------------------ tracking

/// Hold an arrow, the track or the thumb: the first scroll message, then
/// a modal loop until the button comes up, repeating while held and
/// following the thumb (Windows' scroll tracking). `notify` gets
/// WM_HSCROLL or WM_VSCROLL with `control` as LPARAM (0 for a window's own
/// bar); `bar` is in `owner`'s window coordinates (`client` false) or its
/// client's.
#[allow(clippy::too_many_arguments)]
fn track(owner: u64, bar_id: u32, r: Rc, vertical: bool, at: (i32, i32), notify: u64, control: u64, client: bool) {
    let Ok(s) = state(owner, bar_id) else { return };
    let (len, thick) = if vertical { (r.b - r.t, r.r - r.l) } else { (r.r - r.l, r.b - r.t) };
    let p = sb::parts(&s.bar, len, thick);
    let along = |x: i32, y: i32| if vertical { y - r.t } else { x - r.l };
    let Some(code) = sb::hit(&p, along(at.0, at.1)) else { return };
    let msg = if vertical { WM_VSCROLL } else { WM_HSCROLL };
    let send = |code: u32, pos: i32| {
        let wp = u64::from(code) | (u64::from(pos as u16) << 16);
        crate::old::SendMessageW(nt_types::narrow(notify), msg, nt_types::narrow(wp), nt_types::narrow(control));
    };
    let grab = along(at.0, at.1) - p.thumb.0;
    // A scroll bar control is an object of its own (inferred).
    let object = match (client, vertical) {
        (true, _) => we::objid::CLIENT,
        (false, true) => we::objid::VSCROLL,
        (false, false) => we::objid::HSCROLL,
    };
    crate::old::winevents::raise(we::event::SCROLLING_START, owner, object);
    // The capture first; the thumb's press tells SB_THUMBTRACK at the
    // position and takes the capture again (run r5 `t-sb-ctl-thumb-drag`:
    // `P.vscroll:5,0,S1 S1.capchg:S1`, `t-sb-win-thumb-drag`, D449).
    crate::old::focus::SetCapture(nt_types::narrow(owner));
    if code == SB_THUMBTRACK {
        send(SB_THUMBTRACK, s.bar.pos);
        crate::old::focus::SetCapture(nt_types::narrow(owner));
    } else {
        send(code, 0);
    }
    crate::old::SetTimer(nt_types::narrow(owner), nt_types::narrow(REPEAT_TIMER), FIRST_REPEAT_MS, 0);
    let mut last = at;
    let mut tracked = s.bar.pos;
    let mut m = Msg::default();
    let m = GuestPtr::of(&mut m);
    // The window's origin in client coordinates, for a window's own bar.
    let mut origin = [0i32; 2];
    if !client {
        let mut wr = [0i32; 4];
        crate::old::geometry::GetWindowRect(nt_types::narrow(owner), nt_types::narrow(ptr::addr_of(&mut wr)));
        crate::old::geometry::ClientToScreen(nt_types::narrow(owner), nt_types::narrow(ptr::addr_of(&mut origin)));
        origin = [origin[0] - wr[0], origin[1] - wr[1]];
    }
    loop {
        if crate::old::GetMessageW(nt_types::narrow(m.addr()), 0, 0, 0) <= 0 {
            break;
        }
        // WH_SYSMSGFILTER and WH_MSGFILTER with MSGF_SCROLLBAR (M9 Task 46,
        // D442).
        if crate::old::hooks::msg_filter(m.addr(), crate::old::hooks::MSGF_SCROLLBAR) {
            continue;
        }
        let (hwnd, message, lp) =
            (field!(m, Msg.hwnd).read(), field!(m, Msg.message).read(), field!(m, Msg.l_param).read());
        let point = || {
            let (x, y) = (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16));
            (x + origin[0], y + origin[1])
        };
        match message {
            WM_LBUTTONUP if hwnd == nt_types::narrow(owner) => break,
            WM_MOUSEMOVE if hwnd == nt_types::narrow(owner) => {
                last = point();
                if code == SB_THUMBTRACK {
                    let Ok(now) = state(owner, bar_id) else { break };
                    // Far beside the bar the thumb goes back to where it
                    // started (run r5 `t-sb-ctl-thumb-away`: `vscroll:5,0`).
                    let side = if vertical { last.0 - r.l } else { last.1 - r.t };
                    let pos = if sb::thumb_follows(side, thick) {
                        sb::pos_at(&now.bar, &p, along(last.0, last.1) - grab)
                    } else {
                        s.bar.pos
                    };
                    if pos != tracked {
                        tracked = pos;
                        let _ = call_e(op::SCROLL, &[sel::TRACK, owner, u64::from(bar_id), pos as i64 as u64]);
                        send(SB_THUMBTRACK, pos);
                    }
                }
            }
            WM_TIMER
                if hwnd == nt_types::narrow(owner)
                    && field!(m, Msg.w_param).read() == nt_types::narrow(REPEAT_TIMER) =>
            {
                crate::old::SetTimer(nt_types::narrow(owner), nt_types::narrow(REPEAT_TIMER), REPEAT_MS, 0);
                if code != SB_THUMBTRACK
                    && let Ok(now) = state(owner, bar_id)
                {
                    let p2 = sb::parts(&now.bar, len, thick);
                    if sb::hit(&p2, along(last.0, last.1)) == Some(code) {
                        send(code, 0);
                    }
                }
            }
            _ => {
                crate::old::TranslateMessage(nt_types::narrow(m.addr()));
                crate::old::DispatchMessageW(nt_types::narrow(m.addr()));
            }
        }
        if crate::old::focus::GetCapture() != owner {
            break;
        }
    }
    crate::old::KillTimer(nt_types::narrow(owner), nt_types::narrow(REPEAT_TIMER));
    if crate::old::focus::GetCapture() == owner {
        crate::old::focus::ReleaseCapture();
    }
    if code == SB_THUMBTRACK {
        send(SB_THUMBPOSITION, tracked);
    }
    send(SB_ENDSCROLL, 0);
    crate::old::winevents::raise(we::event::SCROLLING_END, owner, object);
}

/// DefWindowProc's WM_NCHITTEST over a window's bars: HTVSCROLL (7) or
/// HTHSCROLL (6) for a screen point on one.
pub(crate) fn hit_test(h: u64, lp: u64) -> Option<u64> {
    let g = WindowBars::of(h)?;
    let mut wr = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
    let (x, y) = (i32::from(lp as u16 as i16) - wr[0], i32::from((lp >> 16) as u16 as i16) - wr[1]);
    let inside = |r: Rc| x >= r.l && x < r.r && y >= r.t && y < r.b;
    if g.vx > 0 && inside(g.vert()) {
        Some(7)
    } else if g.hy > 0 && inside(g.horz()) {
        Some(6)
    } else {
        None
    }
}

/// DefWindowProc's WM_NCLBUTTONDOWN on HTVSCROLL or HTHSCROLL: the bar's
/// tracking, the window told with WM_VSCROLL or WM_HSCROLL.
pub(crate) fn nc_button_down(h: u64, hit: u64, lp: u64) {
    let Some(g) = WindowBars::of(h) else { return };
    let vertical = hit == 7;
    let mut wr = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
    let at = (i32::from(lp as u16 as i16) - wr[0], i32::from((lp >> 16) as u16 as i16) - wr[1]);
    let r = if vertical { g.vert() } else { g.horz() };
    track(h, if vertical { SB_VERT } else { SB_HORZ }, r, vertical, at, h, 0, false);
}

// ------------------------------------------------------------ ScrollWindow

pub(crate) fn intersect(a: Rc, b: Rc) -> Rc {
    Rc { l: a.l.max(b.l), t: a.t.max(b.t), r: a.r.min(b.r), b: a.b.min(b.b) }
}

/// The parts of `area` outside `moved` (`moved` inside `area`, one side
/// each way at most): up to two rectangles.
pub(crate) fn uncovered(area: Rc, moved: Rc) -> ([Rc; 2], usize) {
    let mut out = [Rc::default(); 2];
    let mut n = 0;
    if moved.empty() {
        out[0] = area;
        return (out, usize::from(!area.empty()));
    }
    // A band above or below the moved part, across the area.
    if moved.t > area.t {
        out[n] = Rc { b: moved.t, ..area };
        n += 1;
    } else if moved.b < area.b {
        out[n] = Rc { t: moved.b, ..area };
        n += 1;
    }
    // A band left or right of it, beside it.
    if moved.l > area.l {
        out[n] = Rc { r: moved.l, t: moved.t, b: moved.b, ..area };
        n += 1;
    } else if moved.r < area.r {
        out[n] = Rc { l: moved.r, t: moved.t, b: moved.b, ..area };
        n += 1;
    }
    (out, n)
}

const SW_SCROLLCHILDREN: u32 = 0x1;
const SW_INVALIDATE: u32 = 0x2;
const SW_ERASE: u32 = 0x4;

/// ScrollWindowEx: the client's pixels in the scroll rectangle move by
/// (`dx`, `dy`) within the clip rectangle; the area left behind is the
/// update area (invalidated under SW_INVALIDATE, erased under SW_ERASE,
/// given in `rgn` and `update`); SW_SCROLLCHILDREN moves the children. A
/// pending update region makes the whole area invalid. The region's kind,
/// or ERROR (0) for a bad window (run r3 ctl-win-scrollwindow-garbage 0
/// 1400).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ScrollWindowEx(
    h: SPtr,
    dx: i32,
    dy: i32,
    scroll: Ptr,
    clip: Ptr,
    rgn: SPtr,
    update: Ptr,
    flags: u32,
) -> i32 {
    let h = nt_types::wide_s(h);
    let scroll = nt_types::wide(scroll);
    let clip = nt_types::wide(clip);
    let rgn = nt_types::wide_s(rgn);
    let update = nt_types::wide(update);
    if crate::old::state::IsWindow(nt_types::narrow(h)) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    let mut cr = [0i32; 4];
    crate::old::GetClientRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut cr)));
    let client = Rc { l: cr[0], t: cr[1], r: cr[2], b: cr[3] };
    let area = if scroll != 0 { intersect(Rc::read(scroll), client) } else { client };
    let area = if clip != 0 { intersect(area, Rc::read(clip)) } else { area };
    let moved = intersect(shifted(area, dx, dy), area);
    let pending = crate::old::GetUpdateRect(nt_types::narrow(h), 0, 0) != 0;
    if !moved.empty() && crate::old::state::IsWindowVisible(nt_types::narrow(h)) != 0 {
        // The caret is hidden meanwhile; the caller's last error stays (run
        // r3 ctl-win-scrollwindow 1 12345).
        let e = ptr::last_error();
        crate::old::cursor::HideCaret(nt_types::narrow(h));
        let hdc = crate::old::GetDC(nt_types::narrow(h));
        if hdc != 0 {
            move_bits(hdc, moved, dx, dy);
            crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
        }
        crate::old::cursor::ShowCaret(nt_types::narrow(h));
        ptr::set_last_error(e);
    }
    let (mut parts, mut n) = uncovered(area, moved);
    if pending && !area.empty() {
        parts = [area, Rc::default()];
        n = 1;
    }
    if flags & SW_SCROLLCHILDREN != 0 {
        let mut c = crate::old::focus::GetWindow(nt_types::narrow(h), 5);
        while c != 0 {
            let mut wr = [0i32; 4];
            crate::old::geometry::GetWindowRect(nt_types::narrow(c), nt_types::narrow(ptr::addr_of(&mut wr)));
            let mut pt = [wr[0], wr[1]];
            crate::old::geometry::ScreenToClient(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut pt)));
            // SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE.
            crate::old::geometry::set_window_pos(c, 0, pt[0] + dx, pt[1] + dy, 0, 0, 0x15, 0);
            c = crate::old::focus::GetWindow(nt_types::narrow(c), 2);
        }
    }
    if flags & SW_INVALIDATE != 0 {
        for p in &parts[..n] {
            let mut b = p.abi();
            crate::old::InvalidateRect(
                nt_types::narrow(h),
                nt_types::narrow(ptr::addr_of(&mut b)),
                u32::from(flags & SW_ERASE != 0),
            );
        }
    }
    report(&parts, n, rgn, update)
}

pub(crate) fn shifted(a: Rc, dx: i32, dy: i32) -> Rc {
    Rc { l: a.l.saturating_add(dx), t: a.t.saturating_add(dy), r: a.r.saturating_add(dx), b: a.b.saturating_add(dy) }
}

/// The bits of `hdc` that come to `moved` from `dx`, `dy` before it.
pub(crate) fn move_bits(hdc: u64, moved: Rc, dx: i32, dy: i32) -> bool {
    let s = |v: i32| v as i64 as u64;
    let (w, h) = (s(moved.r - moved.l), s(moved.b - moved.t));
    let from = (s(moved.l.saturating_sub(dx)), s(moved.t.saturating_sub(dy)));
    call_e(op::GDI_BLT, &[hdc, s(moved.l), s(moved.t), w, h, hdc, from.0, from.1, 0, 0, 0x00CC_0020, 0]).0 != 0
}

/// What a scroll uncovered, the first `n` of `parts`: into the region `rgn`
/// and its bounds into `update`, unless they are 0; the region's kind.
pub(crate) fn report(parts: &[Rc; 2], n: usize, rgn: u64, update: u64) -> i32 {
    let mut rects = [parts[0].abi(), parts[1].abi()];
    let kind = if rgn != 0 {
        call_e(op::SCROLL, &[sel::REGION, rgn, ptr::addr_of(&mut rects), n as u64]).0 as i32
    } else {
        match n {
            0 => 1,
            1 => 2,
            _ => 3,
        }
    };
    if update != 0 {
        let b = if n == 2 {
            Rc {
                l: parts[0].l.min(parts[1].l),
                t: parts[0].t.min(parts[1].t),
                r: parts[0].r.max(parts[1].r),
                b: parts[0].b.max(parts[1].b),
            }
        } else if n == 1 {
            parts[0]
        } else {
            Rc::default()
        };
        b.write(update);
    }
    kind
}

/// ScrollWindow: ScrollWindowEx invalidating and erasing what is left
/// behind (run r3 ctl-win-scrollwindow-trace: paint, erase); with no
/// scroll rectangle the children move too (Windows documentation).
#[unsafe(no_mangle)]
pub extern "system" fn ScrollWindow(h: SPtr, dx: i32, dy: i32, scroll: Ptr, clip: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let scroll = nt_types::wide(scroll);
    let clip = nt_types::wide(clip);
    let flags = SW_INVALIDATE | SW_ERASE | if scroll == 0 { SW_SCROLLCHILDREN } else { 0 };
    u32::from(
        ScrollWindowEx(nt_types::narrow(h), dx, dy, nt_types::narrow(scroll), nt_types::narrow(clip), 0, 0, flags) != 0,
    )
}

// ------------------------------------------------------------ ScrollBar

fn control_rect(h: u64) -> Rc {
    let mut cr = [0i32; 4];
    crate::old::GetClientRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut cr)));
    Rc { l: cr[0], t: cr[1], r: cr[2], b: cr[3] }
}

fn vertical(h: u64) -> bool {
    style(h) & SBS_VERT != 0
}

/// Paint the control on `hdc`, asking the parent for its brush with
/// WM_CTLCOLORSCROLLBAR (run r3 ctl-sb-setinfo-trace: ctlcolor:5).
fn paint_control(h: u64, hdc: u64) {
    let parent = crate::old::state::GetParent(nt_types::narrow(h));
    let brush = if parent != 0 {
        crate::old::SendMessageW(
            nt_types::narrow(parent),
            WM_CTLCOLORSCROLLBAR,
            nt_types::narrow(hdc),
            nt_types::narrow(h),
        )
    } else {
        crate::old::draw::default_ctlcolor(WM_CTLCOLORSCROLLBAR, hdc)
    };
    let r = control_rect(h);
    let st = style(h);
    if st & (SBS_SIZEBOX | SBS_SIZEGRIP) != 0 {
        fill(hdc, r, crate::old::draw::GetSysColorBrush(COLOR_3DFACE));
        return;
    }
    let Ok(s) = state(h, SB_CTL) else { return };
    draw_bar(hdc, r, vertical(h), &s.bar, brush, st & WS_DISABLED != 0);
}

/// Draw the control now, its caret hidden meanwhile as Windows' controls
/// hide it: a control without the caret leaves HideCaret's and ShowCaret's
/// ERROR_ACCESS_DENIED (run r3 ctl-sb-setinfo 91 5, ctl-sb-setpos 91 5).
fn repaint_control(h: u64) {
    if crate::old::state::IsWindowVisible(nt_types::narrow(h)) == 0 {
        return;
    }
    crate::old::cursor::HideCaret(nt_types::narrow(h));
    let hdc = crate::old::GetDC(nt_types::narrow(h));
    if hdc != 0 {
        paint_control(h, hdc);
        crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
    }
    crate::old::cursor::ShowCaret(nt_types::narrow(h));
}

/// The ScrollBar window procedure: its own bar (SB_CTL) by the SBM_*
/// messages, drawn at once when asked to redraw; its parent told with
/// WM_HSCROLL or WM_VSCROLL.
pub extern "system" fn scrollbar_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    crate::old::query::told(h, m, crate::old::query::Control::ScrollBar);
    match m {
        // DLGC_WANTARROWS (run r3 ctl-dlgcode-scrollbar 0x1).
        WM_GETDLGCODE => 1,
        WM_PAINT => {
            let mut ps = [0u8; 72];
            let hdc = crate::old::BeginPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
            if hdc != 0 {
                paint_control(h, hdc);
                crate::old::EndPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_ENABLE => {
            repaint_control(h);
            0
        }
        SBM_SETSCROLLINFO => {
            if lp == 0 {
                return 0;
            }
            let (mask, min, max, page, pos) = read_info(lp);
            let pos = set(h, SB_CTL, mask, min, max, page, pos).map_or(0, |v| v.0);
            if wp != 0 {
                repaint_control(h);
            }
            pos as u32 as u64
        }
        SBM_GETSCROLLINFO => {
            if lp == 0 {
                return 0;
            }
            match state(h, SB_CTL) {
                Ok(s) => {
                    write_info(lp, &s.bar);
                    1
                }
                Err(_) => 0,
            }
        }
        SBM_SETPOS => {
            let old = state(h, SB_CTL).map_or(0, |s| s.bar.pos);
            let _ = set(h, SB_CTL, sb::SIF_POS, 0, 0, 0, wp as i32);
            if lp != 0 {
                repaint_control(h);
            }
            old as u32 as u64
        }
        SBM_GETPOS => state(h, SB_CTL).map_or(0, |s| s.bar.pos as u32 as u64),
        SBM_SETRANGE | SBM_SETRANGEREDRAW => {
            let old = state(h, SB_CTL).map_or(0, |s| s.bar.pos);
            let _ = set(h, SB_CTL, sb::SIF_RANGE, wp as i32, lp as i32, 0, 0);
            if m == SBM_SETRANGEREDRAW {
                repaint_control(h);
            }
            old as u32 as u64
        }
        SBM_GETRANGE => {
            if let Ok(s) = state(h, SB_CTL) {
                if wp != 0 {
                    ptr::write_u32(wp, s.bar.min as u32);
                }
                if lp != 0 {
                    ptr::write_u32(lp, s.bar.max as u32);
                }
            }
            0
        }
        SBM_ENABLE_ARROWS => {
            let (v, _) = call_e(op::SCROLL, &[sel::ENABLE, h, u64::from(SB_CTL), wp & 3]);
            repaint_control(h);
            v
        }
        SBM_GETSCROLLBARINFO => {
            if lp == 0 {
                return 0;
            }
            let Ok(s) = state(h, SB_CTL) else { return 0 };
            let r = control_rect(h);
            let mut tl = [r.l, r.t];
            crate::old::geometry::ClientToScreen(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut tl)));
            let sr = Rc { l: tl[0], t: tl[1], r: tl[0] + r.r - r.l, b: tl[1] + r.b - r.t };
            fill_barinfo(lp, sr, vertical(h), &s);
            1
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let at = (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16));
            let parent = crate::old::state::GetParent(nt_types::narrow(h));
            if parent != 0 && style(h) & (SBS_SIZEBOX | SBS_SIZEGRIP) == 0 {
                track(h, SB_CTL, control_rect(h), vertical(h), at, parent, h, true);
            }
            0
        }
        WM_KEYDOWN => {
            let code = match wp {
                0x25 | 0x26 => SB_HORZ,
                0x27 | 0x28 => SB_VERT,
                0x21 => 2,
                0x22 => SB_BOTH,
                0x24 => SB_TOP,
                0x23 => SB_BOTTOM,
                _ => {
                    return crate::old::DefWindowProcW(
                        nt_types::narrow(h),
                        m,
                        nt_types::narrow(wp),
                        nt_types::narrow(lp),
                    );
                }
            };
            let parent = crate::old::state::GetParent(nt_types::narrow(h));
            if parent != 0 {
                let msg = if vertical(h) { WM_VSCROLL } else { WM_HSCROLL };
                crate::old::SendMessageW(
                    nt_types::narrow(parent),
                    msg,
                    nt_types::narrow(u64::from(code)),
                    nt_types::narrow(h),
                );
                crate::old::SendMessageW(
                    nt_types::narrow(parent),
                    msg,
                    nt_types::narrow(u64::from(SB_ENDSCROLL)),
                    nt_types::narrow(h),
                );
            }
            0
        }
        _ => crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp)),
    }
}

/// Set a window's bar quietly (the Edit and ListBox controls' own bars):
/// SetScrollInfo with redraw, SIF_DISABLENOSCROLL when `keep` (a bar that
/// stays shown, disabled when it cannot scroll), keeping the caller's last
/// error.
pub(crate) fn set_bar(h: u64, bar: u32, max: i32, page: u32, pos: i32, keep: bool) {
    set_bar_range(h, bar, (0, max), page, pos, keep);
}

/// [`set_bar`], with a first position other than 0.
pub(crate) fn set_bar_range(h: u64, bar: u32, (min, max): (i32, i32), page: u32, pos: i32, keep: bool) {
    let e = ptr::last_error();
    let mask = sb::SIF_RANGE | sb::SIF_PAGE | sb::SIF_POS | if keep { sb::SIF_DISABLENOSCROLL } else { 0 };
    let mut si = info(mask, min, max, page, pos);
    SetScrollInfo(nt_types::narrow(h), bar as i32, nt_types::narrow(GuestPtr::of(&mut si).addr()), 1);
    ptr::set_last_error(e);
}

pub(crate) const VERT: u32 = SB_VERT;
pub(crate) const HORZ: u32 = SB_HORZ;
