//! Painting (M9 Task 24, D336): the device contexts of windows, the update region, and
//! the messages that ask a window to draw.

use guest_common::field;
use nt_types::abi::{PaintStruct, Rect};
use nt_types::window::{self as op, PaintRecord, gdi_ext};

use crate::bridge::{Reply, ask, error, fail, set_last};
use crate::handle::{HBrush, HDc, HRgn, Hwnd};
use crate::message::{LParam, LResult, Message, WParam, wm};
use crate::ptr::GuestPtr;
use crate::send::notify;
use crate::window::{Window, ws};

/// `RDW_*`.
pub(crate) mod rdw {
    pub(crate) const INVALIDATE: u32 = 0x1;
    pub(crate) const ERASE: u32 = 0x4;
    pub(crate) const VALIDATE: u32 = 0x8;
    pub(crate) const NOCHILDREN: u32 = 0x40;
    pub(crate) const ALLCHILDREN: u32 = 0x80;
    pub(crate) const UPDATENOW: u32 = 0x100;
    pub(crate) const ERASENOW: u32 = 0x200;
}

/// WM_NCPAINT for the whole frame.
fn paint_frame(hwnd: Hwnd) {
    const WHOLE: WParam = WParam::number(1);
    let _ = notify(Message::new(hwnd, wm::NCPAINT, WHOLE, LParam::ZERO));
}

/// WM_ERASEBKGND with `hdc`: did the window erase? `None` when it is not there.
fn erase(hwnd: Hwnd, hdc: HDc) -> Option<bool> {
    let m = Message::new(hwnd, wm::ERASEBKGND, WParam::number(hdc.wide()), LParam::ZERO);
    notify(m).map(LResult::is_true)
}

/// A pending WM_NCPAINT and background erase, sent now to a window of this thread
/// (Windows sends them from the kernel: `notify`'s guard).
pub(crate) fn erase_now(hwnd: Hwnd) {
    let mut r = PaintRecord::default();
    if !ask(op::ERASE_NOW, (hwnd, GuestPtr::of(&mut r))).quiet::<bool>() {
        return;
    }
    if r.ncpaint != 0 {
        paint_frame(hwnd);
    }
    let hdc = HDc::from_wide(r.hdc);
    if !hdc.is_null() {
        let erased = erase(hwnd, hdc) == Some(true);
        let _ = ask(op::ERASE_DONE, (hwnd, hdc, erased));
    }
    // The program destroyed it meanwhile (native run D35).
    let _ = hwnd.is_valid();
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClientRect(hwnd: Hwnd, rect: GuestPtr<Rect>) -> u32 {
    ask(op::CLIENT_RECT, (hwnd, rect)).told()
}

/// `DCX_WINDOW`.
const WHOLE_WINDOW: u32 = 0x1;

/// `f` for `hwnd`; for the desktop window, which the host does not have, for NULL, the
/// screen (native run D36).
fn on_screen(hwnd: Hwnd, f: impl Fn(Hwnd) -> Reply) -> Reply {
    let reply = f(hwnd);
    if reply.error() == error::INVALID_WINDOW_HANDLE && hwnd.is_desktop() { f(Hwnd::NULL) } else { reply }
}

/// A DC of `hwnd` with the clipping its styles and its class's CS_PARENTDC give (M9 Task
/// 46, D443).
fn dc_of(hwnd: Hwnd, flags: u32) -> HDc {
    const BY_STYLE: bool = true;
    on_screen(hwnd, |hwnd| ask(op::GET_DC, (hwnd, flags, HRgn::NULL, BY_STYLE))).told()
}

/// GetDC: GetDCEx's client DC.
#[unsafe(no_mangle)]
pub extern "system" fn GetDC(hwnd: Hwnd) -> HDc {
    dc_of(hwnd, 0)
}

/// GetWindowDC: GetDCEx's window DC.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowDC(hwnd: Hwnd) -> HDc {
    dc_of(hwnd, WHOLE_WINDOW)
}

/// GetDCEx (D443): the DCX_* flags choose the DC and its clipping; under
/// DCX_INTERSECTRGN or DCX_EXCLUDERGN the system owns `region` once the call succeeds and
/// deletes it when the DC is released.
#[unsafe(no_mangle)]
pub extern "system" fn GetDCEx(hwnd: Hwnd, region: HRgn, flags: u32) -> HDc {
    const AS_ASKED: bool = false;
    on_screen(hwnd, |hwnd| ask(op::GET_DC, (hwnd, flags, region, AS_ASKED))).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn ReleaseDC(hwnd: Hwnd, hdc: HDc) -> i32 {
    on_screen(hwnd, |hwnd| ask(op::RELEASE_DC, (hwnd, hdc))).told()
}

/// BeginPaint: the host takes the update region and gives a DC clipped to it; WM_NCPAINT
/// (after RDW_FRAME) and WM_ERASEBKGND follow here, and a background nobody erased sets
/// fErase (run r1, nobrush-ps). A window that the program destroys there still gives the
/// DC, with the error (native run D35).
#[unsafe(no_mangle)]
pub extern "system" fn BeginPaint(hwnd: Hwnd, ps: GuestPtr<PaintStruct>) -> HDc {
    // The caret is erased before its window paints (D369).
    crate::cursor::caret_before_paint(hwnd.wide());
    let mut r = PaintRecord::default();
    let hdc: HDc = ask(op::BEGIN_PAINT, (hwnd, ps, GuestPtr::of(&mut r))).told();
    if hdc.is_null() {
        return hdc;
    }
    if r.ncpaint != 0 {
        paint_frame(hwnd);
    }
    if (r.erase != 0 && erase(hwnd, hdc) == Some(false)) || r.unerased != 0 {
        field!(ps, PaintStruct.erase).write(1);
    }
    if r.ncpaint != 0 || r.erase != 0 {
        let _ = hwnd.is_valid();
    }
    hdc
}

/// EndPaint answers TRUE for a window; a DC it cannot release leaves the error (run r1,
/// endpaint-zero-ps: ERROR_DC_NOT_FOUND). FALSE for what is none (native run D36), also when it
/// went after BeginPaint (native run D35).
#[unsafe(no_mangle)]
pub extern "system" fn EndPaint(hwnd: Hwnd, ps: GuestPtr<PaintStruct>) -> u32 {
    let e = ask(op::END_PAINT, (hwnd, ps)).error();
    if !hwnd.exists() {
        return fail(error::INVALID_WINDOW_HANDLE);
    }
    if !e.is_success() {
        set_last(e);
    }
    1
}

/// What becomes of the update region: `rect`, `region` or both, or the whole client.
fn update_region(hwnd: Hwnd, rect: GuestPtr<Rect>, region: HRgn, flags: u32) -> Reply {
    ask(op::INVALIDATE, (hwnd, rect, region, flags))
}

const fn invalidate(erase: u32) -> u32 {
    rdw::INVALIDATE | if erase != 0 { rdw::ERASE } else { 0 }
}

/// InvalidateRect answers TRUE even for a window that does not exist, with
/// ERROR_INVALID_WINDOW_HANDLE (run r1, invalidate-invalid-hwnd).
#[unsafe(no_mangle)]
pub extern "system" fn InvalidateRect(hwnd: Hwnd, rect: GuestPtr<Rect>, erase: u32) -> u32 {
    let reply = update_region(hwnd, rect, HRgn::NULL, invalidate(erase));
    if reply.error() == error::INVALID_WINDOW_HANDLE {
        set_last(reply.error());
        return 1;
    }
    reply.told()
}

#[unsafe(no_mangle)]
pub extern "system" fn ValidateRect(hwnd: Hwnd, rect: GuestPtr<Rect>) -> u32 {
    update_region(hwnd, rect, HRgn::NULL, rdw::VALIDATE).told()
}

/// InvalidateRgn (M9 Task 46, D443): `region` in client coordinates joins the update
/// region (NULL: the whole client), children as InvalidateRect takes them; the answer is
/// always nonzero (Learn), an error is only the last error.
#[unsafe(no_mangle)]
pub extern "system" fn InvalidateRgn(hwnd: Hwnd, region: HRgn, erase: u32) -> u32 {
    let _: u64 = update_region(hwnd, GuestPtr::null(), region, invalidate(erase)).told();
    1
}

/// ValidateRgn (D443): `region` in client coordinates leaves the update region (NULL: all
/// of it).
#[unsafe(no_mangle)]
pub extern "system" fn ValidateRgn(hwnd: Hwnd, region: HRgn) -> u32 {
    update_region(hwnd, GuestPtr::null(), region, rdw::VALIDATE).told()
}

/// The messages RDW_ERASENOW and RDW_UPDATENOW (`flags`) are for, sent now to `hwnd` and
/// then to its children in z-order: with RDW_ALLCHILDREN, without RDW_NOCHILDREN if the
/// window does not clip its children (Learn, RedrawWindow; D1141).
fn update_now(hwnd: Hwnd, flags: u32) {
    if flags & rdw::ERASENOW != 0 {
        erase_now(hwnd);
    }
    if flags & rdw::UPDATENOW != 0 && ask(op::PAINT_PENDING, (hwnd,)).quiet() {
        hwnd.send(wm::PAINT, WParam::ZERO, LParam::ZERO);
    }
    let children = flags & rdw::ALLCHILDREN != 0
        || flags & rdw::NOCHILDREN == 0 && hwnd.style() & ws::CLIPCHILDREN == 0 && hwnd.exists();
    if children {
        crate::focus::own_children(hwnd.wide(), |child| update_now(Hwnd::from_wide(child), flags));
    }
}

/// UpdateWindow sends WM_PAINT now if the update region is not empty, and to the children
/// that have one (D1141: not documented; Wine and ReactOS agree on it).
#[unsafe(no_mangle)]
pub extern "system" fn UpdateWindow(hwnd: Hwnd) -> u32 {
    if let Err(e) = ask(op::PAINT_PENDING, (hwnd,)).ok::<bool>() {
        return fail(e);
    }
    update_now(hwnd, rdw::UPDATENOW | rdw::ALLCHILDREN);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn RedrawWindow(hwnd: Hwnd, rect: GuestPtr<Rect>, region: HRgn, flags: u32) -> u32 {
    if let Err(e) = update_region(hwnd, rect, region, flags).ok::<bool>() {
        return fail(e);
    }
    if !hwnd.is_null() && flags & (rdw::ERASENOW | rdw::UPDATENOW) != 0 {
        // An update erases too.
        update_now(hwnd, flags | rdw::ERASENOW);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetUpdateRect(hwnd: Hwnd, rect: GuestPtr<Rect>, erase: u32) -> u32 {
    if erase != 0 {
        erase_now(hwnd);
    }
    let reply = ask(op::UPDATE_RECT, (hwnd, rect));
    // The desktop window has none, which is no error (native run D36).
    if reply.error() == error::INVALID_WINDOW_HANDLE && hwnd.is_desktop() { reply.quiet() } else { reply.told() }
}

/// The kind of the region, 0 for a failure. The desktop window's is empty (native run D37).
#[unsafe(no_mangle)]
pub extern "system" fn GetUpdateRgn(hwnd: Hwnd, region: HRgn, erase: u32) -> i32 {
    if erase != 0 {
        erase_now(hwnd);
    }
    let reply = ask(op::UPDATE_RGN, (hwnd, region));
    if reply.error() != error::INVALID_WINDOW_HANDLE || !hwnd.is_desktop() {
        return reply.told();
    }
    const NULLREGION: i32 = 1;
    match ask(op::GDI_DC, (gdi_ext::SET_RECT_RGN, region, 0i32, 0i32, 0i32, 0i32)).ok::<u64>() {
        Ok(_) => NULLREGION,
        Err(e) => fail(e),
    }
}

/// FillRect: user32's, drawn by the host's GDI (a brush handle or `COLOR_* + 1`).
#[unsafe(no_mangle)]
pub extern "system" fn FillRect(hdc: HDc, rect: GuestPtr<Rect>, brush: HBrush) -> i32 {
    ask(op::GDI_FILL_RECT, (hdc, rect, brush)).told()
}
