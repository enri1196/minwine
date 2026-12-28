//! The mouse in user32 (M9 Task 28, D429, D430): completing a pointer
//! record in the retrieving thread (the hit test with WM_NCHITTEST, the
//! WM_MOUSEACTIVATE chain and the click's activation, WM_SETCURSOR), and
//! DefWindowProc's mouse messages. Orders are native runs r1 to r3 of
//! `m9_mouse_probe`.
use crate::old::ptr::GuestPtr;
use crate::old::{SendMessageW, call, ptr};
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::TrackMouseEvent;
use nt_types::window::{self as op, MessageRecord, TrackState, mouse as sel, record as rec};

const WM_SETCURSOR: u32 = 0x20;
const WM_MOUSEACTIVATE: u32 = 0x21;
const WM_CONTEXTMENU: u32 = 0x7B;
const WM_NCHITTEST: u32 = 0x84;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_PARENTNOTIFY: u32 = 0x210;
const WM_APPCOMMAND: u32 = 0x319;

const HTERROR: i64 = -2;
const HTTRANSPARENT: i64 = -1;
const HTNOWHERE: i64 = 0;
const HTCLIENT: i64 = 1;
const HTMENU: i64 = 5;
const HTBORDER: i64 = 18;

const MA_ACTIVATE: u64 = 1;
const MA_ACTIVATEANDEAT: u64 = 2;
const MA_NOACTIVATEANDEAT: u64 = 4;

const WS_CHILD: u32 = 0x4000_0000;
const WS_BORDER: u32 = 0x0080_0000;
const WS_EX_NOPARENTNOTIFY: u32 = 0x4;
const CWP_SKIPINVISIBLE: u32 = 1;
const CWP_SKIPDISABLED: u32 = 2;
const GW_HWNDNEXT: u32 = 2;
const GA_PARENT: u32 = 1;
const GA_ROOT: u32 = 2;

fn makelong(lo: i64, hi: u32) -> u64 {
    u64::from((lo as u16 as u32) | (hi << 16))
}

fn point(lp: u64) -> (i32, i32) {
    (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16))
}

fn pack(x: i32, y: i32) -> u64 {
    i64::from(((x as u32) & 0xFFFF | ((y as u32) & 0xFFFF) << 16) as i32) as u64
}

fn style(h: u64) -> u32 {
    crate::old::GetWindowLongW(nt_types::narrow(h), -16)
}

fn ex_style(h: u64) -> u32 {
    crate::old::GetWindowLongW(nt_types::narrow(h), -20)
}

fn is_child(h: u64) -> bool {
    style(h) & WS_CHILD != 0
}

fn window_rect(h: u64) -> [i32; 4] {
    let mut r = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut r)));
    r
}

fn client_origin(h: u64) -> (i32, i32) {
    let mut p = [0i32; 2];
    crate::old::geometry::ClientToScreen(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut p)));
    (p[0], p[1])
}

fn inside(r: [i32; 4], x: i32, y: i32) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

/// The deepest visible, enabled child of `w` at screen point (x, y), or `w`.
fn deepest(mut w: u64, x: i32, y: i32) -> u64 {
    for _ in 0..64 {
        let (ox, oy) = client_origin(w);
        let pt = u64::from((x - ox) as u32) | (u64::from((y - oy) as u32) << 32);
        // The hit test: window regions and layered transparency count (D443).
        let c = crate::old::focus::child_hit(w, pt, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED);
        if c == 0 || c == w {
            return w;
        }
        w = c;
    }
    w
}

/// The visible, enabled sibling beneath `w` at (x, y), if any.
fn beneath(w: u64, x: i32, y: i32) -> Option<u64> {
    let mut s = crate::old::focus::GetWindow(nt_types::narrow(w), GW_HWNDNEXT);
    for _ in 0..1024 {
        if s == 0 {
            return None;
        }
        if crate::old::state::IsWindowVisible(nt_types::narrow(s)) != 0
            && crate::old::state::IsWindowEnabled(nt_types::narrow(s)) != 0
            && inside(window_rect(s), x, y)
            && crate::old::shape::takes_point(s, x, y)
        {
            return Some(s);
        }
        s = crate::old::focus::GetWindow(nt_types::narrow(s), GW_HWNDNEXT);
    }
    None
}

/// The window under (x, y) in `root` and its hit-test code (D430): the
/// deepest child, asked with WM_NCHITTEST; HTTRANSPARENT passes the point
/// to the window beneath, then to the parent (r1 `t-click-static`). A
/// point outside a window's region, or on a layered window's transparent
/// part, passes the same way without a WM_NCHITTEST (D443); off the
/// top-level window it is nowhere.
fn hit_test(root: u64, x: i32, y: i32) -> (u64, i64) {
    if !crate::old::shape::takes_point(root, x, y) {
        return (root, HTNOWHERE);
    }
    let mut w = deepest(root, x, y);
    for _ in 0..64 {
        let hit = if w == root || crate::old::shape::takes_point(w, x, y) {
            SendMessageW(nt_types::narrow(w), WM_NCHITTEST, 0, nt_types::narrow(pack(x, y))) as i32 as i64
        } else {
            HTTRANSPARENT
        };
        if hit != HTTRANSPARENT {
            return (w, hit);
        }
        if let Some(b) = beneath(w, x, y) {
            w = deepest(b, x, y);
        } else if is_child(w) {
            w = crate::old::focus::GetAncestor(nt_types::narrow(w), GA_PARENT);
        } else {
            return (w, HTNOWHERE);
        }
    }
    (w, HTNOWHERE)
}

fn done(target: u64, hit: i64, drop: bool) {
    let flags = if drop { sel::COMPLETE_DROP } else { 0 };
    call(op::MOUSE, &[sel::COMPLETE, target, hit as u64, flags]);
}

fn is_press(m: u32) -> bool {
    matches!(m, 0x201 | 0x204 | 0x207 | 0x20B)
}

/// A child's press tells its ancestors (r1 `A.pnot:0x201,51,51`): the
/// message (and an X button in the high word) and the point in each
/// parent's client.
fn parent_notify(target: u64, base: u32, wparam: u64, x: i32, y: i32) {
    let mut w = target;
    for _ in 0..64 {
        if !is_child(w) || ex_style(w) & WS_EX_NOPARENTNOTIFY != 0 {
            return;
        }
        let p = crate::old::focus::GetAncestor(nt_types::narrow(w), GA_PARENT);
        if p == 0 {
            return;
        }
        let (ox, oy) = client_origin(p);
        let hi = if base == 0x20B { wparam & 0xFFFF_0000 } else { 0 };
        SendMessageW(
            nt_types::narrow(p),
            WM_PARENTNOTIFY,
            nt_types::narrow(u64::from(base) | hi),
            nt_types::narrow(pack(x - ox, y - oy)),
        );
        w = p;
    }
}

/// Complete pointer record `r` (D430) and tell the host.
pub(crate) fn complete(r: &MessageRecord) {
    let (root, base, wparam, lparam, flags) = (r.hwnd, r.message as u32, r.wparam, r.lparam, r.flags);
    // The capture window takes it as it is: no hit test, no WM_SETCURSOR.
    if flags & rec::FLAG_CAPTURED != 0 {
        done(root, HTCLIENT, false);
        return;
    }
    let (x, y) = point(lparam);
    // A disabled top-level window: WM_SETCURSOR with HTERROR only (r3
    // `t-click-disabled-b`).
    if crate::old::state::IsWindowEnabled(nt_types::narrow(root)) == 0 {
        SendMessageW(
            nt_types::narrow(root),
            WM_SETCURSOR,
            nt_types::narrow(root),
            nt_types::narrow(makelong(HTERROR, base)),
        );
        done(root, HTERROR, true);
        return;
    }
    let (target, hit) = hit_test(root, x, y);
    if target == 0 || hit == HTNOWHERE {
        done(target, hit, true);
        return;
    }
    let mut eat = false;
    if is_press(base) {
        parent_notify(target, base, wparam, x, y);
        let top = crate::old::focus::GetAncestor(nt_types::narrow(target), GA_ROOT);
        let top = if top == 0 { target } else { top };
        // WM_MOUSEACTIVATE for a child, or a top-level window that is not
        // the active one (r1 `t-dbl-child`; none on the active A).
        if target != top || crate::old::focus::GetForegroundWindow() != top {
            let ma = SendMessageW(
                nt_types::narrow(target),
                WM_MOUSEACTIVATE,
                nt_types::narrow(top),
                nt_types::narrow(makelong(hit, base)),
            );
            if (ma == MA_ACTIVATE || ma == MA_ACTIVATEANDEAT) && crate::old::focus::GetForegroundWindow() != top {
                crate::old::focus::click_activate(top);
            }
            eat = ma == MA_ACTIVATEANDEAT || ma == MA_NOACTIVATEANDEAT;
        }
    }
    SendMessageW(
        nt_types::narrow(target),
        WM_SETCURSOR,
        nt_types::narrow(target),
        nt_types::narrow(makelong(hit, base)),
    );
    done(target, hit, eat);
}

/// DefWindowProc's WM_NCHITTEST beyond the scroll bars (D430): a child's
/// border, a top-level window's menu bar band, the client, or nowhere.
pub(crate) fn default_hit_test(hwnd: u64, lparam: u64) -> u64 {
    let (x, y) = point(lparam);
    let wr = window_rect(hwnd);
    if !inside(wr, x, y) {
        return HTNOWHERE as u64;
    }
    let (ox, oy) = client_origin(hwnd);
    let mut cr = [0i32; 4];
    crate::old::GetClientRect(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut cr)));
    if inside([ox, oy, ox + cr[2], oy + cr[3]], x, y) {
        return HTCLIENT as u64;
    }
    if !is_child(hwnd) {
        // The top-level window's native rectangle shows the menu bar above
        // the client (D366, D370).
        return if y < oy { HTMENU as u64 } else { HTCLIENT as u64 };
    }
    // A title bar or a sizing border (D1314).
    if let Some(hit) = crate::old::caption::hit_test(hwnd, x, y) {
        return hit as u64;
    }
    if style(hwnd) & WS_BORDER != 0 {
        return HTBORDER as u64;
    }
    HTNOWHERE as u64
}

/// DefWindowProc's mouse messages (D430); `None` for others.
pub(crate) fn default_mouse(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> Option<u64> {
    let parent = || if is_child(hwnd) { crate::old::focus::GetAncestor(nt_types::narrow(hwnd), GA_PARENT) } else { 0 };
    match message {
        // A child asks its parent first (r1 `A.mact` after `C.mact`).
        WM_MOUSEACTIVATE => {
            let p = parent();
            if p != 0 {
                let r = SendMessageW(nt_types::narrow(p), message, nt_types::narrow(wparam), nt_types::narrow(lparam));
                if r != 0 {
                    return Some(r);
                }
            }
            Some(MA_ACTIVATE)
        }
        // The wheel goes up to the parent (r1 `t-wheel-over-child-focus-a`).
        0x20A | 0x20E | WM_CONTEXTMENU | WM_APPCOMMAND => {
            let p = parent();
            Some(if p != 0 {
                SendMessageW(nt_types::narrow(p), message, nt_types::narrow(wparam), nt_types::narrow(lparam))
            } else {
                0
            })
        }
        // A right release asks for the context menu at the screen point
        // (r1 `A.ctxmenu:A,s250,150`).
        0x205 => {
            let (x, y) = point(lparam);
            let (ox, oy) = client_origin(hwnd);
            SendMessageW(
                nt_types::narrow(hwnd),
                WM_CONTEXTMENU,
                nt_types::narrow(hwnd),
                nt_types::narrow(pack(x + ox, y + oy)),
            );
            Some(0)
        }
        // An X button's release is a browser command (r1
        // `A.appcmd:A,0x80010000`): FAPPCOMMAND_MOUSE with BACKWARD (1) or
        // FORWARD (2).
        0x20C => {
            let x = (wparam >> 16) & 0xFFFF;
            SendMessageW(
                nt_types::narrow(hwnd),
                WM_APPCOMMAND,
                nt_types::narrow(hwnd),
                nt_types::narrow((0x8000 | x) << 16),
            );
            Some(1)
        }
        WM_MOUSEMOVE => Some(0),
        _ => None,
    }
}

// ------------------------------------------------------------ settings and tracking (D429, D430)

#[unsafe(no_mangle)]
pub extern "system" fn GetDoubleClickTime() -> u32 {
    call(op::MOUSE, &[sel::GET_DOUBLE_TIME]) as u32
}

/// SetDoubleClickTime (r1 `dblclk-*`): TRUE; 0 is 500, more than 5000 is
/// 5000. The process's setting only (D429).
#[unsafe(no_mangle)]
pub extern "system" fn SetDoubleClickTime(ms: u32) -> u32 {
    call(op::MOUSE, &[sel::SET_DOUBLE_TIME, u64::from(ms)]) as u32
}

const TME_KNOWN: u32 = 0x1 | 0x2 | 0x10 | 0x4000_0000 | 0x8000_0000;
const TME_QUERY: u32 = 0x4000_0000;

/// TrackMouseEvent (D430; r1 `tme-*`): cbSize must be the structure's (87), a flag
/// outside TME_HOVER, TME_LEAVE, TME_NONCLIENT, TME_QUERY and TME_CANCEL
/// is 1004, a missing window 1400; TME_QUERY fills the structure.
#[unsafe(no_mangle)]
pub extern "system" fn TrackMouseEvent(tme: Ptr) -> u32 {
    let tme = nt_types::wide(tme);
    let tme = GuestPtr::<TrackMouseEvent>::new(tme);
    if tme.is_null() || field!(tme, TrackMouseEvent.cb_size).read() != size_of::<TrackMouseEvent>() as u32 {
        ptr::set_last_error(87);
        return 0;
    }
    let (flags, hwnd, hover) = (
        field!(tme, TrackMouseEvent.flags).read(),
        field!(tme, TrackMouseEvent.hwnd_track).read(),
        field!(tme, TrackMouseEvent.hover_time).read(),
    );
    if flags & !TME_KNOWN != 0 {
        ptr::set_last_error(1004);
        return 0;
    }
    if flags & TME_QUERY != 0 {
        let mut v = TrackState::default();
        call(op::MOUSE, &[sel::TRACK_QUERY, ptr::addr_of(&mut v)]);
        // The fields after cbSize, one by one (D688 rule 10).
        field!(tme, TrackMouseEvent.flags).write(v.flags as u32);
        field!(tme, TrackMouseEvent.hwnd_track).write(nt_types::narrow(v.hwnd));
        field!(tme, TrackMouseEvent.hover_time).write(v.hover as u32);
        return 1;
    }
    if hwnd == 0 || crate::old::state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    if flags == 0 {
        return 1;
    }
    call(op::MOUSE, &[sel::TRACK, nt_types::wide_s(hwnd), u64::from(flags), u64::from(hover)]) as u32
}

// ------------------------------------------------------------ the cursor's position and clip (D432)

/// GetCursorPos: the last point seen over the process's surfaces, in the
/// caller's view; a null or bad buffer is FALSE with 998 (r1).
#[unsafe(no_mangle)]
pub extern "system" fn GetCursorPos(pt: Ptr) -> u32 {
    let pt = nt_types::wide(pt);
    call(op::MOUSE, &[sel::GET_POS, pt, 0]) as u32
}

/// `BOOL GetLastInputInfo(PLASTINPUTINFO plii)` (D798): the tick count of
/// the last key or pointer event the process's surfaces received (Learn:
/// the session's last input; minwine sees only its own surfaces', `limit
/// last-input-own-surfaces`); before the first, the time of the first
/// query (inferred). `cbSize` other than 8 is FALSE with
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetLastInputInfo(plii: Ptr) -> u32 {
    let plii = nt_types::wide(plii);
    use nt_types::abi::LastInputInfo;
    let p = GuestPtr::<LastInputInfo>::new(plii);
    if p.is_null() {
        ptr::set_last_error(998);
        return 0;
    }
    if field!(p, LastInputInfo.cb_size).read() as usize != core::mem::size_of::<LastInputInfo>() {
        ptr::set_last_error(87);
        return 0;
    }
    let t = call(op::MOUSE, &[sel::LAST_INPUT]);
    field!(p, LastInputInfo.time).write(t as u32);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPhysicalCursorPos(pt: Ptr) -> u32 {
    let pt = nt_types::wide(pt);
    call(op::MOUSE, &[sel::GET_POS, pt, 1]) as u32
}

/// SetCursorPos: a warp inside the surface the pointer is over; elsewhere
/// FALSE with ERROR_ACCESS_DENIED, which Wayland cannot do (D428, D432).
#[unsafe(no_mangle)]
pub extern "system" fn SetCursorPos(x: i32, y: i32) -> u32 {
    call(op::MOUSE, &[sel::SET_POS, x as i64 as u64, y as i64 as u64, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetPhysicalCursorPos(x: i32, y: i32) -> u32 {
    call(op::MOUSE, &[sel::SET_POS, x as i64 as u64, y as i64 as u64, 1]) as u32
}

/// ClipCursor (r1, r2 `clip-*`): NULL ends the clip; a rectangle needs the
/// foreground (ERROR_ACCESS_DENIED otherwise).
#[unsafe(no_mangle)]
pub extern "system" fn ClipCursor(rect: Ptr) -> u32 {
    let rect = nt_types::wide(rect);
    call(op::MOUSE, &[sel::CLIP, rect]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClipCursor(rect: Ptr) -> u32 {
    let rect = nt_types::wide(rect);
    call(op::MOUSE, &[sel::GET_CLIP, rect]) as u32
}
