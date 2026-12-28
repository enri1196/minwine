//! The title bar of a child window (D1314): an MDI child has one, which user32
//! draws and follows the mouse in, as the compositor does for a top-level
//! window; and DrawCaption. The layout is `controls::caption`'s.

use crate::old::draw::fill_color as fill;
use crate::old::ptr::{self, GuestPtr};
use crate::old::rect::Rc;
use crate::old::{SendMessageW, call_e};
use controls::caption::{self as bar, ht};
use guest_common::field;
use nt_types::abi::{LogFontW, Msg, NonClientMetricsW, Point, Rect};
use nt_types::window::{self as op, FreeBits, gdi_dc, gdi_text as t};
use nt_types::winevent as we;
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const COLOR_ACTIVECAPTION: u64 = 2;
const COLOR_INACTIVECAPTION: u64 = 3;
const COLOR_CAPTIONTEXT: u64 = 9;
const COLOR_3DFACE: u64 = 15;
const COLOR_BTNTEXT: u64 = 18;
const COLOR_INACTIVECAPTIONTEXT: u64 = 19;
const COLOR_GRADIENTACTIVECAPTION: u64 = 27;
const COLOR_GRADIENTINACTIVECAPTION: u64 = 28;

const DC_ACTIVE: u32 = 0x1;
const DC_SMALLCAP: u32 = 0x2;
const DC_ICON: u32 = 0x4;
const DC_TEXT: u32 = 0x8;
const DC_INBUTTON: u32 = 0x10;
const DC_GRADIENT: u32 = 0x20;
const DC_BUTTONS: u32 = 0x1000;

const WS_CHILD: u32 = 0x4000_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MAXIMIZE: u32 = 0x0100_0000;
const WS_MINIMIZE: u32 = 0x2000_0000;
/// WS_EX_CLIENTEDGE | WS_EX_STATICEDGE, inside the frame and the title bar.
const INNER_EDGES: u32 = 0x2_0200;

const WM_GETICON: u32 = 0x7F;
const WM_SYSCOMMAND: u32 = 0x112;
const WM_KEYDOWN: u32 = 0x100;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_LBUTTONUP: u32 = 0x202;
const WM_SIZING: u32 = 0x214;
const WM_MOVING: u32 = 0x216;
const WM_ENTERSIZEMOVE: u32 = 0x231;
const WM_EXITSIZEMOVE: u32 = 0x232;
const SC_SIZE: u64 = 0xF000;
const SC_MOVE: u64 = 0xF010;
const SC_MINIMIZE: u64 = 0xF020;
const SC_MAXIMIZE: u64 = 0xF030;
const SC_CLOSE: u64 = 0xF060;
const SC_RESTORE: u64 = 0xF120;
/// SWP_NOZORDER | SWP_NOACTIVATE.
const KEEP_ORDER: u32 = 0x14;

/// The styles of `h`, WS_MINIMIZE and WS_MAXIMIZE as it is now.
pub(crate) fn style(h: u64) -> (u32, u32) {
    let state = if crate::old::geometry::IsIconic(narrow(h)) != 0 {
        WS_MINIMIZE
    } else if crate::old::geometry::IsZoomed(narrow(h)) != 0 {
        WS_MAXIMIZE
    } else {
        0
    };
    (crate::old::style_of(h, -16) & !(WS_MINIMIZE | WS_MAXIMIZE) | state, crate::old::style_of(h, -20))
}

/// Does user32 draw window `h`'s title bar? A child's only.
fn own(style: u32) -> bool {
    style & WS_CHILD != 0 && bar::has_caption(style)
}

pub(crate) fn screen_rect(h: u64) -> Rc {
    let mut r = Rect::default();
    crate::old::geometry::GetWindowRect(narrow(h), narrow(ptr::addr_of(&mut r)));
    Rc::from(r)
}

/// The frame of a window of these styles without its inner edges.
fn frame(st: u32, ex: u32) -> bar::Edges {
    let mut r = Rect::default();
    crate::old::geometry::AdjustWindowRectEx(narrow(ptr::addr_of(&mut r)), st, 0, ex & !INNER_EDGES);
    [-r.left, -r.top, r.right, r.bottom]
}

fn edges(r: Rc) -> bar::Edges {
    [r.l, r.t, r.r, r.b]
}

fn rc(e: bar::Edges) -> Rc {
    Rc { l: e[0], t: e[1], r: e[2], b: e[3] }
}

/// The title bar in window `h`, from its upper left corner.
pub(crate) fn bar_of(h: u64, st: u32, ex: u32) -> bar::Edges {
    let w = screen_rect(h);
    bar::bar((w.r - w.l, w.b - w.t), frame(st, ex))
}

/// The font of a title bar (NONCLIENTMETRICS' lfCaptionFont, or
/// lfSmCaptionFont); 0 without one. The caller deletes it.
fn font(small: bool) -> u64 {
    let mut m = NonClientMetricsW { cb_size: size_of::<NonClientMetricsW>() as u32, ..NonClientMetricsW::default() };
    let at = GuestPtr::of(&mut m);
    // SPI_GETNONCLIENTMETRICS.
    if crate::old::geometry::SystemParametersInfoW(0x29, size_of::<NonClientMetricsW>() as u32, narrow(at.addr()), 0)
        == 0
    {
        return 0;
    }
    let mut lf: LogFontW = if small {
        field!(at, NonClientMetricsW.sm_caption_font).read()
    } else {
        field!(at, NonClientMetricsW.caption_font).read()
    };
    call_e(op::GDI_TEXT, &[t::CREATE_FONT, ptr::addr_of(&mut lf)]).0
}

/// The bar's colours from one end to the other.
fn gradient(hdc: u64, r: Rc, from: u64, to: u64) {
    if from == to || r.empty() {
        fill(hdc, r, from);
        return;
    }
    // TRIVERTEX: the point, then red with green and blue with alpha as 16-bit
    // channels; GRADIENT_RECT: two indices.
    let vertex = |x: i32, y: i32, color: u64| -> [u32; 4] {
        let c = crate::old::draw::GetSysColor(color as i32);
        [x as u32, y as u32, (c & 0xFF) << 8 | (c & 0xFF00) << 16, (c & 0xFF_0000) >> 8]
    };
    let mut v = [vertex(r.l, r.t, from), vertex(r.r, r.b, to)];
    let mut mesh = [0u32, 1];
    // GRADIENT_FILL_RECT_H (0).
    let args = [gdi_dc::GRADIENT, hdc, ptr::addr_of(&mut v), 2, ptr::addr_of(&mut mesh), 1, 0];
    if call_e(op::GDI_DC, &args).1 != 0 {
        fill(hdc, r, from);
    }
}

/// The small icon of window `h`: its own, its class's, the class's large one.
fn icon_of(h: u64) -> u64 {
    [2, 0, 1]
        .into_iter()
        .map(|which| SendMessageW(narrow(h), WM_GETICON, which, 0))
        .chain([-34, -14].into_iter().map(|i| crate::old::class_long(h, i, crate::old::ptr_width(i), false)))
        .find(|i| *i != 0)
        .unwrap_or(0)
}

/// Draw the title bar of `h` in `r` (DrawCaption's `flags`); `st` and `ex` say
/// which icon and buttons there are.
fn draw(h: u64, hdc: u64, r: Rc, flags: u32, st: u32, ex: u32) {
    let active = flags & DC_ACTIVE != 0;
    let (from, to, ink) = match (flags & DC_INBUTTON != 0, active) {
        (true, _) => (COLOR_3DFACE, COLOR_3DFACE, COLOR_BTNTEXT),
        (_, true) => (COLOR_ACTIVECAPTION, COLOR_GRADIENTACTIVECAPTION, COLOR_CAPTIONTEXT),
        (_, false) => (COLOR_INACTIVECAPTION, COLOR_GRADIENTINACTIVECAPTION, COLOR_INACTIVECAPTIONTEXT),
    };
    gradient(hdc, r, from, if flags & DC_GRADIENT != 0 { to } else { from });
    let mut text = Rc { l: r.l + 4, ..r };
    if flags & DC_ICON != 0
        && let Some(at) = bar::icon(edges(r), st, ex)
    {
        let icon = icon_of(h);
        if icon != 0 {
            let side = at[2] - at[0];
            crate::old::cursor::DrawIconEx(narrow(hdc), at[0], at[1], narrow(icon), side, side, 0, 0, 3);
        }
        text.l = at[2] + 4;
    }
    if flags & DC_BUTTONS != 0 {
        for (code, at) in bar::buttons(edges(r), st, ex) {
            let zoomed = st & WS_MAXIMIZE != 0;
            // DFCS_CAPTIONCLOSE 0, MIN 1, MAX 2, RESTORE 3; DFCS_INACTIVE.
            let glyph = match code {
                ht::CLOSE => 0,
                ht::MINBUTTON if st & WS_MINIMIZE != 0 => 3,
                ht::MINBUTTON => 1,
                _ => 2 + u32::from(zoomed),
            };
            let state = glyph | if bar::enabled(code, st) { 0 } else { 0x100 };
            let mut b = rc(at).abi();
            crate::old::draw::DrawFrameControl(narrow(hdc), narrow(ptr::addr_of(&mut b)), 1, state);
            text.r = text.r.min(at[0] - 4);
        }
    }
    if flags & DC_TEXT == 0 || text.empty() {
        return;
    }
    let Some((title, n)) = crate::old::controls::text_of(h) else { return };
    let font = font(flags & DC_SMALLCAP != 0);
    let old = if font != 0 { crate::old::controls::select(hdc, font) } else { 0 };
    let color = u64::from(crate::old::draw::GetSysColor(ink as i32));
    let was = call_e(op::GDI_TEXT, &[t::STATE, hdc, 0, 1, color]).0;
    let mode = crate::old::controls::set_bk_mode(hdc, 1);
    let mut b = text.abi();
    // DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS.
    crate::old::draw::DrawTextW(narrow(hdc), narrow(title.addr()), n, narrow(ptr::addr_of(&mut b)), 0x8824);
    crate::old::controls::set_bk_mode(hdc, mode);
    crate::old::controls::set_text_color(hdc, was as u32);
    if font != 0 {
        crate::old::controls::select(hdc, old);
        let mut free = FreeBits::default();
        call_e(op::GDI_DELETE, &[font, ptr::addr_of(&mut free)]);
    }
}

/// `BOOL DrawCaption(HWND, HDC, const RECT *, UINT)` (D1314): the title bar of
/// `hwnd` in `rect`, as the flags of Learn say. DC_GRADIENT goes from the plain
/// colour to the gradient one. FALSE for a bad window, DC or rectangle.
#[unsafe(no_mangle)]
pub extern "system" fn DrawCaption(hwnd: SPtr, hdc: SPtr, rect: Ptr, flags: u32) -> u32 {
    if crate::old::state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    if rect == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    let (h, dc) = (wide_s(hwnd), wide_s(hdc));
    // GetTextColor: a DC, or none.
    let (_, e) = call_e(op::GDI_TEXT, &[t::STATE, dc, 0, 0, 0]);
    if e != 0 {
        ptr::set_last_error(6);
        return 0;
    }
    let (st, ex) = style(h);
    draw(h, dc, Rc::read(wide(rect)), flags, st, ex);
    1
}

/// Is child `h`'s title bar an active one? The active MDI child's in the
/// active frame.
fn active(h: u64) -> bool {
    crate::old::mdi::is_active(h)
        && crate::old::focus::GetActiveWindow() == crate::old::focus::GetAncestor(narrow(h), 2)
}

/// WM_NCPAINT's part for child `h`, on its window DC.
pub(crate) fn paint(h: u64, hdc: u64) {
    let (st, ex) = style(h);
    if st & WS_CHILD != 0 && (bar::has_caption(st) || st & WS_THICKFRAME != 0) {
        // The frame between its edge (drawn already) and what is inside it.
        const EDGE: i32 = 3;
        let (w, f) = (screen_rect(h), frame(st, ex));
        let (cx, cy) = (w.r - w.l, w.b - w.t);
        let top = bar_of(h, st, ex)[1].max(EDGE);
        for r in [
            Rc { l: EDGE, t: EDGE, r: cx - EDGE, b: top },
            Rc { l: EDGE, t: cy - f[3], r: cx - EDGE, b: cy - EDGE },
            Rc { l: EDGE, t: top, r: f[0], b: cy - f[3] },
            Rc { l: cx - f[2], t: top, r: cx - EDGE, b: cy - f[3] },
        ] {
            if !r.empty() {
                fill(hdc, r, COLOR_3DFACE);
            }
        }
    }
    paint_as(h, hdc, active(h));
}

fn paint_as(h: u64, hdc: u64, active: bool) {
    let (st, ex) = style(h);
    if !own(st) {
        return;
    }
    let flags = DC_TEXT | DC_ICON | DC_BUTTONS | DC_GRADIENT | if active { DC_ACTIVE } else { 0 };
    draw(h, hdc, rc(bar_of(h, st, ex)), flags, st, ex);
}

/// Child `h`'s title bar drawn now, active or not (WM_NCACTIVATE's default,
/// a new title).
pub(crate) fn repaint(h: u64, active: Option<bool>) {
    if !own(crate::old::style_of(h, -16)) || crate::old::state::IsWindowVisible(narrow(h)) == 0 {
        return;
    }
    let hdc = crate::old::GetWindowDC(narrow(h));
    if hdc != 0 {
        match active {
            Some(a) => paint_as(h, hdc, a),
            None => paint(h, hdc),
        }
        crate::old::ReleaseDC(narrow(h), narrow(hdc));
    }
}

/// WM_NCHITTEST's answer for screen point (`x`, `y`) in the frame of child
/// `h`: `None` for a child with neither a title bar nor a sizing border.
pub(crate) fn hit_test(h: u64, x: i32, y: i32) -> Option<i64> {
    let (st, ex) = style(h);
    if st & WS_CHILD == 0 || (!bar::has_caption(st) && st & WS_THICKFRAME == 0) {
        return None;
    }
    let w = screen_rect(h);
    Some(bar::hit(x - w.l, y - w.t, (w.r - w.l, w.b - w.t), frame(st, ex), st, ex))
}

fn point(lparam: u64) -> (i32, i32) {
    (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16))
}

fn command(h: u64, command: u64, lparam: u64) {
    SendMessageW(narrow(h), WM_SYSCOMMAND, narrow(command), narrow(lparam));
}

/// WM_NCLBUTTONDOWN with `code` in child `h`'s frame: the system command it
/// asks for (Learn, WM_SYSCOMMAND); false for a code that is none of these, and
/// for a window whose frame is not user32's.
pub(crate) fn button_down(h: u64, code: u64, lparam: u64) -> bool {
    let (st, ex) = style(h);
    if st & WS_CHILD == 0 {
        return false;
    }
    let code = code as i64;
    match code {
        ht::CAPTION => {
            // Pressing the title bar brings a child to the front; an MDI child
            // becomes the active one.
            crate::old::geometry::set_window_pos(h, 0, 0, 0, 0, 0, 0x3, 0);
            command(h, SC_MOVE | ht::CAPTION as u64, lparam);
        }
        ht::SYSMENU => {
            let b = bar_of(h, st, ex);
            let w = screen_rect(h);
            system_menu(h, w.l + b[0], w.t + b[3]);
        }
        ht::MINBUTTON | ht::MAXBUTTON | ht::CLOSE => {
            if bar::enabled(code, st) && held(h, code) {
                command(
                    h,
                    match code {
                        ht::MINBUTTON if crate::old::geometry::IsIconic(narrow(h)) != 0 => SC_RESTORE,
                        ht::MINBUTTON => SC_MINIMIZE,
                        ht::MAXBUTTON if crate::old::geometry::IsZoomed(narrow(h)) != 0 => SC_RESTORE,
                        ht::MAXBUTTON => SC_MAXIMIZE,
                        _ => SC_CLOSE,
                    },
                    lparam,
                );
            }
        }
        _ => match bar::sizing_edge(code) {
            Some(edge) => command(h, SC_SIZE | u64::from(edge), lparam),
            None => return false,
        },
    }
    true
}

/// WM_NCLBUTTONDBLCLK: the title bar maximizes or restores, the icon closes.
pub(crate) fn double_click(h: u64, code: u64, lparam: u64) -> bool {
    let st = style(h).0;
    if st & WS_CHILD == 0 {
        return false;
    }
    match code as i64 {
        ht::CAPTION
            if crate::old::geometry::IsIconic(narrow(h)) != 0 || crate::old::geometry::IsZoomed(narrow(h)) != 0 =>
        {
            command(h, SC_RESTORE | code, lparam)
        }
        ht::CAPTION if bar::enabled(ht::MAXBUTTON, st) => command(h, SC_MAXIMIZE | code, lparam),
        ht::CAPTION => {}
        ht::SYSMENU => command(h, SC_CLOSE, lparam),
        _ => return button_down(h, code, lparam),
    }
    true
}

/// The window menu of child `h` at a screen point; its choice is sent as
/// WM_SYSCOMMAND.
pub(crate) fn system_menu(h: u64, x: i32, y: i32) {
    let menu = crate::old::menu::GetSystemMenu(narrow(h), 0);
    if menu == 0 {
        return;
    }
    // TPM_RETURNCMD.
    let id = crate::old::menu::TrackPopupMenuEx(narrow(menu), 0x100, x, y, narrow(h), 0);
    if id != 0 {
        command(h, u64::from(id), 0);
    }
}

/// Messages while child `h` has the capture, until `f` says that it is over
/// (false: ended from outside, by a lost capture or WM_QUIT).
pub(crate) fn capture_loop(h: u64, mut f: impl FnMut(&Msg) -> Option<bool>) -> bool {
    crate::old::focus::SetCapture(narrow(h));
    let mut m = Msg::default();
    let at = GuestPtr::of(&mut m);
    let mut end = false;
    while crate::old::focus::GetCapture() == h {
        match crate::old::GetMessageW(narrow(at.addr()), 0, 0, 0) {
            0 => {
                // WM_QUIT is the caller's loop's.
                crate::old::PostQuitMessage(wide(field!(at, Msg.w_param).read()) as i32);
                break;
            }
            r if r < 0 => break,
            _ => {}
        }
        let msg = at.read();
        if let Some(done) = f(&msg) {
            end = done;
            break;
        }
        if !matches!(msg.message, WM_MOUSEMOVE | WM_LBUTTONUP | WM_KEYDOWN) {
            crate::old::TranslateMessage(narrow(at.addr()));
            crate::old::DispatchMessageW(narrow(at.addr()));
        }
    }
    if crate::old::focus::GetCapture() == h {
        crate::old::focus::ReleaseCapture();
    }
    end
}

/// Is the button of `code` still under the pointer when the mouse button goes
/// up?
fn held(h: u64, code: i64) -> bool {
    capture_loop(h, |m| {
        (m.message == WM_LBUTTONUP).then(|| {
            let (x, y) = (m.pt.x, m.pt.y);
            hit_test(h, x, y) == Some(code)
        })
    })
}

/// SC_MOVE and SC_SIZE for child `h` (Learn, WM_ENTERSIZEMOVE): `wparam`'s low
/// four bits say which edge the mouse has, from screen point `lparam`; 0 is the
/// keyboard, whose arrow keys then move the window or its lower right corner.
/// Escape puts it back. False for a window whose frame is not user32's.
pub(crate) fn move_size(h: u64, wparam: u64, lparam: u64) -> bool {
    let st = style(h).0;
    if st & WS_CHILD == 0 || !bar::has_caption(st) && st & WS_THICKFRAME == 0 {
        return false;
    }
    let sizing = wparam & 0xFFF0 == SC_SIZE;
    let fixed = st & WS_THICKFRAME == 0 || crate::old::geometry::IsIconic(narrow(h)) != 0;
    if crate::old::geometry::IsZoomed(narrow(h)) != 0 || sizing && fixed {
        return true;
    }
    let part = (wparam & 0xF) as i64;
    let mouse = part != 0;
    let code = match (sizing, mouse) {
        (false, _) => ht::CAPTION,
        (true, true) => ht::LEFT + part - 1,
        (true, false) => ht::BOTTOMRIGHT,
    };
    let parent = crate::old::state::GetParent(narrow(h));
    let start = edges(screen_rect(h));
    let mut from = point(lparam);
    let mut keyed = (0i32, 0i32);
    let place = |r: bar::Edges| {
        let mut r = rc(r).abi();
        let at = ptr::addr_of(&mut r);
        let (message, wp) = if sizing { (WM_SIZING, bar::sizing_edge(code).unwrap_or(0)) } else { (WM_MOVING, 0) };
        SendMessageW(narrow(h), message, wp as Ptr, narrow(at));
        crate::old::geometry::MapWindowPoints(0, narrow(parent), narrow(at), 2);
        let r = GuestPtr::<Rect>::new(at).read();
        crate::old::geometry::set_window_pos(h, 0, r.left, r.top, r.right - r.left, r.bottom - r.top, KEEP_ORDER, 0);
    };
    SendMessageW(narrow(h), WM_ENTERSIZEMOVE, 0, 0);
    if !mouse {
        let mut p = Point::default();
        crate::old::mouse::GetCursorPos(narrow(ptr::addr_of(&mut p)));
        from = (p.x, p.y);
    }
    call_e(op::FOCUS, &[op::focus::MOVE_SIZE, h]);
    crate::old::winevents::raise(we::event::MOVE_SIZE_START, h, we::objid::WINDOW);
    let kept = capture_loop(h, |m| {
        match m.message {
            WM_MOUSEMOVE => {
                place(bar::drag(start, code, m.pt.x.saturating_sub(from.0), m.pt.y.saturating_sub(from.1)));
            }
            WM_LBUTTONUP => return Some(true),
            WM_KEYDOWN => {
                // The step of an arrow key (inferred).
                const STEP: i32 = 8;
                match wide(m.w_param) {
                    0x1B => return Some(false),
                    0x0D => return Some(true),
                    0x25 => keyed.0 -= STEP,
                    0x26 => keyed.1 -= STEP,
                    0x27 => keyed.0 += STEP,
                    0x28 => keyed.1 += STEP,
                    _ => return None,
                }
                place(bar::drag(start, code, keyed.0, keyed.1));
            }
            _ => {}
        }
        None
    });
    call_e(op::FOCUS, &[op::focus::MOVE_SIZE, 0]);
    crate::old::winevents::raise(we::event::MOVE_SIZE_END, h, we::objid::WINDOW);
    if !kept && crate::old::state::IsWindow(narrow(h)) != 0 {
        place(start);
    }
    SendMessageW(narrow(h), WM_EXITSIZEMOVE, 0, 0);
    true
}
