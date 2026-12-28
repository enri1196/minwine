//! DPI awareness, system metrics, monitors, display settings and window
//! geometry (M9 Task 25, D339 to D343). The rules and state are the
//! host's (`crates/display`, the private window bridge); here are the
//! exports, the guest structures programs pass, and the messages user32
//! sends while a window moves, sizes, shows, minimizes or maximizes, in
//! Windows' order (run r2 of `m9_dpi_probe`).

use crate::old::imports::HeapBlock;
use crate::old::ptr::{GuestPtr, GuestSlice};
use crate::old::rect::Rc;
use crate::old::{call, call_e, notify, proc, ptr};
use guest_common::field;
use nt_types::abi::{MinMaxInfo, Msg, NcCalcSizeParams, Rect, Size, WindowPlacement, WindowPos};
use nt_types::window::{
    self as op, DpiChange, FrameSides, MonitorEntry, MoveSize, ShowPlan, ShowStep, dpi as sel, pos, private, show,
};
use nt_types::{Ptr, SPtr, winevent as we};

const WM_MOVE: u32 = 0x03;
const WM_SIZE: u32 = 0x05;
const WM_QUERYOPEN: u32 = 0x13;
const WM_SHOWWINDOW: u32 = 0x18;
const WM_GETMINMAXINFO: u32 = 0x24;
const WM_WINDOWPOSCHANGING: u32 = 0x46;
const WM_WINDOWPOSCHANGED: u32 = 0x47;
const WM_NCCALCSIZE: u32 = 0x83;
const WM_DPICHANGED: u32 = 0x2E0;
const WM_GETDPISCALEDSIZE: u32 = 0x2E4;

const SWP_NOSIZE: u32 = 0x1;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOACTIVATE: u32 = 0x10;
const SWP_HIDEWINDOW: u32 = 0x80;
const SWP_STATECHANGED: u32 = 0x8000;
const WM_CHILDACTIVATE: u32 = 0x22;

/// Internal ShowWindow commands the host knows (`geometry.rs` there).
const SW_CREATE_MAXIMIZE: u32 = 0x101;
const SW_CREATE_MINIMIZE: u32 = 0x102;

// ------------------------------------------------------------ DPI awareness

fn dpi(selector: u64, a: u64, b: u64) -> (u64, u32) {
    call_e(op::DPI, &[selector, a, b])
}

/// `BOOL LogicalToPhysicalPointForPerMonitorDPI(HWND hWnd, LPPOINT
/// lpPoint)` (D798): the point from the window's DPI view to physical
/// coordinates (Learn: the window's transform). A bad window is FALSE with
/// `ERROR_INVALID_WINDOW_HANDLE`; a point outside the window converts all
/// the same (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LogicalToPhysicalPointForPerMonitorDPI(hwnd: SPtr, pt: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let pt = nt_types::wide(pt);
    call(op::DPI, &[sel::LOGICAL_TO_PHYSICAL, hwnd, pt]) as u32
}

/// `BOOL PhysicalToLogicalPointForPerMonitorDPI(HWND hWnd, LPPOINT
/// lpPoint)` (D798): the reverse.
#[unsafe(no_mangle)]
pub extern "system" fn PhysicalToLogicalPointForPerMonitorDPI(hwnd: SPtr, pt: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let pt = nt_types::wide(pt);
    call(op::DPI, &[sel::PHYSICAL_TO_LOGICAL, hwnd, pt]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDPIAware() -> u32 {
    dpi(sel::SET_AWARE, 0, 0).0 as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn IsProcessDPIAware() -> u32 {
    u32::from(dpi(sel::PROCESS, 0, 0).0 != 0)
}

/// `BOOL SetProcessDpiAwarenessContext(ctx)` (run r1): ERROR_INVALID_PARAMETER
/// for an invalid context, ERROR_ACCESS_DENIED once the awareness is set.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDpiAwarenessContext(ctx: SPtr) -> u32 {
    let ctx = nt_types::wide_s(ctx);
    call(op::DPI, &[sel::SET_PROCESS, ctx]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetThreadDpiAwarenessContext() -> u64 {
    dpi(sel::THREAD, 0, 0).0
}

/// The old context, or NULL with ERROR_INVALID_PARAMETER (run r1, set-thread-bad).
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadDpiAwarenessContext(ctx: SPtr) -> u64 {
    let ctx = nt_types::wide_s(ctx);
    call(op::DPI, &[sel::SET_THREAD, ctx])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowDpiAwarenessContext(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::DPI, &[sel::WINDOW, hwnd])
}

/// -1 with ERROR_INVALID_PARAMETER for an invalid context (run r1).
#[unsafe(no_mangle)]
pub extern "system" fn GetAwarenessFromDpiAwarenessContext(ctx: SPtr) -> i32 {
    let ctx = nt_types::wide_s(ctx);
    let (v, e) = dpi(sel::AWARENESS, ctx, 0);
    if e != 0 {
        ptr::set_last_error(e);
        return -1;
    }
    v as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDpiFromDpiAwarenessContext(ctx: SPtr) -> u32 {
    let ctx = nt_types::wide_s(ctx);
    call(op::DPI, &[sel::CONTEXT_DPI, ctx]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn IsValidDpiAwarenessContext(ctx: SPtr) -> u32 {
    let ctx = nt_types::wide_s(ctx);
    call(op::DPI, &[sel::VALID, ctx]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn AreDpiAwarenessContextsEqual(a: SPtr, b: SPtr) -> u32 {
    let a = nt_types::wide_s(a);
    let b = nt_types::wide_s(b);
    call(op::DPI, &[sel::EQUAL, a, b]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn EnableNonClientDpiScaling(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::DPI, &[sel::NONCLIENT, hwnd]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDpiForWindow(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::DPI, &[sel::WINDOW_DPI, hwnd]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDpiForSystem() -> u32 {
    dpi(sel::SYSTEM, 0, 0).0 as u32
}

// ------------------------------------------------------------ metrics

#[unsafe(no_mangle)]
pub extern "system" fn GetSystemMetrics(index: i32) -> i32 {
    call(op::METRICS, &[index as i64 as u64, 0, 0]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32 {
    call(op::METRICS, &[index as i64 as u64, u64::from(dpi), 1]) as i32
}

/// The frame's thickness from the host, then the RECT grown here (a NULL
/// RECT faults, run r2).
fn adjust(rect: u64, style: u32, menu: u32, ex: u32, dpi: u32, for_dpi: bool) -> u32 {
    let mut f = FrameSides::default();
    let (_, e) = call_e(
        op::ADJUST,
        &[
            ptr::addr_of(&mut f),
            u64::from(style),
            u64::from(menu != 0),
            u64::from(ex),
            u64::from(dpi),
            u64::from(for_dpi),
        ],
    );
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    let r = Rc::read(rect);
    Rc { l: r.l - f.left as i32, t: r.t - f.top as i32, r: r.r + f.right as i32, b: r.b + f.bottom as i32 }.write(rect);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn AdjustWindowRect(rect: Ptr, style: u32, menu: u32) -> u32 {
    let rect = nt_types::wide(rect);
    adjust(rect, style, menu, 0, 0, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn AdjustWindowRectEx(rect: Ptr, style: u32, menu: u32, ex: u32) -> u32 {
    let rect = nt_types::wide(rect);
    adjust(rect, style, menu, ex, 0, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn AdjustWindowRectExForDpi(rect: Ptr, style: u32, menu: u32, ex: u32, dpi: u32) -> u32 {
    let rect = nt_types::wide(rect);
    adjust(rect, style, menu, ex, dpi, true)
}

fn spi(action: u32, uiparam: u32, pv: u64, winini: u32, dpi: u32, for_dpi: bool, ansi: bool) -> u32 {
    call(
        op::SPI,
        &[
            u64::from(action),
            u64::from(uiparam),
            pv,
            u64::from(winini),
            u64::from(dpi),
            u64::from(for_dpi),
            u64::from(ansi),
        ],
    ) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SystemParametersInfoW(action: u32, uiparam: u32, pv: Ptr, winini: u32) -> u32 {
    let pv = nt_types::wide(pv);
    spi(action, uiparam, pv, winini, 0, false, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn SystemParametersInfoA(action: u32, uiparam: u32, pv: Ptr, winini: u32) -> u32 {
    let pv = nt_types::wide(pv);
    spi(action, uiparam, pv, winini, 0, false, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn SystemParametersInfoForDpi(action: u32, uiparam: u32, pv: Ptr, winini: u32, dpi: u32) -> u32 {
    let pv = nt_types::wide(pv);
    spi(action, uiparam, pv, winini, dpi, true, false)
}

// ------------------------------------------------------------ monitors

/// `BOOL EnumDisplayMonitors(HDC, LPCRECT clip, MONITORENUMPROC, LPARAM)`:
/// each monitor (clipped) to the procedure until it returns FALSE, which
/// makes the function return FALSE (run r2, enum-ret-stop). The procedure
/// is called back from the kernel on Windows (a NULL one ends the process
/// with 0xC000041D, run r1): `Guard::Fatal`.
#[unsafe(no_mangle)]
pub extern "system" fn EnumDisplayMonitors(hdc: SPtr, clip: Ptr, f: Ptr, data: SPtr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let clip = nt_types::wide(clip);
    let f = nt_types::wide(f);
    let data = nt_types::wide_s(data);
    let mut list = [MonitorEntry::default(); 16];
    let (n, e) = call_e(op::MONITORS, &[ptr::addr_of(&mut list), list.len() as u64, clip]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    for entry in &list[..(n as usize).min(list.len())] {
        // The procedure gets its own copy of the RECT.
        let mut rect = entry.rect;
        if proc::call4(proc::Guard::Fatal, f, entry.monitor, hdc, ptr::addr_of(&mut rect), data) == 0 {
            return 0;
        }
    }
    1
}

/// GetMonitorInfoW/A: the size is read here (a NULL pointer faults, run r2).
fn monitor_info(h: u64, info: u64, ansi: bool) -> u32 {
    let cb = ptr::read_u32(info);
    call(op::MONITOR_INFO, &[h, info, u64::from(ansi), u64::from(cb)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMonitorInfoW(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    monitor_info(h, info, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMonitorInfoA(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    monitor_info(h, info, true)
}

/// `HMONITOR MonitorFromPoint(POINT pt, DWORD flags)`: the POINT arrives in
/// one register, x in its low half.
#[unsafe(no_mangle)]
pub extern "system" fn MonitorFromPoint(pt: u64, flags: u32) -> u64 {
    let (x, y) = (pt as u32 as i32, (pt >> 32) as u32 as i32);
    call(op::MONITOR_FROM, &[0, x as i64 as u64, y as i64 as u64, u64::from(flags)])
}

#[unsafe(no_mangle)]
pub extern "system" fn MonitorFromRect(rect: Ptr, flags: u32) -> u64 {
    let rect = nt_types::wide(rect);
    call(op::MONITOR_FROM, &[1, rect, 0, u64::from(flags)])
}

#[unsafe(no_mangle)]
pub extern "system" fn MonitorFromWindow(hwnd: SPtr, flags: u32) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::MONITOR_FROM, &[2, hwnd, 0, u64::from(flags)])
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumDisplayDevicesW(name: Ptr, index: u32, dd: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    let dd = nt_types::wide(dd);
    call(op::DISPLAY_DEVICE, &[name, u64::from(index), dd, u64::from(flags), 0]) as u32
}

/// `BOOL EnumDisplayDevicesA(LPCSTR lpDevice, DWORD iDevNum,
/// PDISPLAY_DEVICEA lpDisplayDevice, DWORD dwFlags)` (D764): the W call's
/// answer in a `DISPLAY_DEVICEA`, the name in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn EnumDisplayDevicesA(name: Ptr, index: u32, dd: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    let dd = nt_types::wide(dd);
    call(op::DISPLAY_DEVICE, &[name, u64::from(index), dd, u64::from(flags), 1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumDisplaySettingsW(name: Ptr, mode: u32, dm: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let dm = nt_types::wide(dm);
    call(op::DISPLAY_SETTINGS, &[name, u64::from(mode), dm, 0, 0, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumDisplaySettingsExW(name: Ptr, mode: u32, dm: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    let dm = nt_types::wide(dm);
    call(op::DISPLAY_SETTINGS, &[name, u64::from(mode), dm, u64::from(flags), 1, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumDisplaySettingsA(name: Ptr, mode: u32, dm: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let dm = nt_types::wide(dm);
    call(op::DISPLAY_SETTINGS, &[name, u64::from(mode), dm, 0, 0, 1]) as u32
}

/// EnumDisplaySettingsExA (D1314): the Ex call with an ANSI device name and a
/// DEVMODEA.
#[unsafe(no_mangle)]
pub extern "system" fn EnumDisplaySettingsExA(name: Ptr, mode: u32, dm: Ptr, flags: u32) -> u32 {
    let (name, dm) = (nt_types::wide(name), nt_types::wide(dm));
    call(op::DISPLAY_SETTINGS, &[name, u64::from(mode), dm, u64::from(flags), 1, 1]) as u32
}

/// ChangeDisplaySettingsExW (D342): the mode is emulated for this process.
/// A change sends WM_DISPLAYCHANGE to every window; this thread's get it
/// before the function returns (run r2, change-trace-800).
#[unsafe(no_mangle)]
pub extern "system" fn ChangeDisplaySettingsExW(name: Ptr, dm: Ptr, hwnd: SPtr, flags: u32, lparam: Ptr) -> i32 {
    let name = nt_types::wide(name);
    let dm = nt_types::wide(dm);
    let hwnd = nt_types::wide_s(hwnd);
    let lparam = nt_types::wide(lparam);
    change_display(name, dm, hwnd, flags, lparam, false)
}

/// ChangeDisplaySettingsExA: the W call with an ANSI device name and a
/// DEVMODEA.
#[unsafe(no_mangle)]
pub extern "system" fn ChangeDisplaySettingsExA(name: Ptr, dm: Ptr, hwnd: SPtr, flags: u32, lparam: Ptr) -> i32 {
    let name = nt_types::wide(name);
    let dm = nt_types::wide(dm);
    let hwnd = nt_types::wide_s(hwnd);
    let lparam = nt_types::wide(lparam);
    change_display(name, dm, hwnd, flags, lparam, true)
}

fn change_display(name: u64, dm: u64, hwnd: u64, flags: u32, lparam: u64, ansi: bool) -> i32 {
    let (v, e) = call_e(op::CHANGE_DISPLAY, &[name, dm, hwnd, u64::from(flags), lparam, u64::from(ansi)]);
    if e != 0 {
        // DISP_CHANGE_FAILED (run r2, cds-allflags).
        ptr::set_last_error(e);
        return -1;
    }
    if v == 0 && flags & 2 == 0 {
        // Serve the WM_DISPLAYCHANGE sends to this thread now.
        let mut msg = Msg::default();
        crate::old::PeekMessageW(nt_types::narrow(ptr::addr_of(&mut msg)), 0, 0, 0, 0x0040_0000);
    }
    v as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn ChangeDisplaySettingsW(dm: Ptr, flags: u32) -> i32 {
    let dm = nt_types::wide(dm);
    ChangeDisplaySettingsExW(0, nt_types::narrow(dm), 0, flags, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ChangeDisplaySettingsA(dm: Ptr, flags: u32) -> i32 {
    ChangeDisplaySettingsExA(0, dm, 0, flags, 0)
}

// ------------------------------------------------------------ geometry queries

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowRect(hwnd: SPtr, rect: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let rect = nt_types::wide(rect);
    call(op::WINDOW_RECT, &[hwnd, rect]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDesktopWindow() -> u64 {
    call(op::DESKTOP, &[])
}

#[unsafe(no_mangle)]
pub extern "system" fn MapWindowPoints(from: SPtr, to: SPtr, pts: Ptr, count: u32) -> i32 {
    let from = nt_types::wide_s(from);
    let to = nt_types::wide_s(to);
    let pts = nt_types::wide(pts);
    call(op::MAP_POINTS, &[from, to, pts, u64::from(count)]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn ClientToScreen(hwnd: SPtr, pt: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let pt = nt_types::wide(pt);
    let (_, e) = call_e(op::MAP_POINTS, &[hwnd, 0, pt, 1]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn ScreenToClient(hwnd: SPtr, pt: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let pt = nt_types::wide(pt);
    let (_, e) = call_e(op::MAP_POINTS, &[0, hwnd, pt, 1]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn IsIconic(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::WINDOW_STATE, &[hwnd, 0]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn IsZoomed(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::WINDOW_STATE, &[hwnd, 1]) as u32
}

// ------------------------------------------------------------ SetWindowPos

/// One SetWindowPos in its steps, so DeferWindowPos can interleave them
/// as Windows does (run r2, defer-trace).
struct Pos {
    hwnd: u64,
    /// Another thread's window: the call was sent to it.
    remote: bool,
    wp: WindowPos,
    params: NcCalcSizeParams,
    mm: MinMaxInfo,
    calc: u64,
    committed: u64,
}

impl Pos {
    fn new(hwnd: u64) -> Pos {
        Pos {
            hwnd,
            remote: false,
            wp: WindowPos::default(),
            params: NcCalcSizeParams::default(),
            mm: MinMaxInfo::default(),
            calc: 0,
            committed: 0,
        }
    }

    /// The WINDOWPOS the host fills and the program's procedure sees (and
    /// may change): read through its address after each call.
    fn wp(&mut self) -> GuestPtr<WindowPos> {
        GuestPtr::of(&mut self.wp)
    }

    /// WM_WINDOWPOSCHANGING, WM_GETMINMAXINFO and WM_NCCALCSIZE: `None`
    /// on failure (the error set), `Some(false)` when nothing changes.
    #[allow(clippy::too_many_arguments)]
    fn prepare(&mut self, after: u64, x: i32, y: i32, cx: i32, cy: i32, flags: u32, source: u64) -> Option<bool> {
        let wp = self.wp();
        let (bits, e) = call_e(
            op::POS_BEGIN,
            &[
                self.hwnd,
                after,
                x as i64 as u64,
                y as i64 as u64,
                cx as i64 as u64,
                cy as i64 as u64,
                u64::from(flags),
                wp.addr(),
                source,
            ],
        );
        if e != 0 {
            ptr::set_last_error(e);
            return None;
        }
        if bits == 0 {
            return None;
        }
        if bits & 256 != 0 {
            // Another thread's window: done on its thread.
            let mut args = SetPosArgs {
                after,
                x: i64::from(x),
                y: i64::from(y),
                cx: i64::from(cx),
                cy: i64::from(cy),
                flags: u64::from(flags),
            };
            let r = crate::old::SendMessageW(
                nt_types::narrow(self.hwnd),
                private::SETPOS,
                0,
                nt_types::narrow(GuestPtr::of(&mut args).addr()),
            );
            self.remote = true;
            return if r != 0 { Some(false) } else { None };
        }
        if bits & pos::CHANGING != 0 {
            notify(self.hwnd, WM_WINDOWPOSCHANGING, 0, wp.addr());
        }
        let now_flags = field!(wp, WindowPos.flags).read();
        let mut mm_at = 0;
        // No WM_GETMINMAXINFO under SWP_NOSENDCHANGING (run r2).
        if now_flags & (SWP_NOSIZE | 0x400) == 0 {
            let mm = ptr::addr_of(&mut self.mm);
            if call(op::POS_MINMAX, &[self.hwnd, mm]) == 1 {
                notify(self.hwnd, WM_GETMINMAXINFO, 0, mm);
                mm_at = mm;
            }
        }
        let params = ptr::addr_of(&mut self.params);
        let b = call(op::POS_CALC, &[wp.addr(), mm_at, params]);
        if b & pos::DONE != 0 {
            return Some(false);
        }
        self.calc = 0;
        if b & pos::NCCALC != 0 {
            notify(self.hwnd, WM_NCCALCSIZE, 1, params);
            self.calc = params;
        }
        Some(true)
    }

    /// Apply, and send WM_NCPAINT and WM_ERASEBKGND when due.
    fn commit(&mut self) {
        self.apply();
        self.paint();
    }

    /// The window has its new place and state.
    fn apply(&mut self) {
        let wp = self.wp();
        self.committed = call(op::POS_COMMIT, &[wp.addr(), self.calc]);
        if self.committed & pos::CHANGED != 0 {
            crate::old::winevents::moved(self.hwnd, field!(wp, WindowPos.flags).read());
        }
    }

    /// The WM_NCPAINT and WM_ERASEBKGND due after [`apply`](Self::apply).
    fn paint(&mut self) {
        if self.committed & pos::ERASE != 0 {
            crate::old::erase_now(self.hwnd);
        }
        // A child moved, shown or hidden: its parent's background now
        // (M9 Task 26, run r3 own-create-child-visible-trace: B.erase).
        if self.committed & pos::PARENT_ERASE != 0 {
            crate::old::erase_now(crate::old::state::GetParent(nt_types::narrow(self.hwnd)));
        }
    }

    fn changed(&mut self) {
        if self.committed & pos::CHANGED != 0 {
            let wp = self.wp();
            notify(self.hwnd, WM_WINDOWPOSCHANGED, 0, wp.addr());
        }
    }
}

/// SetWindowPos from a program (`source` 0) or the compositor (1).
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_window_pos(hwnd: u64, after: u64, x: i32, y: i32, cx: i32, cy: i32, flags: u32, source: u64) -> u32 {
    set_window_pos_with(hwnd, after, [x, y, cx, cy], flags, source, 0)
}

/// [`set_window_pos`], and the event `minimized` (0 for none) once the window
/// has its place and before an activation: a window's minimizing and restoring
/// is told then (native run r2, D1419).
fn set_window_pos_with(hwnd: u64, after: u64, place: [i32; 4], flags: u32, source: u64, minimized: u32) -> u32 {
    let [x, y, cx, cy] = place;
    let tell = || {
        if minimized != 0 {
            crate::old::winevents::raise(minimized, hwnd, we::objid::WINDOW);
        }
    };
    let mut p = Pos::new(hwnd);
    let r = p.prepare(after, x, y, cx, cy, flags, source);
    if p.remote {
        tell();
        return u32::from(r.is_some());
    }
    match r {
        None => 0,
        Some(changes) => {
            // The activation comes after WM_WINDOWPOSCHANGING (and
            // WM_NCCALCSIZE), before the window is painted and told
            // (M9 Task 26, run r3 act-show-a-trace, act-restore-trace).
            let now_flags = if changes { field!(p.wp(), WindowPos.flags).read() } else { flags };
            // A child is not activated: it gets WM_CHILDACTIVATE (run r3
            // own-setparent-child-trace: posing, childact, posed).
            let child = call_e(op::LONG, &[hwnd, (-16i64) as u64, 0, 0, 4, 0]).0 & 0x4000_0000 != 0;
            if child && changes && now_flags & SWP_NOACTIVATE == 0 {
                notify(hwnd, WM_CHILDACTIVATE, 0, 0);
            }
            // The window has its new place and state by then: a program that
            // sizes the window from its activation (DXVK in WM_ACTIVATEAPP)
            // sizes a restored window, not a minimized one (D1206).
            if changes {
                p.apply();
            }
            tell();
            crate::old::focus::plan_of(nt_types::window::focus::POS_ACTIVATE, hwnd, u64::from(now_flags));
            if changes {
                p.paint();
                p.changed();
                // A window hidden or minimized by this call hands the
                // activation on (run r3 act-hide-active-trace,
                // act-minimize-active-trace); one that was minimized already
                // stays active (D1206).
                if now_flags & (SWP_HIDEWINDOW | SWP_STATECHANGED) != 0 {
                    crate::old::focus::plan_of(nt_types::window::focus::LEAVE, hwnd, 1);
                }
            }
            1
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowPos(hwnd: SPtr, after: SPtr, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let after = nt_types::wide_s(after);
    set_window_pos(hwnd, after, x, y, cx, cy, flags, 0)
}

/// MoveWindow: SetWindowPos without a z-order change or activation, and
/// SWP_NOREDRAW without repaint (run r2, move-trace-*).
#[unsafe(no_mangle)]
pub extern "system" fn MoveWindow(hwnd: SPtr, x: i32, y: i32, cx: i32, cy: i32, repaint: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | if repaint == 0 { 0x8 } else { 0 };
    set_window_pos(hwnd, 0, x, y, cx, cy, flags, 0)
}

/// DefWindowProc's WM_WINDOWPOSCHANGED: WM_MOVE and WM_SIZE as due.
pub(crate) fn default_poschanged(hwnd: u64, wp: u64) {
    let mut r = MoveSize::default();
    let (bits, e) = call_e(op::POS_DEFAULT, &[hwnd, wp, ptr::addr_of(&mut r)]);
    if e != 0 {
        return;
    }
    let size_first = bits & 512 != 0;
    if size_first && bits & pos::SIZE != 0 {
        crate::old::SendMessageW(
            nt_types::narrow(hwnd),
            WM_SIZE,
            nt_types::narrow(r.size_wparam),
            nt_types::narrow(r.size_lparam),
        );
    }
    if bits & pos::MOVE != 0 {
        crate::old::SendMessageW(nt_types::narrow(hwnd), WM_MOVE, 0, nt_types::narrow(r.move_lparam));
    }
    if !size_first && bits & pos::SIZE != 0 {
        crate::old::SendMessageW(
            nt_types::narrow(hwnd),
            WM_SIZE,
            nt_types::narrow(r.size_wparam),
            nt_types::narrow(r.size_lparam),
        );
    }
}

/// DefWindowProc's WM_NCCALCSIZE (the first RECT of either form).
pub(crate) fn default_nccalc(hwnd: u64, rect: u64) {
    if rect != 0 {
        call_e(op::NCCALC_DEFAULT, &[hwnd, rect]);
    }
}

// ------------------------------------------------------------ ShowWindow

/// ShowWindow: the host's plan, then WM_GETMINMAXINFO, WM_QUERYOPEN,
/// WM_SHOWWINDOW and the SetWindowPos it calls for (run r2, sw-*).
pub(crate) fn show_window(hwnd: u64, cmd: u32, source: u64) -> u32 {
    let mut r = ShowPlan::default();
    let rec = ptr::addr_of(&mut r);
    let (old, e) = call_e(op::SHOW_PLAN, &[hwnd, u64::from(cmd), rec, source]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    let first = r.step.bits;
    let mut mm = MinMaxInfo::default();
    if first & show::MINMAX != 0 {
        let at = ptr::addr_of(&mut mm);
        call(op::POS_MINMAX, &[hwnd, at]);
        notify(hwnd, WM_GETMINMAXINFO, 0, at);
        r = ShowPlan { step: ShowStep::default(), minmax: at };
        let (_, e) = call_e(op::SHOW_PLAN, &[hwnd, u64::from(cmd), rec, source]);
        if e != 0 {
            ptr::set_last_error(e);
            return 0;
        }
    }
    let s = r.step;
    let bits = s.bits | (first & show::QUERYOPEN);
    if bits & show::QUERYOPEN != 0 && notify(hwnd, WM_QUERYOPEN, 0, 0) == Some(0) {
        return old as u32;
    }
    if bits & show::SHOWWINDOW != 0 {
        notify(hwnd, WM_SHOWWINDOW, u64::from(bits & show::VISIBLE != 0), 0);
    }
    // Minimizing: the owned windows hide (SW_PARENTCLOSING), then the focus
    // leaves (M9 Task 26, run r3 own-minimize-owner-trace,
    // act-minimize-active-trace).
    let minimizing = matches!(cmd, 2 | 6 | 7 | 11 | SW_CREATE_MINIMIZE);
    if bits & show::SETPOS != 0 && minimizing {
        owned_hide(hwnd);
    }
    if bits & show::SETPOS != 0 && minimizing {
        crate::old::focus::plan_of(nt_types::window::focus::DROP_FOCUS, hwnd, 0);
    }
    if bits & show::SETPOS != 0 {
        let src = source | pos::FROM_SHOW;
        let minimized = match (minimizing, bits & show::QUERYOPEN != 0) {
            (true, _) => we::event::MINIMIZE_START,
            (false, true) => we::event::MINIMIZE_END,
            (false, false) => 0,
        };
        let place = [s.x, s.y, s.cx, s.cy].map(|v| v as i32);
        set_window_pos_with(hwnd, 0, place, s.flags as u32, src, minimized);
    }
    // Restored from minimized: the owned windows it hid show again
    // (SW_PARENTOPENING), then the focus and WM_ACTIVATE (run r3
    // own-restore-owner-trace, act-restore-trace).
    if bits & show::QUERYOPEN != 0 && bits & show::SETPOS != 0 {
        owned_show(hwnd);
        crate::old::focus::plan_of(nt_types::window::focus::RESTORED, hwnd, 0);
    }
    old as u32
}

const SW_PARENTCLOSING: u64 = 1;
const SW_PARENTOPENING: u64 = 3;

/// The visible windows `hwnd` owns hide with it (D366).
pub(crate) fn owned_hide(hwnd: u64) {
    use nt_types::window::relation as rel;
    let Some((_b, list)) = crate::old::listed(hwnd, rel::OWNED) else { return };
    for o in list.iter() {
        if crate::old::state::IsWindowVisible(nt_types::narrow(o)) == 0 {
            continue;
        }
        crate::old::kernel_send(o, WM_SHOWWINDOW, 0, SW_PARENTCLOSING);
        crate::old::kernel_send(o, WM_SHOWWINDOW, 0, 0);
        set_window_pos(o, 0, 0, 0, 0, 0, 0x97, 0);
        call_e(op::RELATION, &[o, rel::OWNER_HIDDEN, 1]);
    }
}

/// The windows its minimize hid show again (D366).
pub(crate) fn owned_show(hwnd: u64) {
    use nt_types::window::relation as rel;
    let Some((_b, list)) = crate::old::listed(hwnd, rel::OWNED) else { return };
    for o in list.iter() {
        if call_e(op::RELATION, &[o, rel::OWNER_HIDDEN, 2]).0 == 0 {
            continue;
        }
        call_e(op::RELATION, &[o, rel::OWNER_HIDDEN, 0]);
        crate::old::kernel_send(o, WM_SHOWWINDOW, 1, SW_PARENTOPENING);
        crate::old::kernel_send(o, WM_SHOWWINDOW, 1, 0);
        set_window_pos(o, 0, 0, 0, 0, 0, 0x57, 0);
    }
}

/// The styles a new window asks for, after WM_CREATE (run r2, cs-trace-*):
/// WS_MAXIMIZE or WS_MINIMIZE first, then WS_VISIBLE's show.
pub(crate) fn create_states(hwnd: u64, style: u32) {
    if style & 0x0100_0000 != 0 {
        show_window(hwnd, SW_CREATE_MAXIMIZE, 0);
    } else if style & 0x2000_0000 != 0 {
        show_window(hwnd, SW_CREATE_MINIMIZE, 0);
    }
    if style & 0x1000_0000 != 0 {
        show_window(hwnd, 5, 0);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn ShowWindowAsync(hwnd: SPtr, cmd: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::SHOW_ASYNC, &[hwnd, cmd as u32 as u64]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowPlacement(hwnd: SPtr, wp: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let wp = nt_types::wide(wp);
    call(op::PLACEMENT, &[hwnd, wp, 0]) as u32
}

/// SetWindowPlacement (run r2, swp-place-*): the restored rectangle and
/// positions are taken; a window in its normal state moves there; then
/// ShowWindow(showCmd).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowPlacement(hwnd: SPtr, wp: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let wp = nt_types::wide(wp);
    let (normal, e) = call_e(op::PLACEMENT, &[hwnd, wp, 1]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    let wp = GuestPtr::<WindowPlacement>::new(wp);
    if normal != 0 {
        let r = field!(wp, WindowPlacement.normal_position).read();
        set_window_pos(hwnd, 0, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE, 0);
    }
    show_window(hwnd, field!(wp, WindowPlacement.show_cmd).read(), 0);
    1
}

// ------------------------------------------------------------ DeferWindowPos

nt_types::abi_struct! {
    // Before: the magic at `p`, the count at `p + 8`, the capacity at
    // `p + 16`, entry `n` at `p + 24 + 48 * n`.
    #[layout(size = 24, no_padding)]
    /// An HDWP: a process-heap block holding a magic, a count, a capacity
    /// and that many [`DeferEntry`]s after this header. The handle is the
    /// block's address, which the program holds (D688 rule 4): it is
    /// validated by reading the magic through it, so a garbage handle
    /// faults as today. Its size, `24 + 48 * capacity`, stays (rule 3).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DeferBlock {
        magic: u64 = 0,
        count: u64 = 8,
        cap: u64 = 16,
        entries: [DeferEntry; 0] = 24,
    }
}

nt_types::abi_struct! {
    // Before: 6 u64s at `e + 8 * k`: hwnd, after, x, y, cx (each
    // sign-extended), then cy's low 32 bits and the flags in the high 32.
    #[layout(size = 48, no_padding)]
    /// One deferred SetWindowPos.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct DeferEntry {
        hwnd: u64 = 0,
        after: u64 = 8,
        x: i64 = 16,
        y: i64 = 24,
        cx: i64 = 32,
        cy: i32 = 40,
        flags: u32 = 44,
    }
}

const DWP_MAGIC: u64 = 0x5057_4457_4d6e_6957; // "WinMWDWP"
const ERROR_INVALID_DWP_HANDLE: u32 = 1405;

/// The HDWP `dwp` names, or `None` (ERROR_INVALID_DWP_HANDLE set) for NULL
/// or a block without the magic.
fn dwp_block(dwp: u64) -> Option<GuestPtr<DeferBlock>> {
    let p = GuestPtr::<DeferBlock>::new(dwp);
    if dwp == 0 || field!(p, DeferBlock.magic).read() != DWP_MAGIC {
        ptr::set_last_error(ERROR_INVALID_DWP_HANDLE);
        return None;
    }
    Some(p)
}

/// The first `n` entries of the HDWP at `p`.
fn dwp_entries(p: GuestPtr<DeferBlock>, n: usize) -> GuestSlice<DeferEntry> {
    GuestSlice::new(field!(p, DeferBlock.entries).cast(), n)
}

/// A new HDWP, the program's until `EndDeferWindowPos` (`dwp_free`).
fn dwp_alloc(cap: u64) -> u64 {
    let cap = cap.max(1);
    let size = size_of::<DeferBlock>() as u64 + size_of::<DeferEntry>() as u64 * cap;
    let Some(b) = crate::old::proc::buf(size) else { return 0 };
    let p = GuestPtr::<DeferBlock>::new(b.addr());
    field!(p, DeferBlock.magic).write(DWP_MAGIC);
    field!(p, DeferBlock.count).write(0);
    field!(p, DeferBlock.cap).write(cap);
    b.into_raw()
}

fn dwp_free(p: u64) {
    field!(GuestPtr::<DeferBlock>::new(p), DeferBlock.magic).write(0);
    drop(HeapBlock::from_raw(p));
}

#[unsafe(no_mangle)]
pub extern "system" fn BeginDeferWindowPos(count: i32) -> u64 {
    if count < 0 {
        ptr::set_last_error(87);
        return 0;
    }
    dwp_alloc(count as u64)
}

/// The entry is added (the block grows when full); an invalid window frees
/// the HDWP and answers NULL (run r2, defer-invalid-hwnd).
#[unsafe(no_mangle)]
pub extern "system" fn DeferWindowPos(
    dwp: Ptr,
    hwnd: SPtr,
    after: SPtr,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
) -> u64 {
    let dwp = nt_types::wide(dwp);
    let hwnd = nt_types::wide_s(hwnd);
    let after = nt_types::wide_s(after);
    let Some(old) = dwp_block(dwp) else { return 0 };
    if call_e(op::WINDOW_STATE, &[hwnd, 0]).1 != 0 {
        dwp_free(dwp);
        ptr::set_last_error(1400);
        return 0;
    }
    let (n, cap) = (field!(old, DeferBlock.count).read(), field!(old, DeferBlock.cap).read());
    let mut p = old;
    if n == cap {
        let q = dwp_alloc(cap * 2);
        if q == 0 {
            ptr::set_last_error(8);
            return 0;
        }
        let q = GuestPtr::<DeferBlock>::new(q);
        let (from, to) = (dwp_entries(old, n as usize), dwp_entries(q, n as usize));
        for i in 0..n as usize {
            to.set(i, from.get(i));
        }
        field!(q, DeferBlock.count).write(n);
        dwp_free(dwp);
        p = q;
    }
    let e = DeferEntry { hwnd, after, x: i64::from(x), y: i64::from(y), cx: i64::from(cx), cy, flags };
    dwp_entries(p, n as usize + 1).set(n as usize, e);
    field!(p, DeferBlock.count).write(n + 1);
    p.addr()
}

/// EndDeferWindowPos: every WM_WINDOWPOSCHANGING and WM_NCCALCSIZE, then
/// every repaint, then every WM_WINDOWPOSCHANGED (run r2, defer-trace).
#[unsafe(no_mangle)]
pub extern "system" fn EndDeferWindowPos(dwp: Ptr) -> u32 {
    let dwp = nt_types::wide(dwp);
    let Some(block) = dwp_block(dwp) else { return 0 };
    let n = field!(block, DeferBlock.count).read() as usize;
    let entries = dwp_entries(block, n);
    // In groups of 8 (a stack bound); a program defers a few windows.
    let mut start = 0;
    while start < n {
        let mut done: [Option<Pos>; 8] = [const { None }; 8];
        for (i, slot) in done.iter_mut().enumerate().take(n - start) {
            let e = entries.get(start + i);
            // In place: the host keeps the addresses of its WINDOWPOS and
            // NCCALCSIZE_PARAMS until the commit.
            let p = slot.insert(Pos::new(e.hwnd));
            let r = p.prepare(e.after, e.x as i32, e.y as i32, e.cx as i32, e.cy, e.flags, 0);
            if r != Some(true) {
                *slot = None;
            }
        }
        for p in done.iter_mut().flatten() {
            p.commit();
        }
        for p in done.iter_mut().flatten() {
            p.changed();
        }
        start += 8;
    }
    dwp_free(dwp);
    1
}

// ------------------------------------------------------------ private work

nt_types::abi_struct! {
    // Before: `[u64; 6]`, read at `lp + 8 * k`.
    #[layout(size = 48, no_padding)]
    /// SetWindowPos's arguments for a window of another thread: a local of
    /// the sending thread, whose address is `private::SETPOS`'s lParam; the
    /// window's thread reads it while the sender waits in SendMessageW.
    /// Only user32 reads it (the host carries the send).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct SetPosArgs {
        after: u64 = 0,
        x: i64 = 8,
        y: i64 = 16,
        cx: i64 = 24,
        cy: i64 = 32,
        flags: u64 = 40,
    }
}

/// Geometry work the host queued for a window of this thread (a private
/// notify send): a compositor resize or move, a DPI change, ShowWindowAsync,
/// a compositor state change, a SetWindowPos from another thread.
pub(crate) fn serve_private(hwnd: u64, message: u32, wp: u64, lp: u64) -> u64 {
    let lo = |v: u64| v as u32 as i32;
    let hi = |v: u64| (v >> 32) as u32 as i32;
    match message {
        private::GEOMETRY => {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | 0x1;
            u64::from(set_window_pos(hwnd, 0, lo(wp), hi(wp), 0, 0, flags, pos::FROM_COMPOSITOR))
        }
        private::SIZE => {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | 0x2;
            u64::from(set_window_pos(hwnd, 0, lo(wp), hi(wp), lo(lp), hi(lp), flags, pos::FROM_COMPOSITOR))
        }
        private::DPI_CHANGED => {
            let at = ptr::dpi_rect_slot();
            let mut r = DpiChange::default();
            let (ok, _) = call_e(op::DPI_CHANGE, &[hwnd, at.addr(), ptr::addr_of(&mut r)]);
            if ok == 0 {
                return 0;
            }
            let d = r.dpi;
            if r.per_monitor_v2 != 0 {
                // Per monitor v2: the program may choose the new size.
                let now = at.read();
                let (l, t) = (now.left, now.top);
                let mut size = Size { cx: now.right - l, cy: now.bottom - t };
                let size = GuestPtr::of(&mut size);
                if notify(hwnd, WM_GETDPISCALEDSIZE, d, size.addr()).is_some_and(|v| v != 0) {
                    let size = size.read();
                    field!(at, Rect.right).write(l + size.cx);
                    field!(at, Rect.bottom).write(t + size.cy);
                }
            }
            notify(hwnd, WM_DPICHANGED, d | (d << 16), at.addr());
            0
        }
        private::SHOW => u64::from(show_window(hwnd, wp as u32, 0)),
        private::STATE => {
            let cmd = match wp {
                1 => 6,
                2 => 3,
                _ => 9,
            };
            u64::from(show_window(hwnd, cmd, pos::FROM_COMPOSITOR))
        }
        private::FOREGROUND => crate::old::focus::native_foreground(hwnd),
        private::CLIP_RENDER => {
            crate::old::clipboard::native_render(hwnd, wp as u32);
            0
        }
        private::PLAN => {
            crate::old::focus::send_steps(wp);
            0
        }
        private::POWER => {
            crate::old::devnotify::tell_setting(hwnd, wp);
            0
        }
        private::IME => {
            crate::old::keyboard::send_compositions();
            0
        }
        private::SETPOS => {
            let SetPosArgs { after, x, y, cx, cy, flags } = GuestPtr::<SetPosArgs>::new(lp).read();
            u64::from(set_window_pos(hwnd, after, x as i32, y as i32, cx as i32, cy as i32, flags as u32, 0))
        }
        _ => 0,
    }
}
