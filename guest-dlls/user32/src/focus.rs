//! Activation, keyboard focus, capture and the window tree (M9 Task 26,
//! D366, D367). The host keeps the state and makes each change a plan of
//! messages in native run r3's order; they are sent here, each to its
//! window's thread, as Windows' kernel sends them.

use crate::old::imports::HeapBlock;
use crate::old::keyboard::{SC_RESTORE, WM_SYSCOMMAND};
use crate::old::ptr::{GuestFn, GuestPtr, GuestSlice};
use crate::old::{SendMessageW, call, call_e, ptr};
use guest_common::field;
use guest_common::hwnd::Hwnd;
use nt_types::abi::{CbtActivateStruct, FlashWInfo, Point, Rect, WindowInfo, WindowPos};
use nt_types::window::{self as op, FocusStep, focus as f, relation as rel};
use nt_types::{Ptr, SPtr, winevent as we};

const WM_WINDOWPOSCHANGING: u32 = 0x46;
const WM_WINDOWPOSCHANGED: u32 = 0x47;
/// WM_WINDOWPOSCHANGED's flags after a z-order step (run r3
/// act-setforeground-a-trace: SWP_NOSIZE | SWP_NOMOVE | SWP_NOCLIENTSIZE |
/// SWP_NOCLIENTMOVE).
const ZTOP_CHANGED: u32 = 0x1803;

/// `WNDENUMPROC`: two arguments. In 32-bit code the procedure pops exactly
/// its own (stdcall).
type WndEnumProc = extern "system" fn(Hwnd, SPtr) -> i32;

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
        let mut r = FocusStep::default();
        let mut wpos = WindowPos::default();
        let wpos = GuestPtr::of(&mut wpos);
        let (more, _) = call_e(op::FOCUS, &[f::NEXT, id, ptr::addr_of(&mut r), wpos.addr()]);
        if more == 0 {
            return;
        }
        match r.kind {
            f::STEP_SEND => {
                SendMessageW(
                    nt_types::narrow(r.hwnd),
                    r.message as u32,
                    nt_types::narrow(r.wparam),
                    nt_types::narrow(r.lparam),
                );
                crate::old::winevents::focus_sent(r.hwnd, r.message as u32, r.wparam);
            }
            f::STEP_ZTOP => {
                let hwnd = r.hwnd;
                SendMessageW(nt_types::narrow(hwnd), WM_WINDOWPOSCHANGING, 0, nt_types::narrow(wpos.addr()));
                if call_e(op::FOCUS, &[f::ZORDER, hwnd, r.nested]).0 != 0 {
                    field!(wpos, WindowPos.flags).write(ZTOP_CHANGED);
                    SendMessageW(nt_types::narrow(hwnd), WM_WINDOWPOSCHANGED, 0, nt_types::narrow(wpos.addr()));
                    crate::old::winevents::moved(hwnd, ZTOP_CHANGED);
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

/// WH_CBT's HCBT_ACTIVATE before window `hwnd` of this process becomes
/// the active window (M9 Task 46, D442): CBTACTIVATESTRUCT names the
/// active window and whether a click activates. True for a veto. Called
/// where the program or the user asks for an activation (SetActiveWindow,
/// SetForegroundWindow, a click, the compositor's focus); the activations
/// a plan makes inside other calls are not told.
fn activation_vetoed(hwnd: u64, mouse: bool) -> bool {
    if !crate::old::hooks::installed(crate::old::hooks::WH_CBT)
        || crate::old::state::IsWindow(nt_types::narrow(hwnd)) == 0
    {
        return false;
    }
    let active = GetActiveWindow();
    if hwnd == active {
        return false;
    }
    let mut s = CbtActivateStruct {
        mouse: u32::from(mouse),
        hwnd_active: nt_types::narrow(active),
        ..CbtActivateStruct::default()
    };
    crate::old::hooks::cbt(crate::old::hooks::HCBT_ACTIVATE, hwnd, ptr::addr_of(&mut s))
}

/// SetActiveWindow: the previous active window (D367); 0 when a WH_CBT
/// hook vetoes it (D442).
#[unsafe(no_mangle)]
pub extern "system" fn SetActiveWindow(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    if activation_vetoed(hwnd, false) {
        return 0;
    }
    change(f::SET_ACTIVE, hwnd)
}

/// SetFocus: the previous focus window (D367); 0 when a WH_CBT hook
/// vetoes the change with HCBT_SETFOCUS (D442).
#[unsafe(no_mangle)]
pub extern "system" fn SetFocus(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    if crate::old::hooks::installed(crate::old::hooks::WH_CBT)
        && (hwnd == 0 || crate::old::state::IsWindow(nt_types::narrow(hwnd)) != 0)
    {
        let old = GetFocus();
        if hwnd != old && crate::old::hooks::cbt(crate::old::hooks::HCBT_SETFOCUS, hwnd, old) {
            return 0;
        }
    }
    change(f::SET_FOCUS, hwnd)
}

/// SetCapture: the previous capture window (D367).
#[unsafe(no_mangle)]
pub extern "system" fn SetCapture(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let mut plan = 0u64;
    let (v, e) = call_e(op::FOCUS, &[f::SET_CAPTURE, hwnd, ptr::addr_of(&mut plan)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    send_steps(plan);
    if hwnd != 0 && hwnd != v {
        crate::old::winevents::raise(we::event::CAPTURE_START, hwnd, we::objid::WINDOW);
    }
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
pub extern "system" fn SetForegroundWindow(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    foreground(hwnd, false)
}

pub(crate) fn foreground(hwnd: u64, forced: bool) -> u32 {
    if activation_vetoed(hwnd, false) {
        return 0;
    }
    let mut plan = 0u64;
    let (v, e) = call_e(op::FOCUS, &[f::SET_FOREGROUND, hwnd, ptr::addr_of(&mut plan), u64::from(forced)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    run_plan(plan);
    v as u32
}

/// A click activates top-level window `hwnd` (M9 Task 28, D430): as the
/// foreground, with WM_ACTIVATE's WA_CLICKACTIVE (r3 `B.act:2,A`).
pub(crate) fn click_activate(hwnd: u64) {
    if activation_vetoed(hwnd, true) {
        return;
    }
    let mut plan = 0u64;
    let (_, e) = call_e(op::FOCUS, &[f::SET_FOREGROUND, hwnd, ptr::addr_of(&mut plan), 2]);
    if e == 0 {
        run_plan(plan);
    }
}

/// The user focused `hwnd` natively (D367): its last active popup when it
/// is disabled (a modal dialog in front of its owner), else itself.
pub(crate) fn native_foreground(hwnd: u64) -> u64 {
    let target = if crate::old::state::IsWindowEnabled(nt_types::narrow(hwnd)) == 0 {
        GetLastActivePopup(nt_types::narrow(hwnd))
    } else {
        hwnd
    };
    let target = if target != 0 { target } else { hwnd };
    // The user came back to a window the program had minimized: Wayland has
    // no other sign of a restore, and Windows' taskbar sends this command
    // (D1206).
    if crate::old::geometry::IsIconic(nt_types::narrow(target)) != 0 {
        SendMessageW(nt_types::narrow(target), WM_SYSCOMMAND, nt_types::narrow(SC_RESTORE), 0);
    }
    u64::from(foreground(target, true))
}

/// AllowSetForegroundWindow and LockSetForegroundWindow keep their
/// in-process meaning only (D367): there is no other process to allow. A
/// process id that names no process is ERROR_INVALID_PARAMETER (run r3
/// desk-allowfg-garbage 0 87, D401).
#[unsafe(no_mangle)]
pub extern "system" fn AllowSetForegroundWindow(pid: u32) -> u32 {
    const ASFW_ANY: u32 = u32::MAX;
    if pid != ASFW_ANY && pid != crate::old::imports::GetCurrentProcessId() {
        let e = ptr::last_error();
        // PROCESS_QUERY_LIMITED_INFORMATION.
        let h = crate::old::imports::OpenProcess(0x1000, 0, pid);
        if h == 0 {
            ptr::set_last_error(87);
            return 0;
        }
        crate::old::imports::CloseHandle(h);
        ptr::set_last_error(e);
    }
    1
}

/// `BOOL FlashWindowEx(PFLASHWINFO)` (D401): cbSize 32 and a window, else
/// FALSE with ERROR_INVALID_PARAMETER (run r3 desk-flash-bad-size,
/// desk-flash-garbage 0 87). The caption's WM_NCACTIVATE with the window's
/// own state (desk-flash-trace B.ncact:0), the compositor's attention for
/// FLASHW_CAPTION or FLASHW_TRAY; the value is 0 when the window was
/// flashing, else 0x8000 (desk-flash 32768, desk-flash-stop 0).
#[unsafe(no_mangle)]
pub extern "system" fn FlashWindowEx(info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    const WM_NCACTIVATE: u32 = 0x86;
    let info = GuestPtr::<FlashWInfo>::new(info);
    if info.is_null() || field!(info, FlashWInfo.cb_size).read() != size_of::<FlashWInfo>() as u32 {
        ptr::set_last_error(87);
        return 0;
    }
    let (hwnd, flags) = (field!(info, FlashWInfo.hwnd).read(), field!(info, FlashWInfo.flags).read());
    if crate::old::state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    if flags & 1 != 0 {
        let active = GetActiveWindow() == GetAncestor(hwnd, 2);
        SendMessageW(hwnd, WM_NCACTIVATE, nt_types::narrow(u64::from(active)), 0);
    }
    if flags & 3 != 0 {
        crate::old::winevents::window(0, nt_types::wide_s(hwnd), we::shell::FLASH);
    }
    let (v, e) = call_e(op::FOCUS, &[f::FLASH, nt_types::wide_s(hwnd), u64::from(flags)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    v as u32
}

/// `BOOL LockWindowUpdate(HWND)` (D401): one window at a time; its DCs
/// draw nothing until it is unlocked, and what was drawn is repainted
/// then. Locking while locked and unlocking nothing are
/// ERROR_INVALID_PARAMETER, a bad window ERROR_INVALID_WINDOW_HANDLE (run
/// r3 desk-lock-*).
#[unsafe(no_mangle)]
pub extern "system" fn LockWindowUpdate(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::FOCUS, &[f::LOCK_UPDATE, hwnd]) as u32
}

/// `HWND WindowFromDC(HDC)` (D401): a window DC's window, the screen DC's
/// desktop window, else NULL with no error (run r3 desk-windowfromdc-*).
#[unsafe(no_mangle)]
pub extern "system" fn WindowFromDC(hdc: SPtr) -> u64 {
    let hdc = nt_types::wide_s(hdc);
    call_e(op::RELATION, &[0, rel::FROM_DC, hdc]).0
}

/// `BOOL GetWindowInfo(HWND, PWINDOWINFO)` (D401): the window and client
/// rectangles on the screen, the styles, WS_ACTIVECAPTION when active,
/// the border sizes, the class atom and the creator version. A cbSize
/// that is not 60 still fills it, with ERROR_INVALID_PARAMETER (run r3
/// desk-windowinfo-bad-size 1 87); a bad window is
/// ERROR_INVALID_WINDOW_HANDLE.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowInfo(hwnd: SPtr, info: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let info = nt_types::wide(info);
    if crate::old::state::IsWindow(nt_types::narrow(hwnd)) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    if info == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    // Every field but cbSize, one by one (D688 rule 10).
    let info = GuestPtr::<WindowInfo>::new(info);
    let bad_size = field!(info, WindowInfo.cb_size).read() != 60;
    let mut wr = Rect::default();
    crate::old::geometry::GetWindowRect(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut wr)));
    let mut cr = Rect::default();
    crate::old::GetClientRect(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut cr)));
    let mut origin = Point::default();
    crate::old::geometry::ClientToScreen(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut origin)));
    let client = Rect { left: origin.x, top: origin.y, right: origin.x + cr.right, bottom: origin.y + cr.bottom };
    field!(info, WindowInfo.window).write(wr);
    field!(info, WindowInfo.client).write(client);
    let style = crate::old::GetWindowLongW(nt_types::narrow(hwnd), -16);
    let ex = crate::old::GetWindowLongW(nt_types::narrow(hwnd), -20);
    field!(info, WindowInfo.style).write(style);
    field!(info, WindowInfo.ex_style).write(ex);
    // WS_ACTIVECAPTION (run r3 desk-windowinfo-b-status 0x0 for an
    // inactive window).
    field!(info, WindowInfo.window_status).write(u32::from(GetActiveWindow() == hwnd));
    field!(info, WindowInfo.cx_window_borders).write((client.left - wr.left).max(0) as u32);
    field!(info, WindowInfo.cy_window_borders).write((wr.bottom - client.bottom).max(0) as u32);
    let atom = crate::old::GetClassLongPtrW(hwnd, -32) as u16;
    field!(info, WindowInfo.atom_window_type).write(atom);
    field!(info, WindowInfo.creator_version).write(0x0400);
    if bad_size {
        ptr::set_last_error(87);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn LockSetForegroundWindow(_code: u32) -> u32 {
    1
}

/// BringWindowToTop: SetWindowPos(HWND_TOP) with activation (run r3
/// act-bringtotop-b-trace).
#[unsafe(no_mangle)]
pub extern "system" fn BringWindowToTop(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    crate::old::geometry::set_window_pos(hwnd, 0, 0, 0, 0, 0, 0x3, 0)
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
pub extern "system" fn GetWindow(hwnd: SPtr, cmd: u32) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    relation(hwnd, rel::GET_WINDOW, u64::from(cmd), 0, 0)
}

/// GetTopWindow: the first child of `hwnd`, or the topmost top-level
/// window for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetTopWindow(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let h = if hwnd == 0 { crate::old::geometry::GetDesktopWindow() } else { hwnd };
    GetWindow(nt_types::narrow(h), 5)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAncestor(hwnd: SPtr, flags: u32) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    relation(hwnd, rel::ANCESTOR, u64::from(flags), 0, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn IsChild(parent: SPtr, hwnd: SPtr) -> u32 {
    let parent = nt_types::wide_s(parent);
    let hwnd = nt_types::wide_s(hwnd);
    relation(parent, rel::IS_CHILD, hwnd, 0, 0) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetLastActivePopup(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    relation(hwnd, rel::LAST_POPUP, 0, 0, 0)
}

/// GetDlgCtrlID: a child's id; 0 for a top-level window (no error).
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgCtrlID(hwnd: SPtr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::QUERY, &[hwnd, nt_types::window::query::CONTROL_ID]) as i32
}

/// A snapshot of windows from `selector` (TOP_LEVEL or CHILDREN): the
/// block the host wrote them into and its handles (D694).
pub(crate) fn snapshot(hwnd: u64, selector: u64, thread: u64) -> Option<(HeapBlock, GuestSlice<u64>)> {
    let args = |out: u64, cap: u64| {
        if selector == rel::CHILDREN { [hwnd, selector, out, cap, 0] } else { [hwnd, selector, thread, out, cap] }
    };
    let (n, e) = call_e(op::RELATION, &args(0, 0));
    if e != 0 {
        ptr::set_last_error(e);
        return None;
    }
    let b = crate::old::proc::buf(8 * n.max(1))?;
    let (m, _) = call_e(op::RELATION, &args(b.addr(), n));
    let list = GuestSlice::new(GuestPtr::new(b.addr()), m.min(n) as usize);
    Some((b, list))
}

/// The top-level windows of all processes of the prefix in z-order.
pub(crate) fn top_level() -> Option<(HeapBlock, GuestSlice<u64>)> {
    snapshot(0, rel::TOP_LEVEL, 0)
}

/// Call `proc(hwnd, lparam)` for each window of the snapshot that still
/// exists; false when it answered FALSE.
fn each(
    list: &(HeapBlock, GuestSlice<u64>),
    proc: GuestFn<WndEnumProc>,
    lparam: SPtr,
    mut also: impl FnMut(Hwnd) -> bool,
) -> bool {
    for h in list.1.iter() {
        let h = Hwnd::from_wide(h);
        if crate::old::state::IsWindow(h.raw()) == 0 {
            continue;
        }
        if proc.call((h, lparam)) == 0 {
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
pub extern "system" fn EnumWindows(proc: Ptr, lparam: SPtr) -> u32 {
    let proc = GuestFn::new(nt_types::wide(proc));
    let Some(list) = snapshot(0, rel::TOP_LEVEL, 0) else { return 0 };
    u32::from(each(&list, proc, lparam, |_| true))
}

/// EnumThreadWindows: the thread's top-level windows; a thread id that is
/// no thread calls nothing, answers TRUE and sets ERROR_INVALID_PARAMETER
/// (run r3 own-enumthread-garbage).
#[unsafe(no_mangle)]
pub extern "system" fn EnumThreadWindows(thread: u32, proc: Ptr, lparam: SPtr) -> u32 {
    let proc = GuestFn::new(nt_types::wide(proc));
    let Some(list) = snapshot(0, rel::TOP_LEVEL, u64::from(thread)) else { return 1 };
    u32::from(each(&list, proc, lparam, |_| true))
}

/// `BOOL ShowOwnedPopups(HWND, BOOL show)` (D1139): hides the visible
/// windows `hwnd` owns, or shows again those that it or a minimize hid
/// (D366).
#[unsafe(no_mangle)]
pub extern "system" fn ShowOwnedPopups(hwnd: SPtr, show: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if crate::old::state::IsWindow(nt_types::narrow(hwnd)) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    if show != 0 {
        crate::old::geometry::owned_show(hwnd)
    } else {
        crate::old::geometry::owned_hide(hwnd)
    }
    1
}

/// `f(child)` for each child of `parent` in z-order that is this thread's
/// and still exists when its turn comes.
pub(crate) fn own_children(parent: u64, mut f: impl FnMut(u64)) {
    if call_e(op::RELATION, &[parent, rel::CHILDREN, 0, 0, 0]).0 == 0 {
        return;
    }
    let me = crate::old::imports::GetCurrentThreadId();
    let Some((_block, list)) = snapshot(parent, rel::CHILDREN, 0) else { return };
    for h in list.iter() {
        // The thread is 0 once the window is gone.
        if call_e(op::QUERY, &[h, nt_types::window::query::THREAD]).0 as u32 == me {
            f(h);
        }
    }
}

fn enum_children(parent: Hwnd, proc: GuestFn<WndEnumProc>, lparam: SPtr, seen: &mut bool) -> bool {
    let Some(list) = snapshot(parent.wide(), rel::CHILDREN, 0) else { return true };
    each(&list, proc, lparam, |h| {
        *seen = true;
        enum_children(h, proc, lparam, seen)
    })
}

/// EnumChildWindows: depth first in z-order (run r3 own-enumchild-a-order);
/// FALSE with no error when there are no children (own-enumchild-c2).
#[unsafe(no_mangle)]
pub extern "system" fn EnumChildWindows(parent: SPtr, proc: Ptr, lparam: SPtr) -> u32 {
    let proc = GuestFn::new(nt_types::wide(proc));
    let parent =
        if parent == 0 { Hwnd::from_wide(crate::old::geometry::GetDesktopWindow()) } else { Hwnd::new(parent) };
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
pub extern "system" fn ChildWindowFromPointEx(hwnd: SPtr, pt: u64, flags: u32) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    relation(
        hwnd,
        rel::CHILD_FROM_POINT,
        pt as u32 as i32 as i64 as u64,
        (pt >> 32) as u32 as i32 as i64 as u64,
        u64::from(flags),
    )
}

/// ChildWindowFromPointEx for the mouse hit test (D443): window regions
/// and layered transparency let the point through.
pub(crate) fn child_hit(hwnd: u64, pt: u64, flags: u32) -> u64 {
    relation(
        hwnd,
        rel::CHILD_FROM_POINT,
        pt as u32 as i32 as i64 as u64,
        (pt >> 32) as u32 as i32 as i64 as u64,
        u64::from(flags) | nt_types::window::CWP_HITTEST,
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn ChildWindowFromPoint(hwnd: SPtr, pt: u64) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    ChildWindowFromPointEx(nt_types::narrow(hwnd), pt, 0)
}

/// ChangeWindowMessageFilter (D543): TRUE, and nothing changes. Every
/// process of a prefix runs at one integrity level, so no message between
/// them is ever filtered (as ChangeWindowMessageFilterEx's per-window list
/// filters none, D443). MSGFLT_ADD is 1 and MSGFLT_REMOVE 2.
#[unsafe(no_mangle)]
pub extern "system" fn ChangeWindowMessageFilter(_message: u32, flag: u32) -> u32 {
    if flag != 1 && flag != 2 {
        ptr::set_last_error(87);
        return 0;
    }
    1
}

/// `BOOL FlashWindow(HWND, BOOL invert)`: the caption goes to the other state,
/// told by WM_NCACTIVATE, or back to the window's own with `invert` FALSE;
/// nonzero when it was drawn as active before the call (Learn). A change of the
/// activation since draws the caption anew, so that it starts from the window's
/// state again (inferred). The compositor is asked for attention, as the
/// taskbar's button flashes.
#[unsafe(no_mangle)]
pub extern "system" fn FlashWindow(hwnd: SPtr, invert: u32) -> u32 {
    const WM_NCACTIVATE: u32 = 0x86;
    const FLASHW_TRAY: u64 = 2;
    if crate::old::state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(1400);
        return 0;
    }
    let h = nt_types::wide_s(hwnd);
    let active = GetActiveWindow() == GetAncestor(hwnd, 2);
    let now = u32::from(active) << 1;
    // Another process keeps its windows' notes: 0 for them.
    let (kept, _) = crate::old::query::note(h, op::note::FLASHED, 0, 0);
    let flashed = kept & 1 != 0 && kept & 2 == now;
    let flash = invert != 0 && !flashed;
    crate::old::query::note(h, op::note::FLASHED, 3, now | u32::from(flash));
    if invert != 0 || flashed {
        SendMessageW(hwnd, WM_NCACTIVATE, nt_types::narrow(u64::from(active != flash)), 0);
    }
    call_e(op::FOCUS, &[f::FLASH, h, if invert != 0 { FLASHW_TRAY } else { 0 }]);
    u32::from(active != flashed)
}
