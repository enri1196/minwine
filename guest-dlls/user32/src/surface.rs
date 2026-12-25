//! What a window's surface shows, elsewhere or moved (D1314): PrintWindow,
//! ScrollDC and ExcludeUpdateRgn.

use crate::ptr;
use crate::query::{ERROR_INVALID_WINDOW_HANDLE, fail};
use crate::rect::Rc;
use crate::state::{IsWindow, IsWindowVisible, foreign};
use crate::{call_e, geometry, mask, scroll};
use nt_types::abi::Rect;
use nt_types::window::{self as op, gdi_dc};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const SRCCOPY: u64 = 0x00CC_0020;

fn s(v: i32) -> u64 {
    i64::from(v) as u64
}

/// `BOOL PrintWindow(HWND, HDC to, UINT flags)`: the window's picture. Learn
/// has the window draw it, asked by WM_PRINT; here the window paints what is
/// due and its surface is copied, so a hidden window, which has none, and
/// another program's are ERROR_NOT_SUPPORTED, and the frame that the
/// compositor draws around a window is not in the picture.
#[unsafe(no_mangle)]
pub extern "system" fn PrintWindow(hwnd: SPtr, to: SPtr, flags: u32) -> u32 {
    const PW_CLIENTONLY: u32 = 1;
    const PW_RENDERFULLCONTENT: u32 = 2;
    const RDW_ALLCHILDREN_UPDATENOW: u32 = 0x80 | 0x100;
    if IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    if flags & !(PW_CLIENTONLY | PW_RENDERFULLCONTENT) != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if foreign(wide_s(hwnd)) || IsWindowVisible(hwnd) == 0 {
        return fail(ERROR_NOT_SUPPORTED);
    }
    crate::RedrawWindow(hwnd, 0, 0, RDW_ALLCHILDREN_UPDATENOW);
    let mut r = Rect::default();
    let client = flags & PW_CLIENTONLY != 0;
    let at = narrow(ptr::addr_of(&mut r));
    let from = if client {
        crate::GetClientRect(hwnd, at);
        crate::GetDC(hwnd)
    } else {
        geometry::GetWindowRect(hwnd, at);
        crate::GetWindowDC(hwnd)
    };
    if from == 0 {
        return 0;
    }
    let (w, h) = (s(r.right.saturating_sub(r.left)), s(r.bottom.saturating_sub(r.top)));
    let (ok, e) = call_e(op::GDI_BLT, &[wide_s(to), 0, 0, w, h, from, 0, 0, w, h, SRCCOPY, 0]);
    crate::ReleaseDC(hwnd, narrow(from));
    if ok == 0 { fail(e) } else { 1 }
}

/// `BOOL ScrollDC(HDC, int dx, int dy, const RECT *scroll, const RECT *clip,
/// HRGN update, RECT *bounds)`: the bits of `scroll`, or of all that the DC
/// shows, move; only the inside of `clip` changes. What the move uncovers goes
/// into `update` and `bounds` and is not repainted (Learn). The distances are
/// device units and taken as logical ones, which they are in MM_TEXT.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollDC(hdc: SPtr, dx: i32, dy: i32, scroll: Ptr, clip: Ptr, update: SPtr, bounds: Ptr) -> u32 {
    let dc = wide_s(hdc);
    let mut shown = Rect::default();
    let (_, e) = call_e(op::GDI_DC, &[gdi_dc::CLIP_BOX, dc, ptr::addr_of(&mut shown)]);
    if e != 0 {
        return fail(e);
    }
    let within = |a: Rc, p: Ptr| if p == 0 { a } else { scroll::intersect(a, Rc::read(wide(p))) };
    let shown = Rc::from(shown);
    let area = within(shown, scroll);
    let to = within(scroll::intersect(scroll::shifted(area, dx, dy), shown), clip);
    if !to.empty() && (dx, dy) != (0, 0) && !scroll::move_bits(dc, to, dx, dy) {
        return 0;
    }
    let left = within(area, clip);
    let (parts, n) = scroll::uncovered(left, scroll::intersect(to, left));
    scroll::report(&parts, n, wide_s(update), wide(bounds));
    1
}

/// `int ExcludeUpdateRgn(HDC, HWND)`: nothing is drawn into what the window
/// still has to paint; the kind of the clip region that is left.
#[unsafe(no_mangle)]
pub extern "system" fn ExcludeUpdateRgn(hdc: SPtr, hwnd: SPtr) -> i32 {
    const RGN_DIFF: u64 = 4;
    let region = call_e(op::GDI_RECT_RGN, &[0, 0, 0, 0]).0;
    let (_, e) = call_e(op::UPDATE_RGN, &[wide_s(hwnd), region]);
    let (kind, e) =
        if e == 0 { call_e(op::GDI_DC, &[gdi_dc::SELECT_CLIP, wide_s(hdc), region, RGN_DIFF]) } else { (0, e) };
    mask::delete(region);
    if e != 0 {
        return fail(e) as i32;
    }
    kind as i32
}
