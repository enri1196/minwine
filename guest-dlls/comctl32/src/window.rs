//! A window's functions as methods of its handle (D1348), a window procedure's
//! address and a message.

use core::mem::size_of;

use controls::theme::Rect;
use guest_common::ptr::GuestFn;
use nt_types::Ptr;
use nt_types::abi::{self, Point};

pub(crate) use guest_common::message::{LParam, LResult, WParam};

use crate::block::Word;
use crate::draw::{WindowDc, from_abi, to_abi};
use crate::handle::*;
use crate::imports as im;
use crate::ptr::{GuestPtr, GuestSlice};

pub(crate) const GWL_STYLE: i32 = -16;
pub(crate) const GWL_EXSTYLE: i32 = -20;
pub(crate) const WS_DISABLED: u32 = 0x0800_0000;

type WndProcFn = extern "system" fn(Hwnd, u32, WParam, LParam) -> LResult;

/// A window procedure's address, or what `CallWindowProcW` takes for one.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct WndProc(Ptr);

impl WndProc {
    /// One of comctl32's own.
    pub(crate) fn ours(f: WndProcFn) -> WndProc {
        WndProc(nt_types::narrow(f as usize as u64))
    }

    pub(crate) const fn raw(self) -> Ptr {
        self.0
    }

    pub(crate) const fn from_wide(p: u64) -> WndProc {
        WndProc(nt_types::narrow(p))
    }

    /// Give it `m`, sent to `h`, as `CallWindowProcW` does.
    pub(crate) fn call(self, h: Hwnd, m: Message) -> LResult {
        im::CallWindowProcW(self, h, m.id, m.wp, m.lp)
    }
}

impl Word for WndProc {
    fn from_word(w: u64) -> WndProc {
        WndProc::from_wide(w)
    }
    fn word(self) -> u64 {
        nt_types::wide(self.0)
    }
}

/// The code of a [`DlgProc`].
type DlgProcFn = extern "system" fn(Hwnd, u32, WParam, LParam) -> Ptr;

/// A dialog procedure's address.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub(crate) struct DlgProc(Ptr);

impl DlgProc {
    pub(crate) fn ours(f: DlgProcFn) -> DlgProc {
        DlgProc(nt_types::narrow(f as usize as u64))
    }
}

/// A callback of the program's, by the address one of its structures or
/// messages has; `None` for NULL.
pub(crate) fn callback<F: guest_common::ptr::Signature>(at: Ptr) -> Option<GuestFn<F>> {
    (at != 0).then(|| GuestFn::new(nt_types::wide(at)))
}

/// A message to a window.
#[derive(Clone, Copy)]
pub(crate) struct Message {
    pub id: u32,
    pub wp: WParam,
    pub lp: LParam,
}

impl Message {
    pub(crate) const fn new(id: u32, wp: WParam, lp: LParam) -> Message {
        Message { id, wp, lp }
    }
}

/// SB_HORZ and SB_VERT.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bar {
    Horz = 0,
    Vert = 1,
}

/// A mouse button that a control follows from its press to its release; a
/// control's block holds its number, 0 for none.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MouseButton {
    Left = 1,
    Right = 2,
}

impl MouseButton {
    /// The button of a WM_LBUTTON* or WM_RBUTTON* message.
    pub(crate) fn of(id: u32) -> MouseButton {
        // WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK.
        if matches!(id, 0x201..=0x203) { MouseButton::Left } else { MouseButton::Right }
    }
}

/// What a control does with a window: its own, its parent or a child.
pub(crate) trait Window: Copy {
    fn hwnd(self) -> Hwnd;

    fn send(self, id: u32, wp: WParam, lp: LParam) -> LResult {
        im::SendMessageW(self.hwnd(), id, wp, lp)
    }

    /// Send a message that has no parameters.
    fn ask(self, id: u32) -> LResult {
        self.send(id, WParam::ZERO, LParam::ZERO)
    }

    /// What user32 does with `m`.
    fn default_proc(self, m: Message) -> LResult {
        im::DefWindowProcW(self.hwnd(), m.id, m.wp, m.lp)
    }

    fn style(self) -> u32 {
        im::GetWindowLongW(self.hwnd(), GWL_STYLE)
    }

    fn has(self, style: u32) -> bool {
        self.style() & style != 0
    }

    fn set_style(self, style: u32) {
        im::SetWindowLongPtrW(self.hwnd(), GWL_STYLE, u64::from(style));
    }

    fn ex_style(self) -> u32 {
        im::GetWindowLongW(self.hwnd(), GWL_EXSTYLE)
    }

    fn set_ex_style(self, style: u32) {
        im::SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, u64::from(style));
    }

    /// A child window's ID.
    fn id(self) -> u32 {
        im::GetDlgCtrlID(self.hwnd()) as u32
    }

    fn parent_window(self) -> Hwnd {
        im::GetParent(self.hwnd())
    }

    fn set_parent(self, parent: Hwnd) {
        im::SetParent(self.hwnd(), parent);
    }

    fn exists(self) -> bool {
        im::IsWindow(self.hwnd()) != 0
    }

    fn is_enabled(self) -> bool {
        im::IsWindowEnabled(self.hwnd()) != 0
    }

    fn enable(self, yes: bool) {
        im::EnableWindow(self.hwnd(), u32::from(yes));
    }

    fn is_visible(self) -> bool {
        im::IsWindowVisible(self.hwnd()) != 0
    }

    /// `ShowWindow` with one of `SW_*`.
    fn show(self, cmd: i32) {
        im::ShowWindow(self.hwnd(), cmd);
    }

    fn destroy(self) {
        im::DestroyWindow(self.hwnd());
    }

    fn has_focus(self) -> bool {
        im::GetFocus() == self.hwnd()
    }

    fn focus(self) {
        im::SetFocus(self.hwnd());
    }

    fn capture(self) {
        im::SetCapture(self.hwnd());
    }

    fn has_capture(self) -> bool {
        im::GetCapture() == self.hwnd()
    }

    fn client(self) -> Rect {
        let mut r = abi::Rect::default();
        im::GetClientRect(self.hwnd(), GuestPtr::of(&mut r));
        from_abi(r)
    }

    /// Where the window is on the screen.
    fn bounds(self) -> Rect {
        let mut r = abi::Rect::default();
        im::GetWindowRect(self.hwnd(), GuestPtr::of(&mut r));
        from_abi(r)
    }

    /// Where the window is in the client area of `other`.
    fn bounds_in(self, other: Hwnd) -> Rect {
        Hwnd::NULL.rect_in(other, self.bounds())
    }

    /// A rectangle of its client area in `other`'s; NULL is the screen.
    fn rect_in(self, other: Hwnd, r: Rect) -> Rect {
        let mut r = to_abi(r);
        im::MapWindowPoints(self.hwnd(), other, GuestPtr::of(&mut r).cast(), 2);
        from_abi(r)
    }

    /// The rectangle it needs for the client area `r`, without a menu.
    fn window_size(self, r: Rect) -> Rect {
        let mut r = to_abi(r);
        im::AdjustWindowRectEx(GuestPtr::of(&mut r), self.style(), 0, self.ex_style());
        from_abi(r)
    }

    /// The window at the top of its parents (`GA_ROOT`).
    fn root(self) -> Hwnd {
        im::GetAncestor(self.hwnd(), 2)
    }

    /// `SetWindowPos` with `SWP_*` flags.
    fn place(self, after: Hwnd, r: Rect, flags: u32) {
        im::SetWindowPos(self.hwnd(), after, r.l, r.t, r.width(), r.height(), flags);
    }

    fn to_client(self, pt: (i32, i32)) -> (i32, i32) {
        let mut p = Point { x: pt.0, y: pt.1 };
        im::ScreenToClient(self.hwnd(), GuestPtr::of(&mut p));
        (p.x, p.y)
    }

    fn to_screen(self, pt: (i32, i32)) -> (i32, i32) {
        let mut p = Point { x: pt.0, y: pt.1 };
        im::ClientToScreen(self.hwnd(), GuestPtr::of(&mut p));
        (p.x, p.y)
    }

    /// A point of its client area in `other`'s.
    fn point_in(self, other: Hwnd, pt: (i32, i32)) -> (i32, i32) {
        let mut p = Point { x: pt.0, y: pt.1 };
        im::MapWindowPoints(self.hwnd(), other, GuestPtr::of(&mut p), 1);
        (p.x, p.y)
    }

    /// The cursor in its client coordinates.
    fn cursor(self) -> (i32, i32) {
        self.to_client(cursor())
    }

    /// Have all of it drawn again, erased first.
    fn redraw(self) {
        im::InvalidateRect(self.hwnd(), GuestPtr::null(), 1);
    }

    /// Have all of it drawn again over what is there.
    fn redraw_over(self) {
        im::InvalidateRect(self.hwnd(), GuestPtr::null(), 0);
    }

    fn redraw_rect(self, r: Rect) {
        im::InvalidateRect(self.hwnd(), GuestPtr::of(&mut to_abi(r)), 1);
    }

    /// Paint what is to be drawn again now.
    fn update(self) {
        im::UpdateWindow(self.hwnd());
    }

    /// Its device context, let go when dropped.
    fn dc(self) -> WindowDc {
        WindowDc::of(self.hwnd())
    }

    /// A string's width and height in `font`.
    fn extent(self, font: HFont, s: GuestSlice<u16>) -> (i32, i32) {
        let dc = self.dc();
        let _font = dc.select(font);
        let w = if s.is_empty() { 0 } else { dc.text_size(s).0 };
        (w, dc.metrics().height)
    }

    /// The font's height (`TEXTMETRIC.tmHeight`).
    fn font_height(self, font: HFont) -> i32 {
        self.extent(font, GuestSlice::new(GuestPtr::null(), 0)).1
    }

    /// Ask for `WM_MOUSELEAVE` (`TME_LEAVE`).
    fn track_leave(self) {
        let mut tme = abi::TrackMouseEvent {
            cb_size: size_of::<abi::TrackMouseEvent>() as u32,
            flags: 2,
            hwnd_track: self.hwnd().raw(),
            ..abi::TrackMouseEvent::default()
        };
        im::TrackMouseEvent(GuestPtr::of(&mut tme));
    }

    fn set_timer(self, id: u32, ms: u32) {
        im::SetTimer(self.hwnd(), u64::from(id), ms, 0);
    }

    fn kill_timer(self, id: u32) {
        im::KillTimer(self.hwnd(), u64::from(id));
    }

    /// One of the window's scroll bars: `all` positions of which `page` show,
    /// from `pos`. It hides when all show.
    fn set_scroll(self, bar: Bar, all: i32, page: i32, pos: i32) {
        let mut si = abi::ScrollInfo {
            cb_size: size_of::<abi::ScrollInfo>() as u32,
            // SIF_RANGE | SIF_PAGE | SIF_POS.
            mask: 7,
            min: 0,
            max: (all - 1).max(0),
            page: page.max(0) as u32,
            pos,
            ..abi::ScrollInfo::default()
        };
        im::SetScrollInfo(self.hwnd(), bar as i32, GuestPtr::of(&mut si), 1);
    }

    /// Where WM_HSCROLL or WM_VSCROLL (`wp`) goes from `pos`, unclamped, by
    /// `line` and `page`; `None` when it goes nowhere.
    fn scrolled(self, bar: Bar, wp: WParam, pos: i32, line: i32, page: i32) -> Option<i32> {
        Some(match wp.low() {
            0 => pos - line,
            1 => pos + line,
            2 => pos - page,
            3 => pos + page,
            // SB_THUMBPOSITION, SB_THUMBTRACK: all 32 bits of the position.
            4 | 5 => {
                let mut si = abi::ScrollInfo {
                    cb_size: size_of::<abi::ScrollInfo>() as u32,
                    mask: 0x10,
                    ..abi::ScrollInfo::default()
                };
                im::GetScrollInfo(self.hwnd(), bar as i32, GuestPtr::of(&mut si));
                si.track_pos
            }
            6 => 0,
            7 => i32::MAX / 2,
            _ => return None,
        })
    }
}

impl Window for Hwnd {
    fn hwnd(self) -> Hwnd {
        self
    }
}

/// The cursor on the screen.
pub(crate) fn cursor() -> (i32, i32) {
    let mut p = Point::default();
    im::GetCursorPos(GuestPtr::of(&mut p));
    (p.x, p.y)
}

/// Has the mouse moved from `from` far enough to drag (SM_CXDRAG,
/// SM_CYDRAG)?
pub(crate) fn dragged(from: (i32, i32), to: (i32, i32)) -> bool {
    (to.0 - from.0).abs() > im::GetSystemMetrics(68) || (to.1 - from.1).abs() > im::GetSystemMetrics(69)
}

/// Is the key held?
pub(crate) fn held(key: i32) -> bool {
    im::GetKeyState(key) < 0
}
