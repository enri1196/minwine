//! Activation, keyboard focus, capture and the window tree (M9 Task 26,
//! D366, D367). The host keeps the state and makes each change a plan of
//! messages in native run r3's order; they are sent here, each to its
//! window's thread, as Windows' kernel sends them.

use crate::proc::Buf;
use crate::{Record, SendMessageW, call, call_e, ptr};
use nt_types::window::{self as op, focus as f, relation as rel};

const WM_WINDOWPOSCHANGING: u32 = 0x46;
const WM_WINDOWPOSCHANGED: u32 = 0x47;
/// WM_WINDOWPOSCHANGED's flags after a z-order step (run r3
/// act-setforeground-a-trace: SWP_NOSIZE | SWP_NOMOVE | SWP_NOCLIENTSIZE |
/// SWP_NOCLIENTMOVE).
const ZTOP_CHANGED: u32 = 0x1803;

/// Send plan `id`'s steps. An activation or focus change leaves the last
/// error 0 (run r3: act-setfocus-b, act-show-a, act-minimize-active);
/// a capture change leaves it (cap-set-a-again).
pub(crate) fn run_plan(id: u64) {
    if id != 0 {
        ptr::set_last_error(0);
        send_steps(id);
    }
}

pub(crate) fn send_steps(id: u64) {
    loop {
        let mut r: Record = [0; 8];
        let mut wpos = [0u64; 5];
        let (more, _) = call_e(op::FOCUS, &[f::NEXT, id, ptr::addr_of(&mut r), ptr::addr_of(&mut wpos)]);
        if more == 0 {
            return;
        }
        match r[0] {
            f::STEP_SEND => {
                SendMessageW(r[1], r[2] as u32, r[3], r[4]);
            }
            f::STEP_ZTOP => {
                let hwnd = r[1];
                let at = ptr::addr_of(&mut wpos);
                SendMessageW(hwnd, WM_WINDOWPOSCHANGING, 0, at);
                if call_e(op::FOCUS, &[f::ZORDER, hwnd, r[5]]).0 != 0 {
                    ptr::write_u32(at + 32, ZTOP_CHANGED);
                    SendMessageW(hwnd, WM_WINDOWPOSCHANGED, 0, at);
                }
            }
            _ => return,
        }
    }
}

/// A selector that answers a value and makes a plan through `plan*`.
fn change(selector: u64, hwnd: u64) -> u64 {
    let mut plan = 0u64;
    let (v, e) = call_e(op::FOCUS, &[selector, hwnd, ptr::addr_of(&mut plan)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    run_plan(plan);
    v
}

/// DefWindowProc's WM_CANCELMODE: the window's capture is released.
pub(crate) fn cancel_mode(hwnd: u64) {
    let mut plan = 0u64;
    call_e(op::FOCUS, &[f::CANCEL_MODE, hwnd, ptr::addr_of(&mut plan)]);
    send_steps(plan);
}

/// A selector whose value is a plan id.
pub(crate) fn plan_of(selector: u64, hwnd: u64, a: u64) {
    let (plan, _) = call_e(op::FOCUS, &[selector, hwnd, a]);
    run_plan(plan);
}

#[unsafe(no_mangle)]
pub extern "system" fn GetActiveWindow() -> u64 {
    call(op::FOCUS, &[f::GET_ACTIVE])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFocus() -> u64 {
    call(op::FOCUS, &[f::GET_FOCUS])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetCapture() -> u64 {
    call(op::FOCUS, &[f::GET_CAPTURE])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetForegroundWindow() -> u64 {
    call(op::FOCUS, &[f::GET_FOREGROUND])
}

/// SetActiveWindow: the previous active window (D367).
#[unsafe(no_mangle)]
pub extern "system" fn SetActiveWindow(hwnd: u64) -> u64 {
    change(f::SET_ACTIVE, hwnd)
}

/// SetFocus: the previous focus window (D367).
#[unsafe(no_mangle)]
pub extern "system" fn SetFocus(hwnd: u64) -> u64 {
    change(f::SET_FOCUS, hwnd)
}

/// SetCapture: the previous capture window (D367).
#[unsafe(no_mangle)]
pub extern "system" fn SetCapture(hwnd: u64) -> u64 {
    let mut plan = 0u64;
    let (v, e) = call_e(op::FOCUS, &[f::SET_CAPTURE, hwnd, ptr::addr_of(&mut plan)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    send_steps(plan);
    v
}

/// ReleaseCapture: TRUE, with or without a capture (run r3 cap-release*).
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseCapture() -> u32 {
    let mut plan = 0u64;
    let (v, e) = call_e(op::FOCUS, &[f::RELEASE_CAPTURE, ptr::addr_of(&mut plan)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    send_steps(plan);
    v as u32
}

/// SetForegroundWindow (D367): FALSE, the window asking for attention,
/// while another client holds the native focus.
#[unsafe(no_mangle)]
pub extern "system" fn SetForegroundWindow(hwnd: u64) -> u32 {
    foreground(hwnd, false)
}

pub(crate) fn foreground(hwnd: u64, forced: bool) -> u32 {
    let mut plan = 0u64;
    let (v, e) = call_e(op::FOCUS, &[f::SET_FOREGROUND, hwnd, ptr::addr_of(&mut plan), u64::from(forced)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    run_plan(plan);
    v as u32
}

/// The user focused `hwnd` natively (D367): its last active popup when it
/// is disabled (a modal dialog in front of its owner), else itself.
pub(crate) fn native_foreground(hwnd: u64) -> u64 {
    let target = if crate::state::IsWindowEnabled(hwnd) == 0 { GetLastActivePopup(hwnd) } else { hwnd };
    u64::from(foreground(if target != 0 { target } else { hwnd }, true))
}

/// AllowSetForegroundWindow and LockSetForegroundWindow keep their
/// in-process meaning only (D367): there is no other process to allow.
#[unsafe(no_mangle)]
pub extern "system" fn AllowSetForegroundWindow(_pid: u32) -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn LockSetForegroundWindow(_code: u32) -> u32 {
    1
}

/// BringWindowToTop: SetWindowPos(HWND_TOP) with activation (run r3
/// act-bringtotop-b-trace).
#[unsafe(no_mangle)]
pub extern "system" fn BringWindowToTop(hwnd: u64) -> u32 {
    crate::geometry::set_window_pos(hwnd, 0, 0, 0, 0, 0, 0x3, 0)
}

/// AttachThreadInput (D367).
#[unsafe(no_mangle)]
pub extern "system" fn AttachThreadInput(from: u32, to: u32, attach: u32) -> u32 {
    call(op::FOCUS, &[f::ATTACH, u64::from(from), u64::from(to), u64::from(attach != 0)]) as u32
}

// ------------------------------------------------------------ the window tree

fn relation(hwnd: u64, selector: u64, a: u64, b: u64, c: u64) -> u64 {
    call(op::RELATION, &[hwnd, selector, a, b, c])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindow(hwnd: u64, cmd: u32) -> u64 {
    relation(hwnd, rel::GET_WINDOW, u64::from(cmd), 0, 0)
}

/// GetTopWindow: the first child of `hwnd`, or the topmost top-level
/// window for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetTopWindow(hwnd: u64) -> u64 {
    let h = if hwnd == 0 { crate::geometry::GetDesktopWindow() } else { hwnd };
    GetWindow(h, 5)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAncestor(hwnd: u64, flags: u32) -> u64 {
    relation(hwnd, rel::ANCESTOR, u64::from(flags), 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn IsChild(parent: u64, hwnd: u64) -> u32 {
    relation(parent, rel::IS_CHILD, hwnd, 0, 0) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetLastActivePopup(hwnd: u64) -> u64 {
    relation(hwnd, rel::LAST_POPUP, 0, 0, 0)
}

/// GetDlgCtrlID: a child's id; 0 for a top-level window (no error).
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgCtrlID(hwnd: u64) -> i32 {
    call(op::QUERY, &[hwnd, nt_types::window::query::CONTROL_ID]) as i32
}

/// A snapshot of windows from `selector` (TOP_LEVEL or CHILDREN).
fn snapshot(hwnd: u64, selector: u64, thread: u64) -> Option<(Buf, usize)> {
    let args = |out: u64, cap: u64| {
        if selector == rel::CHILDREN { [hwnd, selector, out, cap, 0] } else { [hwnd, selector, thread, out, cap] }
    };
    let (n, e) = call_e(op::RELATION, &args(0, 0));
    if e != 0 {
        ptr::set_last_error(e);
        return None;
    }
    let b = Buf::new(8 * n.max(1))?;
    let (m, _) = call_e(op::RELATION, &args(b.0, n));
    Some((b, (m.min(n)) as usize))
}

/// Call `proc(hwnd, lparam)` for each window of the snapshot that still
/// exists; false when it answered FALSE.
fn each(list: &(Buf, usize), proc: u64, lparam: u64, mut also: impl FnMut(u64) -> bool) -> bool {
    for i in 0..list.1 {
        let h = ptr::read_u64(list.0.0 + 8 * i as u64);
        if crate::state::IsWindow(h) == 0 {
            continue;
        }
        if ptr::call4(proc, h, lparam, 0, 0) as u32 == 0 {
            return false;
        }
        if !also(h) {
            return false;
        }
    }
    true
}

/// EnumWindows: the process's top-level windows in z-order (D366; other
/// clients' windows are not windows here, D334).
#[unsafe(no_mangle)]
pub extern "system" fn EnumWindows(proc: u64, lparam: u64) -> u32 {
    let Some(list) = snapshot(0, rel::TOP_LEVEL, 0) else { return 0 };
    u32::from(each(&list, proc, lparam, |_| true))
}

/// EnumThreadWindows: the thread's top-level windows; a thread id that is
/// no thread calls nothing, answers TRUE and sets ERROR_INVALID_PARAMETER
/// (run r3 own-enumthread-garbage).
#[unsafe(no_mangle)]
pub extern "system" fn EnumThreadWindows(thread: u32, proc: u64, lparam: u64) -> u32 {
    let Some(list) = snapshot(0, rel::TOP_LEVEL, u64::from(thread)) else { return 1 };
    u32::from(each(&list, proc, lparam, |_| true))
}

fn enum_children(parent: u64, proc: u64, lparam: u64, seen: &mut bool) -> bool {
    let Some(list) = snapshot(parent, rel::CHILDREN, 0) else { return true };
    each(&list, proc, lparam, |h| {
        *seen = true;
        enum_children(h, proc, lparam, seen)
    })
}

/// EnumChildWindows: depth first in z-order (run r3 own-enumchild-a-order);
/// FALSE with no error when there are no children (own-enumchild-c2).
#[unsafe(no_mangle)]
pub extern "system" fn EnumChildWindows(parent: u64, proc: u64, lparam: u64) -> u32 {
    let parent = if parent == 0 { crate::geometry::GetDesktopWindow() } else { parent };
    let mut seen = false;
    let done = enum_children(parent, proc, lparam, &mut seen);
    u32::from(seen && done)
}

/// WindowFromPoint (POINT by value: x low, y high).
#[unsafe(no_mangle)]
pub extern "system" fn WindowFromPoint(pt: u64) -> u64 {
    relation(0, rel::FROM_POINT, pt as u32 as i32 as i64 as u64, (pt >> 32) as u32 as i32 as i64 as u64, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ChildWindowFromPointEx(hwnd: u64, pt: u64, flags: u32) -> u64 {
    relation(
        hwnd,
        rel::CHILD_FROM_POINT,
        pt as u32 as i32 as i64 as u64,
        (pt >> 32) as u32 as i32 as i64 as u64,
        u64::from(flags),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn ChildWindowFromPoint(hwnd: u64, pt: u64) -> u64 {
    ChildWindowFromPointEx(hwnd, pt, 0)
}
