//! What a window's surface shows, elsewhere or moved (D1314): PrintWindow,
//! ScrollDC and ExcludeUpdateRgn.

use nt_types::abi::Rect;
use nt_types::window::{self as op, gdi_dc};

use crate::bridge::{Slot, Win32, ask, ask_slots, fail};
use crate::handle::{HDc, HRgn, Hwnd};
use crate::paint::{GetClientRect, GetDC, GetWindowDC, RedrawWindow, ReleaseDC, rdw};
use crate::ptr::GuestPtr;
use crate::rect::Rc;
use crate::window::Window;
use crate::{geometry, scroll};

/// The DC of a window, given back when it is no longer needed.
struct WindowDc {
    hwnd: Hwnd,
    hdc: HDc,
}

impl Drop for WindowDc {
    fn drop(&mut self) {
        ReleaseDC(self.hwnd, self.hdc);
    }
}

/// `BOOL PrintWindow(HWND, HDC to, UINT flags)`: the window's picture. Learn
/// has the window draw it, asked by WM_PRINT; here the window paints what is
/// due and its surface is copied, so a hidden window, which has none, and
/// another program's are ERROR_NOT_SUPPORTED, and the frame that the
/// compositor draws around a window is not in the picture. A NULL `to` is no error (native
/// run D36).
#[unsafe(no_mangle)]
pub extern "system" fn PrintWindow(hwnd: Hwnd, to: HDc, flags: u32) -> u32 {
    const PW_CLIENTONLY: u32 = 1;
    const PW_RENDERFULLCONTENT: u32 = 2;
    const SRCCOPY: u32 = 0x00CC_0020;
    if !hwnd.is_valid() {
        return 0;
    }
    if flags & !(PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0 {
        return fail(Win32::INVALID_PARAMETER);
    }
    if hwnd.is_foreign() || !hwnd.is_visible() {
        return fail(Win32::NOT_SUPPORTED);
    }
    RedrawWindow(hwnd, GuestPtr::null(), HRgn::NULL, rdw::ALLCHILDREN | rdw::UPDATENOW);
    let mut r = Rect::default();
    let at = GuestPtr::of(&mut r);
    let hdc = if flags & PW_CLIENTONLY != 0 {
        GetClientRect(hwnd, at);
        GetDC(hwnd)
    } else {
        geometry::GetWindowRect(hwnd.raw(), at.arg());
        GetWindowDC(hwnd)
    };
    if hdc.is_null() {
        // Its procedure destroyed it, painting.
        return 0;
    }
    let from = WindowDc { hwnd, hdc };
    if to.is_null() {
        return 1;
    }
    let (w, h) = (r.right.saturating_sub(r.left), r.bottom.saturating_sub(r.top));
    let args = [to.slot(), 0, 0, w.slot(), h.slot(), from.hdc.slot(), 0, 0, w.slot(), h.slot(), SRCCOPY.slot(), 0];
    match ask_slots(op::GDI_BLT, &args).ok::<bool>() {
        Ok(true) => 1,
        Ok(false) => fail(Win32::SUCCESS),
        Err(e) => fail(e),
    }
}

/// `BOOL ScrollDC(HDC, int dx, int dy, const RECT *scroll, const RECT *clip,
/// HRGN update, RECT *bounds)`: the bits of `scroll`, or of all that the DC
/// shows, move; only the inside of `clip` changes. What the move uncovers goes
/// into `update` and `bounds` and is not repainted (Learn). The distances are
/// device units and taken as logical ones, which they are in MM_TEXT.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollDC(
    hdc: HDc,
    dx: i32,
    dy: i32,
    scroll: GuestPtr<Rect>,
    clip: GuestPtr<Rect>,
    update: HRgn,
    bounds: GuestPtr<Rect>,
) -> u32 {
    let given = |p: GuestPtr<Rect>| (!p.is_null()).then(|| Rc::from(p.read()));
    let (scroll, clip) = (given(scroll), given(clip));
    let mut shown = Rect::default();
    if let Err(e) = ask(op::GDI_DC, (gdi_dc::CLIP_BOX, hdc, GuestPtr::of(&mut shown))).ok::<u64>() {
        return fail(e);
    }
    let within = |a: Rc, b: Option<Rc>| b.map_or(a, |b| scroll::intersect(a, b));
    let shown = Rc::from(shown);
    let area = within(shown, scroll);
    let to = within(scroll::intersect(scroll::shifted(area, dx, dy), shown), clip);
    if !to.empty() && (dx, dy) != (0, 0) && !scroll::move_bits(hdc.slot(), to, dx, dy) {
        return 0;
    }
    let left = within(area, clip);
    let (parts, n) = scroll::uncovered(left, scroll::intersect(to, left));
    scroll::report(&parts, n, update.slot(), bounds.addr());
    1
}

/// A region of user32's own.
struct Region(HRgn);

impl Drop for Region {
    fn drop(&mut self) {
        let _ = ask(op::GDI_DELETE, (self.0, 0u32));
    }
}

/// `int ExcludeUpdateRgn(HDC, HWND)`: nothing is drawn into what the window
/// still has to paint; the kind of the clip region that is left.
#[unsafe(no_mangle)]
pub extern "system" fn ExcludeUpdateRgn(hdc: HDc, hwnd: Hwnd) -> i32 {
    const RGN_DIFF: u32 = 4;
    let region = Region(ask(op::GDI_RECT_RGN, (0i32, 0i32, 0i32, 0i32)).told());
    if region.0.is_null() {
        return 0;
    }
    if let Err(e) = ask(op::UPDATE_RGN, (hwnd, region.0)).ok::<i32>() {
        return fail(e);
    }
    match ask(op::GDI_DC, (gdi_dc::SELECT_CLIP, hdc, region.0, RGN_DIFF)).ok() {
        Ok(kind) => kind,
        Err(e) => fail(e),
    }
}
