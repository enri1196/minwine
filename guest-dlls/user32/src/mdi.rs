//! DefMDIChildProc (D1201): what Learn's table gives an MDI child window
//! beyond DefWindowProc. It speaks to the MDI client, the child's parent,
//! and the frame, the client's parent, with the documented WM_MDI*
//! messages. minwine has no MDICLIENT class: creating one fails as for any
//! class that does not exist, and a program's own client gets the messages.

use crate::ptr::GuestPtr;
use crate::state::GetParent;
use crate::{SendMessageW, default_proc, geometry, style_of};
use guest_common::field;
use nt_types::abi::{MinMaxInfo, Point, Rect};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const WM_SETFOCUS: u32 = 0x07;
const WM_CHILDACTIVATE: u32 = 0x22;
const WM_GETMINMAXINFO: u32 = 0x24;
const WM_SYSCOMMAND: u32 = 0x112;
const WM_MENUCHAR: u32 = 0x120;
const WM_MDIACTIVATE: u32 = 0x222;
const WM_MDINEXT: u32 = 0x224;
const WM_MDIGETACTIVE: u32 = 0x229;
const SC_NEXTWINDOW: u64 = 0xF040;
const SC_PREVWINDOW: u64 = 0xF050;

fn send(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> u64 {
    SendMessageW(narrow(hwnd), message, narrow(wparam), narrow(lparam))
}

/// The client makes `child` its active window when it is not.
fn activate(client: u64, child: u64) {
    if client != 0 && send(client, WM_MDIGETACTIVE, 0, 0) != child {
        send(client, WM_MDIACTIVATE, child, 0);
    }
}

/// A maximized child's place: its client area fills the MDI client's
/// (Learn, "Child Window Size and Arrangement").
fn maximized(client: u64, child: u64, info: u64) {
    let mut r = Rect::default();
    let at = GuestPtr::of(&mut r);
    if client == 0 || info == 0 || crate::GetClientRect(narrow(client), at.arg()) == 0 {
        return;
    }
    geometry::AdjustWindowRectEx(at.arg(), style_of(child, -16), 0, style_of(child, -20));
    let r = at.read();
    let info = GuestPtr::<MinMaxInfo>::new(info);
    field!(info, MinMaxInfo.max_position).write(Point { x: r.left, y: r.top });
    field!(info, MinMaxInfo.max_size).write(Point { x: r.right - r.left, y: r.bottom - r.top });
}

fn child_proc(hwnd: u64, message: u32, wparam: u64, lparam: u64, ansi: bool) -> u64 {
    let client = GetParent(narrow(hwnd));
    match message {
        WM_SETFOCUS | WM_CHILDACTIVATE => {
            activate(client, hwnd);
            default_proc(hwnd, message, wparam, lparam, ansi)
        }
        WM_GETMINMAXINFO => {
            let r = default_proc(hwnd, message, wparam, lparam, ansi);
            maximized(client, hwnd, lparam);
            r
        }
        WM_MENUCHAR if client != 0 => match GetParent(narrow(client)) {
            0 => default_proc(hwnd, message, wparam, lparam, ansi),
            frame => send(frame, message, wparam, lparam),
        },
        // WM_MDINEXT: the next child for lParam 0, else the previous one.
        WM_SYSCOMMAND if client != 0 && matches!(wparam & 0xFFF0, SC_NEXTWINDOW | SC_PREVWINDOW) => {
            send(client, WM_MDINEXT, hwnd, u64::from(wparam & 0xFFF0 == SC_PREVWINDOW));
            0
        }
        // WM_MOVE, WM_SIZE and the other commands: the client's scroll bars
        // are its own to keep.
        _ => default_proc(hwnd, message, wparam, lparam, ansi),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DefMDIChildProcW(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    child_proc(wide_s(hwnd), message, wide(wparam), wide_s(lparam), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DefMDIChildProcA(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    child_proc(wide_s(hwnd), message, wide(wparam), wide_s(lparam), true)
}
