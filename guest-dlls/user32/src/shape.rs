//! Layered windows, window regions and message filters (M9 Task 46,
//! D443): the host keeps the state (bridge operation SHAPE); user32 sends
//! SetWindowRgn's WM_WINDOWPOSCHANGING and WM_WINDOWPOSCHANGED.

use crate::old::{call, call_e, ptr};
use nt_types::window::{self as op, LayeredAttributes, shape as sel};
use nt_types::{Ptr, SPtr};

const SWP_NOSIZE: u32 = 0x1;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOREDRAW: u32 = 0x8;
const SWP_NOACTIVATE: u32 = 0x10;
const SWP_FRAMECHANGED: u32 = 0x20;

fn shape(selector: u64, args: &[u64]) -> u64 {
    let mut v = [0u64; 6];
    v[0] = selector;
    v[1..1 + args.len()].copy_from_slice(args);
    call(op::SHAPE, &v[..1 + args.len()])
}

/// SetLayeredWindowAttributes: the colour key (LWA_COLORKEY) and constant
/// alpha (LWA_ALPHA) of a WS_EX_LAYERED window; FALSE with
/// ERROR_INVALID_PARAMETER for a window that is not layered.
#[unsafe(no_mangle)]
pub extern "system" fn SetLayeredWindowAttributes(hwnd: SPtr, key: u32, alpha: u8, flags: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    shape(sel::LAYERED_SET, &[hwnd, u64::from(key), u64::from(alpha), u64::from(flags)]) as u32
}

/// GetLayeredWindowAttributes: what SetLayeredWindowAttributes set; each
/// out pointer may be NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetLayeredWindowAttributes(hwnd: SPtr, key: Ptr, alpha: Ptr, flags: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let key = nt_types::wide(key);
    let alpha = nt_types::wide(alpha);
    let flags = nt_types::wide(flags);
    let mut out = LayeredAttributes::default();
    if shape(sel::LAYERED_GET, &[hwnd, ptr::addr_of(&mut out)]) == 0 {
        return 0;
    }
    if key != 0 {
        ptr::write_u32(key, out.key);
    }
    if alpha != 0 {
        ptr::write_u8(alpha, out.alpha as u8);
    }
    if flags != 0 {
        ptr::write_u32(flags, out.flags);
    }
    1
}

/// SetWindowRgn: the window region, in window coordinates, which the
/// system owns from now on; WM_WINDOWPOSCHANGING and WM_WINDOWPOSCHANGED
/// follow (Learn), with SWP_NOREDRAW unless `redraw`. A SetWindowPos that
/// changes nothing ends after WM_WINDOWPOSCHANGING (Task 25's
/// SetWindowPos), so the call carries SWP_FRAMECHANGED, which sends both
/// (and WM_NCCALCSIZE; memory: Windows' own sequence is not documented).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowRgn(hwnd: SPtr, hrgn: SPtr, redraw: u32) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let hrgn = nt_types::wide_s(hrgn);
    if shape(sel::RGN_SET, &[hwnd, hrgn, u64::from(redraw != 0)]) == 0 {
        return 0;
    }
    let flags = SWP_NOSIZE
        | SWP_NOMOVE
        | SWP_NOZORDER
        | SWP_NOACTIVATE
        | SWP_FRAMECHANGED
        | if redraw != 0 { 0 } else { SWP_NOREDRAW };
    crate::old::geometry::set_window_pos(hwnd, 0, 0, 0, 0, 0, flags, 0);
    1
}

/// GetWindowRgn: a copy of the window region into `hrgn`; ERROR (0) when
/// the window has none.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowRgn(hwnd: SPtr, hrgn: SPtr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let hrgn = nt_types::wide_s(hrgn);
    shape(sel::RGN_GET, &[hwnd, hrgn]) as i32
}

/// GetWindowRgnBox: the window region's bounds; ERROR (0) without one.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowRgnBox(hwnd: SPtr, rect: Ptr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let rect = nt_types::wide(rect);
    if rect == 0 {
        ptr::set_last_error(998);
        return 0;
    }
    shape(sel::RGN_BOX, &[hwnd, rect]) as i32
}

/// ChangeWindowMessageFilterEx: the window's message filter, with
/// CHANGEFILTERSTRUCT's ExtStatus. minwine has no integrity levels, so
/// the filter blocks nothing (D443).
#[unsafe(no_mangle)]
pub extern "system" fn ChangeWindowMessageFilterEx(hwnd: SPtr, message: u32, action: u32, cfs: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let cfs = nt_types::wide(cfs);
    shape(sel::MSG_FILTER, &[hwnd, u64::from(message), u64::from(action), cfs]) as u32
}

/// Whether window `hwnd` takes the mouse at screen point (x, y): its window
/// region and a layered window's transparency (the mouse hit test).
pub(crate) fn takes_point(hwnd: u64, x: i32, y: i32) -> bool {
    let (v, e) = call_e(op::SHAPE, &[sel::HIT, hwnd, x as i64 as u64, y as i64 as u64]);
    e != 0 || v != 0
}
