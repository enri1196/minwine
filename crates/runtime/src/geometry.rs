//! DPI awareness, metrics, monitors, display modes and window geometry
//! (M9 Task 25, D339 to D343) behind the private window bridge.
//!
//! The rules are `display`'s; the state is nt-layer's (`Desktop::display`
//! and each window's `geo`); this adapter converts between the calling
//! thread's coordinate view and the window's, writes guest structures and
//! keeps the SDL window in step (outside the window-state lock: the
//! platform owner's waker takes that lock).
//!
//! A window's rectangle is minwine's record (Wayland gives no global
//! window position): the compositor decides where the client is shown and
//! reports which output it is on, its size and its state; those reports
//! become geometry work for the window's thread (private notify sends user32
//! runs as SetWindowPos, D341). The SDL window shows the client only; the
//! compositor draws the decorations.

use crate::{
    Runtime,
    dispatch::{blocked, lock},
    vm::Host,
};
use display::{
    Rect,
    dpi::{self, Awareness, Context},
    metrics::{self, Screen},
    topology::{self, Mode, Output, View},
};
use guest_mem::{GuestMemoryExt, GuestPtr, Plain, field, to_bytes};
use nt_layer::messages::{Envelope, SendKind};
use nt_layer::windows::{Desktop, DisplayState, PendingPos, ShowState, Window, Windows};
use nt_types::abi::{
    self, CreateStructW, DevModeA, DevModeW, DisplayDeviceA, DisplayDeviceW, IconMetricsA, IconMetricsW, LogFontA,
    LogFontW, MinMaxInfo, MonitorInfo, MonitorInfoExA, MonitorInfoExW, NcCalcSizeParams, Point, WindowPlacement,
    WindowPos,
};
use nt_types::window::{
    self as op, CreateGeometry, DpiChange, FrameSides, MonitorEntry, MoveSize, ShowPlan, ShowStep, dpi as sel, pos,
    private, show,
};
use platform::video::{Command as Video, DisplayInfo};
use std::mem::offset_of;
use std::time::Duration;

type R = std::result::Result<u64, u32>;

/// GetDesktopWindow's handle (a fixed value outside the window table).
pub(crate) const DESKTOP_HWND: u64 = 0x1_0010;

const BAD_POINTER: u32 = 998;
const INVALID_FLAGS: u32 = 1004;
const INVALID_PARAMETER: u32 = 87;
const INVALID_MONITOR: u32 = 1461;

pub(crate) const WS_POPUP: u32 = 0x8000_0000;
pub(crate) const WS_CHILD: u32 = 0x4000_0000;
pub(crate) const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_EX_TOPMOST: u32 = 0x8;
const WS_EX_TOOLWINDOW: u32 = 0x80;

const SWP_NOSIZE: u32 = 0x1;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOREDRAW: u32 = 0x8;
const SWP_NOACTIVATE: u32 = 0x10;
const SWP_FRAMECHANGED: u32 = 0x20;
const SWP_SHOWWINDOW: u32 = 0x40;
const SWP_HIDEWINDOW: u32 = 0x80;
const SWP_NOSENDCHANGING: u32 = 0x400;
const SWP_NOCLIENTSIZE: u32 = 0x800;
const SWP_NOCLIENTMOVE: u32 = 0x1000;
const SWP_STATECHANGED: u32 = 0x8000;
/// The flags SetWindowPos takes: the public ones and the internal ones
/// ShowWindow passes (run r2: 0x80000000 is ERROR_INVALID_FLAGS).
const SWP_VALID: u32 = 0xFFFF;

/// The minimized position and size (run r2: -32000, 160 by 28, which are
/// SM_CXMINIMIZED and SM_CYMINIMIZED).
const ICONIC: (i32, i32) = (-32000, -32000);

const WM_DISPLAYCHANGE: u32 = 0x7E;

/// ShowWindow's commands.
const SW_HIDE: u32 = 0;
const SW_SHOWNORMAL: u32 = 1;
const SW_SHOWMINIMIZED: u32 = 2;
const SW_MAXIMIZE: u32 = 3;
const SW_SHOWNOACTIVATE: u32 = 4;
const SW_SHOW: u32 = 5;
const SW_MINIMIZE: u32 = 6;
const SW_SHOWMINNOACTIVE: u32 = 7;
const SW_SHOWNA: u32 = 8;
const SW_RESTORE: u32 = 9;
const SW_SHOWDEFAULT: u32 = 10;
const SW_FORCEMINIMIZE: u32 = 11;
/// Internal: the minimize SW_FORCEMINIMIZE queues (run r2: flags 0x8130).
pub(crate) const SW_FORCED: u32 = 0x100;
/// Internal: WS_MAXIMIZE or WS_MINIMIZE at creation (no showing).
pub(crate) const SW_CREATE_MAXIMIZE: u32 = 0x101;
pub(crate) const SW_CREATE_MINIMIZE: u32 = 0x102;

/// The monitors the compositor reports, as `display` takes them.
pub(crate) fn outputs(list: &[DisplayInfo]) -> Vec<Output> {
    let mut v: Vec<Output> = list
        .iter()
        .map(|d| {
            let logical = Rect::sized(d.x, d.y, d.w, d.h);
            Output {
                key: d.id,
                name: d.name.clone(),
                logical,
                usable: Rect::sized(d.usable[0], d.usable[1], d.usable[2], d.usable[3]),
                pixels: (d.pixels.0.max(1), d.pixels.1.max(1)),
                scale_milli: d.scale_milli.max(1),
                refresh_mhz: d.refresh_mhz,
                primary: d.primary,
                compositor_primary: d.compositor_primary,
                connector: None,
                edid: None,
            }
        })
        .collect();
    crate::display_devices::attach(&mut v);
    v
}

/// The monitor minwine reports where no compositor answers (a run with
/// no Wayland display, D340): 1920 by 1080 at 100%, 60 Hz.
pub(crate) fn stand_in() -> Vec<Output> {
    vec![Output {
        key: 0,
        name: "minwine".into(),
        logical: Rect::new(0, 0, 1920, 1080),
        usable: Rect::new(0, 0, 1920, 1080),
        pixels: (1920, 1080),
        scale_milli: 1000,
        refresh_mhz: 60_000,
        primary: true,
        compositor_primary: false,
        connector: None,
        edid: None,
    }]
}

/// The DPI a context's metrics are at: 96 unaware, the system DPI
/// otherwise (per-monitor threads get GetSystemMetrics at the system DPI).
fn context_dpi(ds: &DisplayState, c: Context) -> u32 {
    if c.awareness.level() == 0 { dpi::BASE } else { ds.process.system_dpi }
}

/// The context of window `w`.
fn window_context(ds: &DisplayState, w: &Window) -> Context {
    w.geo.context.unwrap_or_else(|| ds.process.context())
}

/// `rec::FLAG_SAME_DPI` when thread `tid` is in window `w`'s context
/// already: user32 then calls its procedure without entering the context,
/// which would change nothing (D339, D600).
pub(crate) fn same_dpi_flag(ds: &DisplayState, w: &Window, tid: u32) -> u64 {
    if window_context(ds, w) == ds.thread(tid) { nt_types::window::record::FLAG_SAME_DPI } else { 0 }
}

/// Window `w`'s coordinate view.
pub(crate) fn window_view(ds: &DisplayState, w: &Window) -> View {
    ds.view(window_context(ds, w))
}

/// Window `w`'s monitor (from the compositor, else from its rectangle).
fn window_monitor(ds: &DisplayState, w: &Window) -> u64 {
    if w.geo.monitor != 0 && ds.topology.get(w.geo.monitor).is_some() {
        return w.geo.monitor;
    }
    let r = if w.geo.state == ShowState::Minimized { w.geo.normal } else { w.geo.rect };
    ds.topology
        .from_rect(window_view(ds, w), &r, topology::DEFAULTTONEAREST)
        .or_else(|| ds.topology.primary().map(|m| m.handle))
        .unwrap_or(0)
}

/// GetDpiForWindow: 96 unaware, the system DPI system aware, the
/// monitor's per monitor.
pub(crate) fn window_dpi(ds: &DisplayState, w: &Window) -> u32 {
    let c = window_context(ds, w);
    if c.awareness.per_monitor() {
        ds.topology.get(window_monitor(ds, w)).map_or(dpi::BASE, |m| m.dpi)
    } else {
        c.dpi.max(1)
    }
}

/// What the display-describing metrics see in `view`.
fn screen(ds: &DisplayState, view: View) -> Screen {
    let t = &ds.topology;
    let (primary, work) = t.primary().and_then(|m| t.rect_of(m.handle, view)).unwrap_or_default();
    Screen {
        primary,
        work,
        virt: t.virtual_screen(view),
        monitors: t.monitors().len() as u32,
        system_dpi: ds.process.system_dpi,
    }
}

/// The wheel metrics follow SDL's mouse (D429): SM_MOUSEWHEELPRESENT (75)
/// and SM_MOUSEHORIZONTALWHEELPRESENT (91) are 1 while SDL has a mouse,
/// since horizontal axis events can come from any wl_pointer, and 0
/// without one (the runner's table has 0 for the horizontal wheel, r1
/// `sm-mousehwheelpresent 0`). `None` for another metric.
fn mouse_metric(index: i32, mouse: &nt_layer::mouse::Mouse) -> Option<i32> {
    match index {
        75 | 91 => Some(i32::from(mouse.present)),
        // SM_SWAPBUTTON (D1314).
        23 => Some(i32::from(mouse.swapped)),
        _ => None,
    }
}

/// SystemParametersInfo's mouse queries (D429, D430): the values written
/// to the caller's buffer, r1 to r4's `spi-*` (Windows' defaults). The
/// hover time and rectangle are the ones TrackMouseEvent uses.
fn mouse_spi(action: u64) -> Option<&'static [u32]> {
    const HOVER_TIME: u32 = nt_layer::mouse::HOVER_TIME;
    const HOVER_SIZE: u32 = nt_layer::mouse::HOVER_SIZE as u32;
    Some(match action {
        // SPI_GETMOUSE: the thresholds and the acceleration.
        0x3 => &[6, 10, 1],
        // SPI_GETMOUSETRAILS.
        0x5E => &[0],
        // SPI_GETMOUSEHOVERWIDTH, SPI_GETMOUSEHOVERHEIGHT.
        0x62 | 0x64 => &[HOVER_SIZE],
        // SPI_GETMOUSEHOVERTIME.
        0x66 => &[HOVER_TIME],
        // SPI_GETWHEELSCROLLLINES, SPI_GETWHEELSCROLLCHARS.
        0x68 | 0x6C => &[3],
        // SPI_GETMOUSESPEED.
        0x70 => &[10],
        // SPI_GETMOUSESONAR.
        0x101C => &[0],
        // SPI_GETMOUSEWHEELROUTING: the window under the pointer (D429).
        0x201C => &[2],
        _ => return None,
    })
}

/// Windows that get WM_GETMINMAXINFO (run r2: overlapped windows and
/// sizing borders, at creation and when sized).
pub(crate) fn gets_minmax(style: u32) -> bool {
    style & WS_THICKFRAME != 0 || style & (WS_POPUP | WS_CHILD) == 0
}

fn frame_of(w: &Window, d: u32) -> [i32; 4] {
    metrics::frame(w.style, w.ex_style, w.menu != 0 && w.style & WS_CHILD == 0, d)
}

/// The scroll bars a window's style shows (D395): SM_CXVSCROLL at the
/// client's right and SM_CYHSCROLL below it, at its DPI.
pub(crate) fn scroll_bars(style: u32, d: u32) -> (i32, i32) {
    let (cx, cy) = metrics::nonclient(d).scroll;
    (if style & WS_VSCROLL != 0 { cx } else { 0 }, if style & WS_HSCROLL != 0 { cy } else { 0 })
}

/// A top-level window's scroll bars inside its native rectangle (D395),
/// beside the client as the menu bar is above it; none for a child (its
/// frame is in its parent's surface), a frame of its own or a minimized
/// window.
pub(crate) fn scroll_of(ds: &DisplayState, w: &Window) -> (i32, i32) {
    if w.style & WS_CHILD != 0 || w.geo.own_frame || w.geo.state == ShowState::Minimized {
        return (0, 0);
    }
    scroll_bars(w.style, window_dpi(ds, w))
}

/// The menu bar's band of `w` inside its native rectangle (M9 Task 26,
/// D366, D370): SM_CYMENU at its DPI for a top-level window with a menu
/// that is not minimized; 0 otherwise.
pub(crate) fn bar_of(ds: &DisplayState, menus: &nt_layer::menus::Menus, w: &Window) -> i32 {
    if w.style & WS_CHILD != 0 || w.menu == 0 || w.geo.state == ShowState::Minimized || !menus.is_menu(w.menu) {
        return 0;
    }
    let d = window_dpi(ds, w);
    metrics::frame(w.style, w.ex_style, true, d)[1] - metrics::frame(w.style, w.ex_style, false, d)[1]
}

/// The default MINMAXINFO of `w` (run r2, the `minmax:` and `track:`
/// trace items): maximized size and position the monitor with the frame
/// outside it, the minimum track size SM_CXMINTRACK for captioned windows
/// and both frames otherwise, the maximum track size SM_CXMAXTRACK.
fn default_minmax(ds: &DisplayState, w: &Window) -> [i32; 10] {
    let view = window_view(ds, w);
    let d = window_dpi(ds, w);
    // The sizing frame, without the client or static edge (run r2,
    // create-trace-clientedge: -8 as for a plain overlapped window).
    let f = metrics::frame(w.style, w.ex_style & !0x2_0200, false, d)[0];
    let mon = window_monitor(ds, w);
    let (m, _) = ds.topology.rect_of(mon, view).unwrap_or_default();
    let s = screen(ds, view);
    let captioned = w.style & WS_CAPTION == WS_CAPTION && w.ex_style & WS_EX_TOOLWINDOW == 0;
    let (mtx, mty) =
        if captioned { (metrics::metric(34, d, &s).0, metrics::metric(35, d, &s).0) } else { (2 * f, 2 * f) };
    let (xx, xy) = (metrics::metric(59, d, &s).0, metrics::metric(60, d, &s).0);
    [0, 0, m.width() + 2 * f, m.height() + 2 * f, -f, -f, mtx, mty, xx, xy]
}

/// The compositor's client may fill the output, as it draws the frame outside
/// it or not at all: the maximum track size, which leaves no room for the
/// caption then, bounds it only where the program changed it (D1101).
fn unbound_by_default(mm: &mut [i32; 10], default: &[i32; 10]) {
    for i in 8..10 {
        if mm[i] == default[i] {
            mm[i] = i32::MAX;
        }
    }
}

/// A maximized window's rectangle: the work area with the frame outside
/// it, unless WM_GETMINMAXINFO changed the maximized size or position
/// (run r2: sw-*-maximize, minmax-maximize). A child's is in `parent`, its
/// parent's client area (width, height), which its own client area then fills
/// (D1314, as Learn has it for MDI children; other children inferred).
fn maximized_rect(ds: &DisplayState, w: &Window, mm: &[i32; 10], parent: Option<(i32, i32)>) -> Rect {
    let view = window_view(ds, w);
    let def = default_minmax(ds, w);
    let mon = window_monitor(ds, w);
    let (m, work) = ds.topology.rect_of(mon, view).unwrap_or_default();
    let f = metrics::frame(w.style, w.ex_style & !0x2_0200, false, window_dpi(ds, w))[0];
    let own = mm[2..6] != def[2..6];
    let (mut x, mut y, mut cx, mut cy) = match parent {
        Some(_) if own => (mm[4], mm[5], mm[2], mm[3]),
        Some((pw, ph)) => {
            let e = frame_of(w, window_dpi(ds, w));
            (-e[0], -e[1], pw + e[0] + e[2], ph + e[1] + e[3])
        }
        None if own => (m.left + mm[4], m.top + mm[5], mm[2], mm[3]),
        None => (work.left - f, work.top - f, work.width() + 2 * f, work.height() + 2 * f),
    };
    // The track sizes bound it in SetWindowPos (run r2, minmax-maximize-trace).
    let _ = (&mut cx, &mut cy);
    if x < -32000 {
        x = -32000;
    }
    if y < -32000 {
        y = -32000;
    }
    Rect::sized(x, y, cx, cy)
}

/// The client area (width, height) of child `w`'s parent; `None` for a
/// top-level window.
fn parent_client(windows: &Windows, w: &Window) -> Option<(i32, i32)> {
    if w.style & WS_CHILD == 0 || w.parent == 0 {
        return None;
    }
    windows.get(w.parent).ok().map(|p| (p.geo.client.width().max(0), p.geo.client.height().max(0)))
}

/// Where a child goes that is minimized for the first time (D1314): the first
/// place at the lower edge of its parent's client that no other minimized child
/// has (Learn: MDI children "in the lower portion of the client window").
fn iconic_place(ds: &DisplayState, windows: &Windows, hwnd: u64, size: (i32, i32), client: (i32, i32)) -> (i32, i32) {
    let Ok(w) = windows.get(hwnd) else { return (0, 0) };
    let siblings = windows.siblings(hwnd).unwrap_or_default();
    let (d, s) = (window_dpi(ds, w), screen(ds, window_view(ds, w)));
    // SM_CXMINSPACING and SM_CYMINSPACING.
    let cell = (metrics::metric(47, d, &s).0, metrics::metric(48, d, &s).0);
    let taken: Vec<Rect> = siblings
        .iter()
        .filter(|h| **h != hwnd)
        .filter_map(|h| windows.get(*h).ok())
        .filter(|w| w.geo.state == ShowState::Minimized)
        .map(|w| w.geo.rect)
        .collect();
    let at = |i| controls::mdi::icon(i, client, size, cell);
    // One more place than there are windows: one of them is free.
    let free = (0..=taken.len()).map(at).find(|p| {
        taken.iter().all(|t| p.x >= t.right || p.x + p.cx <= t.left || p.y >= t.bottom || p.y + p.cy <= t.top)
    });
    let p = free.unwrap_or_else(|| at(taken.len()));
    (p.x, p.y)
}

/// The visible children that a move of `hwnd` from place `was` among its
/// siblings brought out from under an overlapping one (D1314): `hwnd` itself
/// where it left one's cover, or those that left its. Only the siblings it
/// passed count, and only a window with WS_CLIPSIBLINGS was covered: one without
/// it draws over its siblings and has nothing new to paint (native run r2,
/// D1419: such children did not; the reason is inferred).
fn brought_out(windows: &Windows, hwnd: u64, was: usize) -> Vec<u64> {
    let shown = |h: u64| windows.get(h).ok().filter(|w| w.visible).map(|w| w.geo.rect);
    let (Some(own), Some(now)) = (shown(hwnd), windows.child_place(hwnd)) else { return Vec::new() };
    let siblings = windows.siblings(hwnd).unwrap_or_default();
    let under = |h: &u64| shown(*h).is_some_and(|r| own.overlap(&r) > 0);
    let clips = |h: u64| windows.get(h).is_ok_and(|w| w.style & nt_layer::windows::WS_CLIPSIBLINGS != 0);
    if now < was {
        let passed = siblings.get(now + 1..=was).unwrap_or_default();
        return if clips(hwnd) && passed.iter().any(under) { vec![hwnd] } else { Vec::new() };
    }
    siblings.get(was..now).unwrap_or_default().iter().copied().filter(|h| clips(*h) && under(h)).collect()
}

/// [`logical_request`] for the window module (a combo box's list popup).
pub(crate) fn logical_size(ds: &DisplayState, w: &Window) -> (i32, i32, bool) {
    logical_request(ds, w)
}

/// The size a client of `w`'s view asks of the compositor, in logical
/// (96-dpi) units on the window's monitor, and whether its buffer is in
/// output pixels (D340).
fn logical_request(ds: &DisplayState, w: &Window) -> (i32, i32, bool) {
    // The native rectangle: the client and the menu bar above it.
    let (cw, ch) = w.geo.native_size();
    let c = window_context(ds, w);
    let (lw, lh) = match c.awareness {
        Awareness::Unaware | Awareness::GdiScaled => (cw, ch),
        Awareness::System => (dpi::scale(cw, c.dpi, dpi::BASE), dpi::scale(ch, c.dpi, dpi::BASE)),
        _ => {
            // The DPI its pixels are at: its monitor's, or the one before
            // until its WM_DPICHANGED.
            let d = if w.geo.monitor_dpi != 0 { w.geo.monitor_dpi } else { window_dpi(ds, w) };
            (dpi::scale(cw, d, dpi::BASE), dpi::scale(ch, d, dpi::BASE))
        }
    };
    (lw.clamp(1, 16384), lh.clamp(1, 16384), c.awareness.level() > 0)
}

/// The client size a compositor size means for `w`: logical units for an
/// unaware window, the system DPI's for a system-aware one, pixels for a
/// per-monitor one.
fn client_from_compositor(ds: &DisplayState, w: &Window, lw: i32, lh: i32, pw: i32, ph: i32) -> (i32, i32) {
    let c = window_context(ds, w);
    let (cw, nh) = match c.awareness {
        Awareness::Unaware | Awareness::GdiScaled => (lw, lh),
        Awareness::System => (dpi::scale(lw, dpi::BASE, c.dpi), dpi::scale(lh, dpi::BASE, c.dpi)),
        _ => (pw, ph),
    };
    // The native rectangle less what it shows around the client.
    let (nw, nh0) = w.geo.native_size();
    let (ew, eh) = (nw - w.geo.client.width().max(0), nh0 - w.geo.client.height().max(0));
    ((cw - ew).max(0), (nh - eh).max(0))
}

/// Is slot 6 (the MINMAXINFO of a second ShowWindow plan) of the record
/// at `out` empty?
/// A guest `RECT` from the display model's rectangle (the same four
/// `LONG`s).
fn abi_rect(r: Rect) -> abi::Rect {
    abi::Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// `MINMAXINFO` from the model's ten `i32`s (`ptReserved` to
/// `ptMaxTrackSize`, x then y).
fn minmax_struct(v: &[i32; 10]) -> MinMaxInfo {
    let p = |i: usize| Point { x: v[2 * i], y: v[2 * i + 1] };
    MinMaxInfo { reserved: p(0), max_size: p(1), max_position: p(2), min_track_size: p(3), max_track_size: p(4) }
}

/// The model's ten `i32`s from a `MINMAXINFO`.
fn minmax_array(m: &MinMaxInfo) -> [i32; 10] {
    let [a, b, c, d, e] = [m.reserved, m.max_size, m.max_position, m.min_track_size, m.max_track_size];
    [a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y, e.x, e.y]
}

fn mm_unset(mem: &std::sync::Arc<dyn guest_mem::GuestMemory>, out: GuestPtr<ShowPlan>) -> bool {
    mem.read_pod(field!(out, ShowPlan.minmax)).is_ok_and(|v| v == 0)
}

/// Queue private geometry work for window `hwnd`'s thread.
pub(crate) fn queue_private(ui: &mut Desktop, hwnd: u64, message: u32, wparam: u64, lparam: u64, now: u64) {
    let Ok(w) = ui.windows.get(hwnd) else { return };
    let tid = w.owner.tid;
    let e = Envelope::new(hwnd, message, wparam, lparam, false, SendKind::Notify);
    let _ = ui.queues.send(0, tid, e, now);
}

/// Queue a per-monitor window's WM_DPICHANGED work for `dpi`, unless the
/// window is at that DPI or the work is queued already.
fn queue_dpi_change(ui: &mut Desktop, h: u64, dpi: u32, now: u64) {
    let Ok(w) = ui.windows.get_mut(h) else { return };
    if w.geo.monitor_dpi == dpi || w.geo.dpi_queued == dpi {
        return;
    }
    w.geo.dpi_queued = dpi;
    queue_private(ui, h, private::DPI_CHANGED, u64::from(dpi), 0, now);
}

/// Queue the work that gives window `h` a client of `client`.
fn queue_size(ui: &mut Desktop, h: u64, client: (i32, i32), now: u64) {
    let Ok(w) = ui.windows.get(h) else { return };
    let r = w.geo.rect;
    let (fw, fh) = (r.width() - w.geo.client.width(), r.height() - w.geo.client.height());
    queue_private(ui, h, private::SIZE, pack(r.left, r.top), pack(client.0 + fw, client.1 + fh), now);
}

/// SDL has answered the commands of window `h`'s show (D1101): the size it
/// came to meanwhile becomes geometry work when it is not the one asked.
pub(crate) fn show_answered(ui: &mut Desktop, h: u64, now: u64) {
    let Ok(w) = ui.windows.get_mut(h) else { return };
    if w.geo.end_show() && w.visible && w.parent == 0 && !w.geo.fullscreen && w.geo.state != ShowState::Minimized {
        // The work reads the size of the moment it runs (`pos_begin`).
        let client = (w.geo.client.width(), w.geo.client.height());
        queue_size(ui, h, client, now);
    }
}

fn pack(a: i32, b: i32) -> u64 {
    u64::from(a as u32) | (u64::from(b as u32) << 32)
}

/// Platform window events that concern geometry (D341, D342): the display
/// list, a compositor size, the output a window is on and the
/// compositor's minimize/maximize/restore. Each becomes geometry work on
/// the window's thread; nothing here calls guest code or the platform.
pub(crate) fn geometry_event(ui: &mut Desktop, e: &platform::video::WindowEvent, now: u64) {
    use platform::video::WindowEvent as E;
    match e {
        // Names can carry a monitor's serial (wlroots' descriptions): left out.
        E::Displays(list) => crate::window_trace::trace_window!(
            "compositor displays {:?}",
            list.iter()
                .map(|d| (d.id, d.x, d.y, d.w, d.h, d.pixels, d.refresh_mhz, d.primary, d.compositor_primary))
                .collect::<Vec<_>>()
        ),
        E::Size(..) | E::Display(..) | E::State(..) | E::Focus(..) => {
            crate::window_trace::trace_window!("compositor {e:?}")
        }
        _ => {}
    }
    match e {
        E::Displays(list) => {
            if !ui.display.known {
                return;
            }
            let changes = ui.display.topology.update(&outputs(list));
            if !changes.any {
                return;
            }
            // A monitor's scale changed: WM_DPICHANGED to the per-monitor
            // windows on it.
            for &(handle, _, new) in &changes.dpi {
                let on: Vec<u64> = ui
                    .windows
                    .all_windows()
                    .into_iter()
                    .map(|(h, _)| h)
                    .filter(|&h| {
                        ui.windows.get(h).is_ok_and(|w| {
                            w.geo.context.is_some_and(|c| c.awareness.per_monitor())
                                && window_monitor(&ui.display, w) == handle
                        })
                    })
                    .collect();
                for h in on {
                    queue_dpi_change(ui, h, new, now);
                }
            }
            // WM_DISPLAYCHANGE to every top-level window (wParam the depth,
            // lParam the primary monitor's size in the window's view).
            for (h, _) in ui.windows.all_windows() {
                let Ok(w) = ui.windows.get(h) else { continue };
                let view = window_view(&ui.display, w);
                let s = screen(&ui.display, view);
                let lp = (s.primary.width() as u32 & 0xFFFF) | ((s.primary.height() as u32 & 0xFFFF) << 16);
                queue_private(ui, h, WM_DISPLAYCHANGE, 32, u64::from(lp), now);
            }
        }
        E::Size(h, lw, lh, pw, ph) => {
            let Ok(w) = ui.windows.get_mut(*h) else { return };
            // While fullscreen, the compositor's configure sets the actual
            // surface logical size (used for pointer mapping and MouseRect),
            // without resizing the Windows window record.
            if w.geo.fullscreen {
                w.geo.asked = (*lw, *lh);
                w.geo.answered_size((*lw, *lh));
                return;
            }
            if w.geo.settling > 0 {
                w.geo.settling = if w.geo.asked == (*lw, *lh) { 0 } else { w.geo.settling - 1 };
            }
            // SDL's own steps to the size asked, or the compositor's size:
            // `show_answered` tells them apart (D1101).
            if w.geo.showing {
                w.geo.shown_size = Some((*lw, *lh));
                return;
            }
            // An answer to a size asked of the compositor is no user resize.
            if w.geo.answered_size((*lw, *lh)) || w.geo.asked == (*lw, *lh) {
                return;
            }
            // Another size while requests are outstanding answers the oldest
            // (the compositor chose); it counts only when it answers the last
            // and the compositor decides the size (a maximized window).
            if !w.geo.requested.is_empty() {
                w.geo.requested.remove(0);
                if !w.geo.requested.is_empty() || w.geo.state != ShowState::Maximized {
                    return;
                }
            }
            if w.geo.state == ShowState::Minimized || !w.visible {
                return;
            }
            w.geo.asked = (*lw, *lh);
            let Ok(w) = ui.windows.get(*h) else { return };
            let (cw, ch) = client_from_compositor(&ui.display, w, *lw, *lh, *pw, *ph);
            if (cw, ch) == (w.geo.client.width(), w.geo.client.height()) {
                return;
            }
            // The client becomes the compositor's; the frame stays around it
            // (the size is read again when the work is done).
            queue_size(ui, *h, (cw, ch), now);
        }
        E::Display(h, key, _scale) => {
            let Some(reported) = ui.display.topology.by_key(*key).cloned() else { return };
            let Ok(w) = ui.windows.get_mut(*h) else { return };
            // An unmapped window has no compositor placement yet: do not
            // consume `placed` or move the record before the window is shown.
            if !w.visible {
                return;
            }
            // Reports while settling right after a show, the first output
            // reported after showing or leaving fullscreen, and any report
            // while fullscreen are the compositor's placement, not a move by
            // the program or the user, so the window stays on its record's
            // monitor (D824).
            let first = if w.geo.settling > 0 { true } else { !std::mem::replace(&mut w.geo.placed, true) };
            let keep = first || w.geo.fullscreen;
            let m = if keep {
                let view = window_view(&ui.display, w);
                let r = if w.geo.state == ShowState::Minimized { w.geo.normal } else { w.geo.rect };
                let t = &ui.display.topology;
                t.from_rect(view, &r, topology::DEFAULTTONEAREST).and_then(|h| t.get(h)).cloned().unwrap_or(reported)
            } else {
                reported
            };
            let old = w.geo.monitor_dpi;
            w.geo.monitor = m.handle;
            let pm = w.geo.context.is_some_and(|c| c.awareness.per_monitor());
            // A per-monitor window keeps its old DPI until its WM_DPICHANGED
            // (dpi_change scales the suggested size from it).
            let dpi_changed = pm && old != 0 && old != m.dpi;
            if !dpi_changed {
                w.geo.monitor_dpi = m.dpi;
            }
            let iconic = w.geo.state == ShowState::Minimized;
            let rect = w.geo.rect;
            // Keep the record on the output the compositor shows it on, first:
            // WM_DPICHANGED's rectangle is then on the new monitor, as the
            // dragged window is on Windows.
            let Ok(w) = ui.windows.get(*h) else { return };
            let view = window_view(&ui.display, w);
            if !iconic
                && !keep
                && let Some((mr, _)) = ui.display.topology.rect_of(m.handle, view)
                && ui.display.topology.from_rect(view, &rect, topology::DEFAULTTONULL) != Some(m.handle)
            {
                let x = mr.left + (rect.left - mr.left).clamp(0, (mr.width() - rect.width()).max(0));
                let y = mr.top + (rect.top - mr.top).clamp(0, (mr.height() - rect.height()).max(0));
                queue_private(ui, *h, private::GEOMETRY, pack(x, y), pack(rect.width(), rect.height()), now);
            }
            if dpi_changed {
                queue_dpi_change(ui, *h, m.dpi, now);
            }
        }
        E::State(h, s) => {
            let Ok(w) = ui.windows.get_mut(*h) else { return };
            if w.geo.answered_state(*s) {
                return;
            }
            // Wayland has no minimized state: what SDL reports about a
            // minimized window is its own guess, not the user's restore.
            if w.geo.state == ShowState::Minimized {
                return;
            }
            w.geo.requested_states.clear();
            let now_state = match w.geo.state {
                ShowState::Normal => 0,
                ShowState::Minimized => 1,
                ShowState::Maximized => 2,
            };
            if *s != now_state && !w.geo.fullscreen {
                queue_private(ui, *h, private::STATE, u64::from(*s), 0, now);
            }
        }
        _ => {}
    }
}

/// The monitor window `w` is fullscreen on (D342): a visible top-level
/// window in its normal state whose rectangle is that monitor's.
fn covered_monitor(ds: &DisplayState, w: &Window) -> Option<u64> {
    // A topmost window placed over the whole monitor is fullscreen too, even
    // with a frame: games ask for fullscreen that way (GoWR, D1019).
    let borderless = w.style & (WS_CAPTION | WS_THICKFRAME) == 0 || w.ex_style & WS_EX_TOPMOST != 0;
    if w.parent != 0 || !w.visible || !borderless || w.geo.state != ShowState::Normal {
        return None;
    }
    let view = window_view(ds, w);
    let covers = |h: u64| ds.topology.rect_of(h, view).is_some_and(|(m, _)| m == w.geo.rect);
    ds.topology.monitors().iter().map(|m| m.handle).find(|&h| covers(h))
}

/// Record that `w` is fullscreen on monitor `on` (`None`: not fullscreen), in
/// the mode the program set there (D1205); a change goes to `native`.
fn record_fullscreen(ds: &DisplayState, w: &mut Window, on: Option<u64>, native: &mut Native) -> bool {
    let monitor = on.and_then(|h| ds.topology.get(h));
    let mode = monitor.and_then(|m| m.emulated).map(|m| (m.width, m.height));
    let handle = on.unwrap_or(0);
    if (w.geo.fullscreen, w.geo.fullscreen_monitor, w.geo.fullscreen_mode) == (on.is_some(), handle, mode) {
        return false;
    }
    w.geo.fullscreen = on.is_some();
    w.geo.fullscreen_monitor = handle;
    w.geo.fullscreen_mode = mode;
    native.fullscreen = Some(on.is_some());
    native.fullscreen_display = monitor.map(|m| m.output.key);
    native.fullscreen_mode = mode;
    if let Some(m) = monitor {
        // The compositor sizes a fullscreen surface to the output's logical
        // size, or SDL to the mode's; no Video::Resize goes with it. That
        // size, not one at the window's DPI before its WM_DPICHANGED, is what
        // will be reported.
        w.geo.asked = mode.unwrap_or((m.output.logical.width(), m.output.logical.height()));
    }
    true
}

/// What a geometry change asks of the SDL window, done after the lock.
#[derive(Debug, Default)]
struct Native {
    hwnd: u64,
    show: Option<bool>,
    /// A show activates the window (no SWP_NOACTIVATE, D367).
    activate: bool,
    size: Option<(i32, i32)>,
    state: Option<u32>,
    fullscreen: Option<bool>,
    /// The SDL display fullscreen goes to (D824).
    fullscreen_display: Option<u32>,
    /// The emulated mode's size fullscreen is in (D1205).
    fullscreen_mode: Option<(i32, i32)>,
    /// Decorations on or off (D824).
    decorated: Option<bool>,
}

impl<H: Host> Runtime<H> {
    /// One SDL command; false without a platform or on its failure.
    pub(crate) fn video(&self, command: Video) -> bool {
        // A message-only window has no native window (D543): nothing to do.
        if self.message_only_target(&command) {
            return true;
        }
        // A layered window's show waits for its attributes (D443).
        if let Video::Show { id, visible, activate } = &command
            && self.hold_show(*id, *visible, *activate)
        {
            return true;
        }
        // A render wait of the main thread on this thread ends (D368).
        crate::clipboard::abandon_render_wait(self.tid());
        let Some(c) = self.platform.get() else { return false };
        let Ok(p) = c.submit(c.generation(), platform::service::Command::Window(command)) else { return false };
        blocked(|| p.wait(Duration::from_secs(10))).is_ok()
    }

    /// The SDL window's logical size, pixel size and state now.
    fn native_place(&self, hwnd: u64) -> Option<(i32, i32, i32, i32, u32)> {
        let c = self.platform.get()?;
        let p = c.submit(c.generation(), platform::service::Command::Window(Video::Place { id: hwnd })).ok()?;
        let d = blocked(|| p.wait(Duration::from_secs(10))).ok()?.payload;
        if d.len() < 28 {
            return None;
        }
        let v = |i: usize| i32::from_le_bytes(d[4 * i..4 * i + 4].try_into().expect("4"));
        Some((v(2), v(3), v(4), v(5), v(6) as u32))
    }

    /// The monitors, read from the compositor once (and kept current by
    /// its display events).
    pub(crate) fn display_ready(&self) {
        // Once known, always known: no lock on the calls that ask often.
        if self.display_known.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        if lock(&self.windows).display.known {
            self.display_known.store(true, std::sync::atomic::Ordering::Release);
            return;
        }
        let list = self.platform.get().and_then(|c| {
            let p = c.submit(c.generation(), platform::service::Command::Window(Video::Displays)).ok()?;
            blocked(|| p.wait(Duration::from_secs(10))).ok()
        });
        let list = list.map(|d| platform::video::decode_displays(&d.payload)).unwrap_or_default();
        let outs = if list.is_empty() { stand_in() } else { outputs(&list) };
        let mut ui = lock(&self.windows);
        if !ui.display.known {
            ui.display.topology.update(&outs);
            // The system DPI is the primary monitor's when the process starts.
            ui.display.process.system_dpi = ui.display.topology.primary_dpi();
            ui.display.known = true;
        }
        drop(ui);
        self.display_known.store(true, std::sync::atomic::Ordering::Release);
    }

    /// The process's DPI awareness from its manifest, before any guest
    /// code (D339): `dpiAwareness` (2016), `dpiAware` (2005) and
    /// `gdiScaling` (2017) of the compiled process context.
    pub(crate) fn manifest_dpi(&self, blob: &[u8]) {
        const WS_2017: &str = "http://schemas.microsoft.com/SMI/2017/WindowsSettings";
        let aware = crate::actctx::setting(blob, manifest::schema::WS_2005, "dpiAware");
        let awareness = crate::actctx::setting(blob, manifest::schema::WS_2016, "dpiAwareness");
        let gdi =
            crate::actctx::setting(blob, WS_2017, "gdiScaling").is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
        let a = dpi::from_manifest(aware.as_deref(), awareness.as_deref());
        lock(&self.windows).display.process.from_manifest(a, gdi);
    }

    pub(crate) fn caller_tid(&self) -> u32 {
        self.tid()
    }

    /// GetDeviceCaps' display for the calling thread.
    pub(crate) fn caps_display(&self) -> gdi::objects::Display {
        self.display_ready();
        let tid = self.caller_tid();
        let ui = lock(&self.windows);
        let ds = &ui.display;
        let c = ds.thread(tid);
        let view = ds.view(c);
        let s = screen(ds, view);
        let p = ds.topology.primary();
        let (dw, dh) = p.map_or((s.primary.width(), s.primary.height()), |m| {
            let md = m.mode();
            (md.width, md.height)
        });
        gdi::objects::Display {
            width: s.primary.width(),
            height: s.primary.height(),
            refresh: p.map_or(60, |m| m.mode().hz as i32),
            desktop_width: dw,
            desktop_height: dh,
            dpi: context_dpi(ds, c) as i32,
        }
    }

    /// The Task 25 operations; `None` for another operation.
    pub(crate) fn geometry_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        if !(op::DPI..=op::DPI_CHANGE).contains(&operation) && operation != op::MONITOR_DEVICE {
            return None;
        }
        self.display_ready();
        Some(match operation {
            op::MONITOR_DEVICE => self.monitor_device(a),
            op::DPI => self.dpi_call(a),
            op::METRICS => self.metrics_call(a),
            op::ADJUST => self.adjust_call(a),
            op::SPI => self.spi_call(a),
            op::MONITORS => self.monitors_call(a),
            op::MONITOR_INFO => self.monitor_info(a),
            op::MONITOR_FROM => self.monitor_from(a),
            op::MONITOR_DPI => self.monitor_dpi(a),
            op::DISPLAY_DEVICE => self.display_device(a),
            op::DISPLAY_SETTINGS => self.display_settings(a),
            op::CHANGE_DISPLAY => self.change_display(a),
            op::WINDOW_RECT => self.window_rect(a),
            op::MAP_POINTS => self.map_points(a),
            op::POS_BEGIN => self.pos_begin(a),
            op::POS_MINMAX => self.pos_minmax(a),
            op::POS_CALC => self.pos_calc(a),
            op::POS_COMMIT => self.pos_commit(a),
            op::POS_DEFAULT => self.pos_default(a),
            op::NCCALC_DEFAULT => self.nccalc_default(a),
            op::SHOW_PLAN => self.show_plan(a),
            op::PLACEMENT => self.placement(a),
            op::CREATE_GEOMETRY => self.create_geometry(a),
            op::SHOW_ASYNC => self.show_async(a),
            op::DESKTOP => Ok(DESKTOP_HWND),
            op::WINDOW_STATE => self.window_state(a),
            op::DPI_CHANGE => self.dpi_change(a),
            _ => Err(50),
        })
    }

    fn write(&self, at: u64, b: &[u8]) -> std::result::Result<(), u32> {
        self.mem.write(at, b).map_err(|_| BAD_POINTER)
    }

    fn read_rect_at(&self, at: u64) -> std::result::Result<Rect, u32> {
        let b = self.mem.read_vec(at, 16).map_err(|_| BAD_POINTER)?;
        Ok(Rect::from_bytes(b.as_slice().try_into().expect("16 bytes")))
    }

    fn write_rect_at(&self, at: u64, r: Rect) -> std::result::Result<(), u32> {
        self.write(at, &r.to_bytes())
    }

    fn write_answer<T: Plain>(&self, at: GuestPtr<T>, v: &T) -> std::result::Result<(), u32> {
        self.mem.write_pod(at, v).map_err(|_| BAD_POINTER)
    }

    // ------------------------------------------------------------ DPI

    fn dpi_call(&self, a: [u64; 12]) -> R {
        let tid = self.caller_tid();
        let mut ui = lock(&self.windows);
        let ds = &mut ui.display;
        let sys = ds.process.system_dpi;
        match a[0] {
            sel::THREAD => Ok(ds.thread(tid).value()),
            sel::SET_THREAD => {
                let c = Context::decode(a[1], sys).ok_or(INVALID_PARAMETER)?;
                let old = ds.thread(tid);
                ds.threads.insert(tid, c);
                Ok(old.value())
            }
            sel::HOSTING => {
                let old = ds.hosting.get(&tid).copied().unwrap_or(0);
                if a[1] != 0 {
                    ds.hosting.insert(tid, a[2] as u32);
                }
                Ok(u64::from(old))
            }
            sel::PROCESS_CONTEXT => Ok(ds.process.context().value()),
            sel::PROCESS_DPI => Ok(u64::from(context_dpi(ds, ds.process.context()))),
            sel::SET_PROCESS => {
                ds.process.set_context(a[1])?;
                ds.threads.clear();
                Ok(1)
            }
            sel::SET_SHCORE => {
                let hr = ds.process.set_shcore(a[1] as u32);
                if hr == 0 {
                    ds.threads.clear();
                }
                Ok(u64::from(hr))
            }
            sel::SET_AWARE => {
                ds.process.set_dpi_aware();
                Ok(1)
            }
            sel::PROCESS => Ok(u64::from(ds.process.level())),
            sel::VALID => Context::decode(a[1], sys).map(|_| 1).ok_or(INVALID_PARAMETER),
            sel::AWARENESS => Context::decode(a[1], sys).map(|c| c.awareness.level() as u64).ok_or(INVALID_PARAMETER),
            sel::CONTEXT_DPI => Context::decode(a[1], sys).map(|c| u64::from(c.dpi_value())).ok_or(INVALID_PARAMETER),
            sel::EQUAL => dpi::equal(a[1], a[2], sys).map(u64::from).ok_or(INVALID_PARAMETER),
            sel::WINDOW | sel::WINDOW_DPI => {
                if a[1] == DESKTOP_HWND {
                    let d = ds.topology.primary_dpi();
                    return Ok(if a[0] == sel::WINDOW { 0x12 } else { u64::from(d) });
                }
                let Desktop { windows, display, .. } = &*ui;
                let w = windows.get(a[1])?;
                Ok(if a[0] == sel::WINDOW {
                    window_context(display, w).value()
                } else {
                    u64::from(window_dpi(display, w))
                })
            }
            sel::SYSTEM => Ok(u64::from(context_dpi(ds, ds.thread(tid)))),
            sel::MANIFEST => {
                let aw = match a[1] {
                    1 => Some(Awareness::Unaware),
                    2 => Some(Awareness::System),
                    3 => Some(Awareness::PerMonitor),
                    4 => Some(Awareness::PerMonitorV2),
                    _ => None,
                };
                ds.process.from_manifest(aw, a[2] != 0);
                Ok(1)
            }
            sel::NONCLIENT => {
                ui.windows.get(a[1])?;
                Ok(1)
            }
            sel::LOGICAL_TO_PHYSICAL | sel::PHYSICAL_TO_LOGICAL => {
                // Between the window's view and physical coordinates
                // (D798, Learn: the window's transform). The desktop window
                // is per-monitor aware, so its points do not change
                // (inferred); a point outside the window converts all the
                // same (inferred).
                let at = GuestPtr::<Point>::new(a[2]);
                let p = self.mem.read_pod(at).map_err(|_| BAD_POINTER)?;
                let Desktop { windows, display, .. } = &*ui;
                let view = if a[1] == DESKTOP_HWND { View::Physical } else { window_view(display, windows.get(a[1])?) };
                let (from, to) =
                    if a[0] == sel::LOGICAL_TO_PHYSICAL { (view, View::Physical) } else { (View::Physical, view) };
                let (x, y) = display.topology.point(from, to, p.x, p.y);
                self.mem.write_pod(at, &Point { x, y }).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::ENTER => {
                // Windows runs a window procedure in its window's context
                // (D339).
                let Desktop { windows, display, .. } = &mut *ui;
                let Ok(w) = windows.get(a[1]) else { return Ok(0) };
                let c = window_context(display, w);
                let old = display.thread(tid);
                if old == c {
                    return Ok(0);
                }
                display.threads.insert(tid, c);
                Ok(old.value())
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    // ------------------------------------------------------------ metrics

    /// The DPI and view a metrics call is for.
    fn metrics_at(&self, d: u64, for_dpi: bool) -> (u32, View) {
        let tid = self.caller_tid();
        let ui = lock(&self.windows);
        let ds = &ui.display;
        let c = ds.thread(tid);
        let at = if for_dpi { d as u32 } else { context_dpi(ds, c) };
        (at, ds.view(c))
    }

    fn metrics_call(&self, a: [u64; 12]) -> R {
        let (d, view) = self.metrics_at(a[1], a[2] != 0);
        let ui = lock(&self.windows);
        let s = screen(&ui.display, view);
        let (v, e) = metrics::metric(a[0] as i32, d, &s);
        if e != 0 {
            return Err(e);
        }
        Ok(u64::from(mouse_metric(a[0] as i32, &ui.mouse).unwrap_or(v) as u32))
    }

    /// `[record*, style, menu, ex, dpi, for_dpi]`: the frame's thickness on
    /// each side into the record; user32 grows the RECT itself.
    fn adjust_call(&self, a: [u64; 12]) -> R {
        if a[5] != 0 && a[4] as u32 == 0 {
            return Err(INVALID_PARAMETER);
        }
        let (d, _) = self.metrics_at(a[4], a[5] != 0);
        let [left, top, right, bottom] =
            metrics::frame(a[1] as u32, a[3] as u32, a[2] != 0, d).map(|v| v as i64 as u64);
        self.write_answer(GuestPtr::new(a[0]), &FrameSides { left, top, right, bottom })?;
        Ok(1)
    }

    /// SystemParametersInfo(ForDpi)'s subset (D343): the work area, the
    /// non-client metrics, the icon title font and the icon metrics; the
    /// mouse's settings (D429, D430, D447).
    fn spi_call(&self, a: [u64; 12]) -> R {
        const SPI_GETICONTITLELOGFONT: u64 = 0x1F;
        const SPI_GETNONCLIENTMETRICS: u64 = 0x29;
        const SPI_GETICONMETRICS: u64 = 0x2D;
        const SPI_GETWORKAREA: u64 = 0x30;
        let (action, pv, for_dpi, ansi) = (a[0], a[2], a[5] != 0, a[6] != 0);
        if for_dpi && !matches!(action, SPI_GETICONTITLELOGFONT | SPI_GETNONCLIENTMETRICS | SPI_GETICONMETRICS) {
            return Err(INVALID_PARAMETER);
        }
        let (d, view) = self.metrics_at(a[4], for_dpi);
        let d = if d == 0 { dpi::BASE } else { d };
        if pv == 0 {
            return Err(BAD_POINTER);
        }
        // The mouse's settings (D429, D430; r1 to r4 `spi-*`): Windows'
        // defaults, the runner's table.
        if let Some(v) = mouse_spi(action) {
            let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            self.write(pv, &b)?;
            return Ok(1);
        }
        match action {
            SPI_GETWORKAREA => {
                let ui = lock(&self.windows);
                let w = screen(&ui.display, view).work;
                drop(ui);
                self.write_rect_at(pv, w)?;
                Ok(1)
            }
            SPI_GETNONCLIENTMETRICS => {
                let cb = self.mem.read_u32(pv).map_err(|_| BAD_POINTER)?;
                let full = if ansi { 344 } else { 504 };
                // The size before iPaddedBorderWidth is the only other one
                // taken; any other fails without an error (run r1).
                if cb != full && cb != full - 4 {
                    return Ok(0);
                }
                let n = metrics::nonclient(d);
                let b = if ansi { n.bytes_a(cb) } else { n.bytes_w(cb) };
                self.write(pv, &b)?;
                Ok(1)
            }
            SPI_GETICONTITLELOGFONT => {
                let f = metrics::icon_title_font(d);
                if ansi {
                    self.write(pv, &f.logfont_a())?
                } else {
                    self.write(pv, &f.logfont_w())?
                }
                Ok(1)
            }
            SPI_GETICONMETRICS => {
                let cb = self.mem.read_u32(pv).map_err(|_| BAD_POINTER)?;
                let full = if ansi { 76 } else { 108 };
                if cb != full {
                    return Ok(0);
                }
                let sp = metrics::icon_spacing(d);
                let f = metrics::icon_title_font(d);
                if ansi {
                    let font = LogFontA::read_from(&f.logfont_a()).expect("the structure's bytes");
                    let m = IconMetricsA { cb_size: cb, horz_spacing: sp, vert_spacing: sp, title_wrap: 1, font };
                    self.mem.write_pod(GuestPtr::new(pv), &m).map_err(|_| BAD_POINTER)?;
                } else {
                    let font = LogFontW::read_from(&f.logfont_w()).expect("the structure's bytes");
                    let m = IconMetricsW { cb_size: cb, horz_spacing: sp, vert_spacing: sp, title_wrap: 1, font };
                    self.mem.write_pod(GuestPtr::new(pv), &m).map_err(|_| BAD_POINTER)?;
                }
                Ok(1)
            }
            _ => {
                self.log(&format!("SystemParametersInfo: action {action:#x} not provided (D343)"));
                Err(50)
            }
        }
    }

    // ------------------------------------------------------------ monitors

    fn monitors_call(&self, a: [u64; 12]) -> R {
        let (out, cap, clip) = (a[0], a[1], a[2]);
        let clip = if clip != 0 { Some(self.read_rect_at(clip)?) } else { None };
        let tid = self.caller_tid();
        let ui = lock(&self.windows);
        let ds = &ui.display;
        let view = ds.thread_view(tid);
        let mut list = Vec::new();
        for (m, r) in ds.topology.monitors().iter().zip(ds.topology.rects(view)) {
            let r = match clip {
                Some(c) => r.intersect(&c),
                None => r,
            };
            if r.is_empty() {
                continue;
            }
            list.push((m.handle, r));
        }
        drop(ui);
        let out = GuestPtr::<MonitorEntry>::new(out);
        for (i, &(monitor, r)) in list.iter().enumerate().take(cap as usize) {
            self.write_answer(out.add(i), &MonitorEntry { monitor, rect: abi_rect(r) })?;
        }
        Ok(list.len() as u64)
    }

    fn monitor_info(&self, a: [u64; 12]) -> R {
        let (h, info, ansi, cb) = (a[0], a[1], a[2] != 0, a[3] as u32);
        let ex = if ansi { MonitorInfoExA::SIZE } else { MonitorInfoExW::SIZE } as u32;
        if cb != MonitorInfo::SIZE as u32 && cb != ex {
            return Err(INVALID_PARAMETER);
        }
        let tid = self.caller_tid();
        let ui = lock(&self.windows);
        let ds = &ui.display;
        let view = ds.thread_view(tid);
        let m = ds.topology.get(h).ok_or(INVALID_MONITOR)?;
        let (r, w) = ds.topology.rect_of(h, view).ok_or(INVALID_MONITOR)?;
        let primary = ds.topology.primary().is_some_and(|p| p.handle == h);
        let device = format!(r"\\.\DISPLAY{}", m.device);
        drop(ui);
        let head = MonitorInfo { cb_size: cb, monitor: abi_rect(r), work: abi_rect(w), flags: u32::from(primary) };
        // `cbSize` bytes: the head alone, or with the device name.
        let b = if ansi {
            let mut m = MonitorInfoExA { info: head, ..MonitorInfoExA::default() };
            m.device[..device.len()].copy_from_slice(device.as_bytes());
            to_bytes(&m)
        } else {
            let mut m = MonitorInfoExW { info: head, ..MonitorInfoExW::default() };
            for (d, u) in m.device.iter_mut().zip(device.encode_utf16()) {
                *d = u;
            }
            to_bytes(&m)
        };
        self.write(info, &b[..cb as usize])?;
        Ok(1)
    }

    /// MonitorFromPoint/Rect/Window (run r3): flags above 2 are
    /// ERROR_INVALID_FLAGS; an empty or reversed rectangle is its
    /// top-left point; a NULL window is no window, a bad one
    /// ERROR_INVALID_WINDOW_HANDLE; a minimized window counts at its
    /// restored rectangle.
    fn monitor_from(&self, a: [u64; 12]) -> R {
        let (kind, flags) = (a[0], a[3] as u32);
        if flags > 2 {
            return Err(INVALID_FLAGS);
        }
        let tid = self.caller_tid();
        let rect = if kind == 1 && a[1] != 0 { Some(self.read_rect_at(a[1])?) } else { None };
        let ui = lock(&self.windows);
        let ds = &ui.display;
        let t = &ds.topology;
        let view = ds.thread_view(tid);
        let found = match kind {
            0 => t.from_point(view, a[1] as i32, a[2] as i32, flags),
            1 => {
                let r = rect.unwrap_or_default();
                let r = Rect::new(r.left.min(r.right), r.top.min(r.bottom), r.left.max(r.right), r.top.max(r.bottom));
                if r.is_empty() { t.from_point(view, r.left, r.top, flags) } else { t.from_rect(view, &r, flags) }
            }
            _ => {
                let hwnd = a[1];
                if hwnd == DESKTOP_HWND {
                    t.primary().map(|m| m.handle)
                } else if hwnd == 0 {
                    if flags == topology::DEFAULTTONULL { None } else { t.primary().map(|m| m.handle) }
                } else {
                    let w = ui.windows.get(hwnd)?;
                    let wv = window_view(ds, w);
                    let r = if w.geo.state == ShowState::Minimized { w.geo.normal } else { w.geo.rect };
                    t.from_rect(wv, &r, flags)
                }
            }
        };
        Ok(found.unwrap_or(0))
    }

    /// `[hmonitor, type, ...]`: the value is `HRESULT << 32 | value`.
    fn monitor_dpi(&self, a: [u64; 12]) -> R {
        let ui = lock(&self.windows);
        let t = &ui.display.topology;
        let factor = |dpi: u32| -> u64 {
            // DEVICE_SCALE_FACTOR: the nearest of Windows' values.
            const F: [u32; 16] = [100, 120, 125, 140, 150, 160, 175, 180, 200, 225, 250, 300, 350, 400, 450, 500];
            let pct = dpi * 100 / dpi::BASE;
            u64::from(*F.iter().min_by_key(|f| f.abs_diff(pct)).expect("factors"))
        };
        match a[1] {
            // GetScaleFactorForMonitor: S_OK and 100 even for a bad monitor (run r2).
            100 => Ok(t.get(a[0]).map_or(100, |m| factor(m.dpi))),
            101 => Ok(factor(t.primary_dpi())),
            ty => {
                let Some(m) = t.get(a[0]) else { return Ok(0x8007_0006u64 << 32) };
                Ok(match ty {
                    0 | 1 => u64::from(m.dpi),
                    // The raw DPI needs the output's physical size, which
                    // minwine does not take from the scale (run r2: a display
                    // without one answers ERROR_NOT_SUPPORTED).
                    2 => 0x8007_0032u64 << 32,
                    _ => 0x8007_00A0u64 << 32 | 0xFFFF_FFFF,
                })
            }
        }
    }

    /// A device name argument: `None` (the primary) or a monitor's device
    /// number; `Err` for a name minwine does not know.
    fn device_arg(&self, name: u64, ansi: bool) -> std::result::Result<Option<u32>, u32> {
        if name == 0 {
            return Ok(None);
        }
        let s = if ansi {
            let mut v = Vec::new();
            for i in 0..64u64 {
                let c = self.mem.read_vec(name + i, 1).map_err(|_| BAD_POINTER)?[0];
                if c == 0 {
                    break;
                }
                v.push(c);
            }
            String::from_utf8_lossy(&v).into_owned()
        } else {
            nt_layer::windows::wide(&*self.mem, name)?
        };
        let lower = s.to_ascii_lowercase();
        let n = lower.strip_prefix(r"\\.\display").and_then(|n| n.parse::<u32>().ok()).ok_or(0u32)?;
        Ok(Some(n))
    }

    /// EnumDisplayDevices (run r3): adapters `\\.\DISPLAYn` (primary first,
    /// ATTACHED_TO_DESKTOP and PRIMARY_DEVICE), each with one monitor
    /// `\\.\DISPLAYn\Monitor0` (ACTIVE and ATTACHED).
    fn display_device(&self, a: [u64; 12]) -> R {
        let (name, index, out, ansi) = (a[0], a[1] as u32, a[2], a[4] != 0);
        let dev = self.device_arg(name, ansi).map_err(|_| 0u32)?;
        let ui = lock(&self.windows);
        let t = &ui.display.topology;
        let mut devices: Vec<_> = t.monitors().iter().collect();
        devices.sort_by_key(|m| m.device);
        let primary = t.primary().map(|m| m.handle);
        let mut id = String::new();
        let (dname, string, flags) = match dev {
            None => {
                let Some(m) = devices.get(index as usize) else { return Ok(0) };
                let f = 1 | if Some(m.handle) == primary { 4 } else { 0 };
                (format!(r"\\.\DISPLAY{}", m.device), "minwine Wayland display".to_string(), f)
            }
            Some(n) => {
                let Some(m) = t.by_device(n) else { return Ok(0) };
                if index != 0 {
                    return Ok(0);
                }
                let position = devices.iter().position(|d| d.device == n).unwrap_or(0) as u32;
                id = monitor_device_id(&monitor_instance(m), a[3] & 1 != 0, position);
                (format!(r"\\.\DISPLAY{n}\Monitor0"), m.output.name.clone(), 3)
            }
        };
        drop(ui);
        let cb = self
            .mem
            .read_pod(field!(GuestPtr::<DisplayDeviceW>::new(out), DisplayDeviceW.cb))
            .map_err(|_| BAD_POINTER)?;
        // Each string at most one unit short of its field, NUL-padded.
        fn text<T: Copy>(to: &mut [T], from: impl Iterator<Item = T>) {
            let n = to.len() - 1;
            for (d, u) in to[..n].iter_mut().zip(from) {
                *d = u;
            }
        }
        let b = if ansi {
            let mut d = DisplayDeviceA { cb, state_flags: flags as u32, ..DisplayDeviceA::default() };
            text(&mut d.device_name, dname.bytes());
            text(&mut d.device_string, string.bytes());
            text(&mut d.device_id, id.bytes());
            to_bytes(&d)
        } else {
            let mut d = DisplayDeviceW { cb, state_flags: flags as u32, ..DisplayDeviceW::default() };
            text(&mut d.device_name, dname.encode_utf16());
            text(&mut d.device_string, string.encode_utf16());
            text(&mut d.device_id, id.encode_utf16());
            to_bytes(&d)
        };
        // A small cb is taken (run r3, device-small-cb): write what fits.
        let n = (cb as usize).clamp(4, b.len());
        self.write(out, &b[..n])?;
        Ok(1)
    }

    /// `[index, out*]`: the `index`th monitor device's record (D825). A
    /// monitor on a host connector has the host's EDID ids and name and
    /// its device instance; one without (a headless output) is a
    /// `Default_Monitor` with no EDID. `connectorInstance` counts the
    /// monitors of one output technology from 1 when there are several,
    /// else is 0 (Learn).
    fn monitor_device(&self, a: [u64; 12]) -> R {
        use crate::display_devices as dd;
        use nt_types::window::monitor_device as md;
        let (index, out) = (a[0] as usize, a[1]);
        let ui = lock(&self.windows);
        let mut devices: Vec<&topology::Monitor> = ui.display.topology.monitors().iter().collect();
        devices.sort_by_key(|m| m.device);
        let Some(m) = devices.get(index) else { return Ok(0) };
        let tech = |m: &topology::Monitor| m.output.connector.as_deref().map_or(0xFFFF_FFFF, dd::technology);
        let technology = tech(m);
        let same: Vec<u32> = devices.iter().filter(|d| tech(d) == technology).map(|d| d.device).collect();
        let connector_instance =
            if same.len() > 1 { same.iter().position(|&d| d == m.device).map_or(0, |p| p as u32 + 1) } else { 0 };
        let instance = monitor_instance(m);
        let edid = m.output.edid.as_ref();
        let mut flags = 0;
        let (manufacturer, product) = edid.map_or((0, 0), |e| (e.manufacturer_id, e.product));
        if edid.is_some() {
            flags |= md::EDID_IDS_VALID;
        }
        let name = edid.and_then(|e| e.name.clone()).unwrap_or_default();
        if !name.is_empty() {
            flags |= md::FRIENDLY_NAME_FROM_EDID;
        }
        let number = m.device;
        drop(ui);
        let mut b = vec![0u8; md::SIZE];
        b[md::NUMBER..md::NUMBER + 4].copy_from_slice(&number.to_le_bytes());
        b[md::TECHNOLOGY..md::TECHNOLOGY + 4].copy_from_slice(&technology.to_le_bytes());
        b[md::FLAGS..md::FLAGS + 4].copy_from_slice(&flags.to_le_bytes());
        b[md::MANUFACTURER..md::MANUFACTURER + 2].copy_from_slice(&manufacturer.to_le_bytes());
        b[md::PRODUCT..md::PRODUCT + 2].copy_from_slice(&product.to_le_bytes());
        b[md::CONNECTOR_INSTANCE..md::CONNECTOR_INSTANCE + 4].copy_from_slice(&connector_instance.to_le_bytes());
        for (i, u) in name.encode_utf16().take(63).enumerate() {
            b[md::NAME + 2 * i..md::NAME + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
        for (i, u) in instance.encode_utf16().take(127).enumerate() {
            b[md::INSTANCE + 2 * i..md::INSTANCE + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
        self.write(out, &b)?;
        Ok(1)
    }

    /// [`op::ADAPTER`] (D849): the `index`th display adapter in adapter
    /// LUID order, as `vulkan-1.dll` numbers the cards (`wsi`'s
    /// `adapter_luid`): the card driving the primary monitor first. The
    /// display adapter's sources are the monitors minwine shows. Called
    /// before the thread gets a message queue (`window_call`).
    pub(crate) fn adapter(&self, a: [u64; 12]) -> R {
        use crate::display_devices as dd;
        use nt_types::abi::Plain;
        use nt_types::window::{ADAPTER_BOOT_VGA, AdapterRecord};
        let (index, out) = (a[0] as usize, a[1]);
        let (connector, monitors) = {
            let ui = lock(&self.windows);
            let t = &ui.display.topology;
            (t.primary().and_then(|m| m.output.connector.clone()), t.monitors().len() as u32)
        };
        let display = connector.as_deref().and_then(dd::card_of);
        let Some((luid, card)) = dd::adapters(display).into_iter().nth(index) else { return Ok(0) };
        let record = AdapterRecord {
            luid,
            bus: u32::from(card.bus),
            slot: u32::from(card.slot),
            function: u32::from(card.function),
            vendor: card.vendor,
            device: card.device,
            class: card.class,
            flags: if card.boot_vga { ADAPTER_BOOT_VGA } else { 0 },
            sources: if luid == nt_types::window::ADAPTER_LUID { monitors } else { 0 },
            // D1021: what amdgpu says of an AMD card, 0 when unknown.
            amd_family: card.amdgpu.map_or(0, |(f, _)| f),
            amd_revision: card.amdgpu.map_or(0, |(_, r)| r),
            _pad: 0,
        };
        let mut b = [0u8; AdapterRecord::SIZE];
        record.write_to(&mut b);
        self.write(out, &b)?;
        Ok(1)
    }

    /// The DEVMODEW (or DEVMODEA) bytes of a mode (run r2, enum-*): up to
    /// `dmDisplayFrequency`, and the W form's last 32 bytes for the Ex call.
    fn devmode(m: Mode, pos: (i32, i32), current: bool, ex: bool, ansi: bool) -> Vec<u8> {
        let name = if current { "CDD" } else { "cdd" };
        let size: u16 = match (ansi, ex) {
            (true, _) => 124,
            (false, false) => 188,
            (false, true) => DevModeW::SIZE as u16,
        };
        let fields: u32 = if current { 0x207C_00A0 } else { 0x007C_0080 };
        let (px, py) = if current { pos } else { (0, 0) };
        let position = Point { x: px, y: py };
        let mut b = if ansi {
            let mut d = DevModeA {
                spec_version: 0x0401,
                size,
                fields,
                position,
                bits_per_pel: m.bpp,
                pels_width: m.width as u32,
                pels_height: m.height as u32,
                display_frequency: m.hz,
                ..DevModeA::default()
            };
            d.device_name[..name.len()].copy_from_slice(name.as_bytes());
            to_bytes(&d)
        } else {
            let mut d = DevModeW {
                spec_version: 0x0401,
                size,
                fields,
                position,
                bits_per_pel: m.bpp,
                pels_width: m.width as u32,
                pels_height: m.height as u32,
                display_frequency: m.hz,
                ..DevModeW::default()
            };
            for (c, u) in d.device_name.iter_mut().zip(name.encode_utf16()) {
                *c = u;
            }
            to_bytes(&d)
        };
        b.truncate(usize::from(size));
        b
    }

    fn display_settings(&self, a: [u64; 12]) -> R {
        const ENUM_CURRENT: u32 = 0xFFFF_FFFF;
        const ENUM_REGISTRY: u32 = 0xFFFF_FFFE;
        let (name, mode, out, ex, ansi) = (a[0], a[1] as u32, a[2], a[4] != 0, a[5] != 0);
        let Ok(dev) = self.device_arg(name, ansi) else { return Ok(0) };
        let ui = lock(&self.windows);
        let t = &ui.display.topology;
        let m = match dev {
            None => t.primary(),
            Some(n) => t.by_device(n),
        };
        let Some(m) = m.cloned() else { return Ok(0) };
        let pos = t.rect_of(m.handle, View::Physical).map_or((0, 0), |(r, _)| (r.left, r.top));
        drop(ui);
        let (md, current) = match mode {
            ENUM_CURRENT => (m.mode(), true),
            ENUM_REGISTRY => (m.native(), true),
            i => match m.modes().get(i as usize) {
                Some(x) => (*x, false),
                None => return Ok(0),
            },
        };
        self.write(out, &Self::devmode(md, pos, current, ex, ansi))?;
        Ok(1)
    }

    /// ChangeDisplaySettings(Ex) (D342, run r2): the mode is emulated for
    /// this process (the monitor looks that size) and the output never
    /// changes; the registry mode stays the output's.
    fn change_display(&self, a: [u64; 12]) -> R {
        const DISP_CHANGE_FAILED: i64 = -1;
        const DISP_CHANGE_BADMODE: i64 = -2;
        const DISP_CHANGE_BADPARAM: i64 = -5;
        const CDS_TEST: u32 = 2;
        const CDS_KNOWN: u32 = 0x7000_003F;
        let (name, dm, hwnd, flags, ansi) = (a[0], a[1], a[2], a[3] as u32, a[5] != 0);
        crate::window_trace::trace_window!(
            "change-display name {name:#x} devmode {dm:#x} hwnd {hwnd:#x} flags {flags:#x} ex {}",
            a[4]
        );
        let r = |v: i64| Ok(v as u64);
        // Unknown flags: DISP_CHANGE_FAILED with ERROR_INVALID_PARAMETER
        // (user32 turns this error into -1, run r2 cds-allflags).
        let _ = DISP_CHANGE_FAILED;
        if flags & !(CDS_KNOWN | 0x300) != 0 {
            return Err(INVALID_PARAMETER);
        }
        if flags & 0x300 != 0 || hwnd != 0 {
            return r(DISP_CHANGE_BADPARAM);
        }
        let Ok(dev) = self.device_arg(name, ansi) else { return r(DISP_CHANGE_BADPARAM) };
        let mut ui = lock(&self.windows);
        let t = &ui.display.topology;
        let Some(m) = (match dev {
            None => t.primary(),
            Some(n) => t.by_device(n),
        })
        .cloned() else {
            return r(DISP_CHANGE_BADPARAM);
        };
        let target = if dm == 0 {
            None
        } else {
            drop(ui);
            // DEVMODEW/A up to dmDisplayFrequency, read alone (a shorter
            // structure is a bad mode; the ICM fields after it are not
            // read).
            let (size, fields, bpp, width, height, freq, need) = if ansi {
                let need = offset_of!(DevModeA, display_frequency) + 4;
                let mut b = self.mem.read_vec(dm, need).map_err(|_| BAD_POINTER)?;
                b.resize(DevModeA::SIZE, 0);
                let d = DevModeA::read_from(&b).expect("the structure's bytes");
                (d.size, d.fields, d.bits_per_pel, d.pels_width, d.pels_height, d.display_frequency, need)
            } else {
                let need = offset_of!(DevModeW, display_frequency) + 4;
                let mut b = self.mem.read_vec(dm, need).map_err(|_| BAD_POINTER)?;
                b.resize(DevModeW::SIZE, 0);
                let d = DevModeW::read_from(&b).expect("the structure's bytes");
                (d.size, d.fields, d.bits_per_pel, d.pels_width, d.pels_height, d.display_frequency, need)
            };
            if usize::from(size) < need {
                return r(DISP_CHANGE_BADMODE);
            }
            let cur = m.mode();
            let mut want = cur;
            if fields & 0x40000 != 0 {
                want.bpp = bpp;
            }
            if fields & 0x80000 != 0 {
                want.width = width as i32;
            }
            if fields & 0x100000 != 0 {
                want.height = height as i32;
            }
            let freq = if fields & 0x400000 != 0 { freq } else { 0 };
            let found = m.modes().into_iter().find(|x| {
                x.bpp == want.bpp && x.width == want.width && x.height == want.height && (freq <= 1 || x.hz == freq)
            });
            let Some(found) = found else { return r(DISP_CHANGE_BADMODE) };
            ui = lock(&self.windows);
            Some(found)
        };
        if flags & CDS_TEST != 0 {
            return r(0);
        }
        let now = self.now_ms();
        let mut natives = Vec::new();
        if ui.display.topology.emulate(m.handle, target) {
            let mode = ui.display.topology.get(m.handle).map(|x| x.mode()).unwrap_or(m.native());
            let lp = (mode.width as u32 & 0xFFFF) | ((mode.height as u32 & 0xFFFF) << 16);
            for (h, _) in ui.windows.all_windows() {
                queue_private(&mut ui, h, WM_DISPLAYCHANGE, u64::from(mode.bpp), u64::from(lp), now);
                // A window that covers the monitor in the new mode is
                // fullscreen in it (D1205). One that no longer does stays as
                // it is until the program moves or sizes it, which a program
                // that changes the mode does next.
                let Desktop { windows, display, .. } = &mut *ui;
                let Ok(w) = windows.get_mut(h) else { continue };
                let Some(on) = covered_monitor(display, w) else { continue };
                let mut native = Native { hwnd: h, ..Native::default() };
                if record_fullscreen(display, w, Some(on), &mut native) {
                    crate::paint::set_fit(&self.frames, h, native.fullscreen_mode.is_some());
                    natives.push(native);
                }
            }
        }
        drop(ui);
        if !natives.is_empty() {
            for native in natives {
                self.apply_native(native);
            }
            self.sync_pointer();
        }
        r(0)
    }

    // ------------------------------------------------------------ geometry queries

    /// Window `hwnd`'s rectangle in the calling thread's view.
    pub(crate) fn rect_for_caller(&self, ui: &Desktop, tid: u32, hwnd: u64) -> std::result::Result<Rect, u32> {
        let ds = &ui.display;
        let view = ds.thread_view(tid);
        if hwnd == DESKTOP_HWND {
            return Ok(ds.topology.primary().and_then(|m| ds.topology.rect_of(m.handle, view)).unwrap_or_default().0);
        }
        let w = ui.windows.get(hwnd)?;
        let wv = window_view(ds, w);
        if w.geo.state == ShowState::Minimized && w.parent == 0 {
            return Ok(w.geo.rect);
        }
        // A child's rectangle is in its parent's client coordinates; on the
        // screen it is offset by its ancestors' (D366).
        let r = if w.parent != 0 { ui.windows.screen_rect(hwnd)? } else { w.geo.rect };
        Ok(ds.topology.rect(wv, view, &r))
    }

    /// The client rectangle's top-left in screen coordinates of the
    /// calling thread's view (the desktop and 0: the origin).
    pub(crate) fn client_origin(&self, ui: &Desktop, tid: u32, hwnd: u64) -> std::result::Result<(i32, i32), u32> {
        if hwnd == 0 || hwnd == DESKTOP_HWND {
            return Ok((0, 0));
        }
        let ds = &ui.display;
        let w = ui.windows.get(hwnd)?;
        let c = if w.parent != 0 { ui.windows.screen_client(hwnd)? } else { w.geo.client_screen() };
        if w.geo.state == ShowState::Minimized && w.parent == 0 {
            return Ok((c.left, c.top));
        }
        Ok(ds.topology.point(window_view(ds, w), ds.thread_view(tid), c.left, c.top))
    }

    fn window_rect(&self, a: [u64; 12]) -> R {
        let tid = self.caller_tid();
        let r = {
            let ui = lock(&self.windows);
            self.rect_for_caller(&ui, tid, a[0])?
        };
        self.write_rect_at(a[1], r)?;
        Ok(1)
    }

    /// The client size in the calling thread's view (GetClientRect).
    pub(crate) fn client_size_for_caller(&self, hwnd: u64) -> std::result::Result<(i32, i32), u32> {
        self.display_ready();
        let tid = self.caller_tid();
        let ui = lock(&self.windows);
        let ds = &ui.display;
        if hwnd == DESKTOP_HWND {
            let r = self.rect_for_caller(&ui, tid, hwnd)?;
            return Ok((r.width(), r.height()));
        }
        let w = ui.windows.get(hwnd)?;
        let (cw, ch) = (w.geo.client.width().max(0), w.geo.client.height().max(0));
        let (wv, cv) = (window_view(ds, w), ds.thread_view(tid));
        if wv == cv {
            return Ok((cw, ch));
        }
        Ok(ds.topology.size(window_monitor(ds, w), wv, cv, cw, ch))
    }

    /// MapWindowPoints: the value is LOWORD the x offset, HIWORD the y
    /// offset (run r2, map-*).
    fn map_points(&self, a: [u64; 12]) -> R {
        let tid = self.caller_tid();
        let (from, to, pts, count) = (a[0], a[1], a[2], a[3] as u32);
        let (fx, fy, tx, ty) = {
            let ui = lock(&self.windows);
            let (fx, fy) = self.client_origin(&ui, tid, from)?;
            let (tx, ty) = self.client_origin(&ui, tid, to)?;
            (fx, fy, tx, ty)
        };
        let (dx, dy) = (fx - tx, fy - ty);
        for i in 0..count.min(0x1_0000) as usize {
            let at = GuestPtr::<Point>::new(pts).add(i);
            let (x, y) = (field!(at, Point.x), field!(at, Point.y));
            let vx = self.mem.read_pod(x).map_err(|_| BAD_POINTER)?;
            let vy = self.mem.read_pod(y).map_err(|_| BAD_POINTER)?;
            self.mem.write_pod(x, &vx.wrapping_add(dx)).map_err(|_| BAD_POINTER)?;
            self.mem.write_pod(y, &vy.wrapping_add(dy)).map_err(|_| BAD_POINTER)?;
        }
        Ok(u64::from((dx as u32 & 0xFFFF) | ((dy as u32 & 0xFFFF) << 16)))
    }

    fn window_state(&self, a: [u64; 12]) -> R {
        if a[0] == DESKTOP_HWND {
            return Ok(0);
        }
        let ui = lock(&self.windows);
        let w = ui.windows.get(a[0])?;
        Ok(u64::from(match a[1] {
            0 => w.geo.state == ShowState::Minimized,
            _ => w.geo.state == ShowState::Maximized,
        }))
    }

    // ------------------------------------------------------------ SetWindowPos

    fn read_windowpos(&self, at: u64) -> std::result::Result<(u64, u64, Rect, u32), u32> {
        let p = self.mem.read_pod(GuestPtr::<WindowPos>::new(at)).map_err(|_| BAD_POINTER)?;
        Ok((p.hwnd, p.hwnd_insert_after, Rect::sized(p.x, p.y, p.cx, p.cy), p.flags))
    }

    fn write_windowpos(&self, at: u64, hwnd: u64, after: u64, r: Rect, flags: u32) -> std::result::Result<(), u32> {
        let p = WindowPos {
            hwnd,
            hwnd_insert_after: after,
            x: r.left,
            y: r.top,
            cx: r.width(),
            cy: r.height(),
            flags,
            _pad0: Default::default(),
        };
        self.mem.write_pod(GuestPtr::new(at), &p).map_err(|_| BAD_POINTER)
    }

    /// `[hwnd, after, x, y, cx, cy, flags, WINDOWPOS*, source]`.
    fn pos_begin(&self, a: [u64; 12]) -> R {
        let (hwnd, after, flags) = (a[0], a[1], a[6] as u32);
        if hwnd == DESKTOP_HWND {
            return Ok(0);
        }
        let mut a = a;
        if a[8] & pos::FROM_COMPOSITOR != 0 {
            if flags & SWP_NOSIZE != 0 {
                // Stale compositor move (`private::GEOMETRY`): drop if the
                // window is hidden, minimized, fullscreen, or already on its
                // monitor (for example, the program moved or fullscreened it
                // before this notify ran).
                let ui = lock(&self.windows);
                let w = ui.windows.get(hwnd)?;
                if !w.visible || w.geo.state == ShowState::Minimized || w.geo.fullscreen {
                    return Ok(0);
                }
                let view = window_view(&ui.display, w);
                if ui.display.topology.from_rect(view, &w.geo.rect, topology::DEFAULTTONULL) == Some(w.geo.monitor) {
                    return Ok(0);
                }
            } else {
                // The compositor's report may be stale by now: take its size as
                // it is (D341), and drop the work when the client already has it.
                let Some((lw, lh, pw, ph, _)) = self.native_place(hwnd) else { return Ok(0) };
                let now = self.now_ms();
                let mut ui = lock(&self.windows);
                let w = ui.windows.get_mut(hwnd)?;
                if w.geo.state == ShowState::Minimized || w.geo.fullscreen {
                    return Ok(0);
                }
                // The compositor's late answer to a size the program has
                // since replaced: the window goes to the last one (D1205).
                if w.geo.late_answer((lw, lh), now) {
                    let (width, height, _) = logical_request(&ui.display, ui.windows.get(hwnd)?);
                    ui.windows.get_mut(hwnd)?.geo.ask_size((width, height));
                    drop(ui);
                    self.video(Video::Resize { id: hwnd, width, height });
                    return Ok(0);
                }
                let (cw, ch) = client_from_compositor(&ui.display, ui.windows.get(hwnd)?, lw, lh, pw, ph);
                let w = ui.windows.get_mut(hwnd)?;
                w.geo.asked = (lw, lh);
                if (cw, ch) == (w.geo.client.width(), w.geo.client.height()) && a[6] as u32 & SWP_NOMOVE != 0 {
                    return Ok(0);
                }
                let r = w.geo.rect;
                a[4] = (cw + r.width() - w.geo.client.width()) as i64 as u64;
                a[5] = (ch + r.height() - w.geo.client.height()) as i64 as u64;
            }
        }
        let tid = self.caller_tid();
        let mut ui = lock(&self.windows);
        let w = ui.windows.get(hwnd)?;
        if flags & !SWP_VALID != 0 {
            return Err(INVALID_FLAGS);
        }
        if w.owner.tid != tid {
            // Another thread's window: user32 sends the call to it.
            return Ok(256);
        }
        // The arguments are in the caller's view; the window keeps its own.
        let ds = &ui.display;
        let (wv, cv) = (window_view(ds, w), ds.thread_view(tid));
        // Negative sizes are 0 before WM_WINDOWPOSCHANGING (run r2, spw-trace-negative).
        let (x, y, cx, cy) = (a[2] as i32, a[3] as i32, (a[4] as i32).max(0), (a[5] as i32).max(0));
        // A child's coordinates are its parent's client's (D366): no view change.
        let r = if wv == cv || flags & SWP_STATECHANGED != 0 || w.parent != 0 {
            Rect::sized(x, y, cx, cy)
        } else {
            let mon = window_monitor(ds, w);
            let (px, py) = ds.topology.point(cv, wv, x, y);
            let (pw, ph) = ds.topology.size(mon, cv, wv, cx, cy);
            Rect::sized(px, py, pw, ph)
        };
        let p = PendingPos {
            from_compositor: a[8] & pos::FROM_COMPOSITOR != 0,
            from_show: a[8] & pos::FROM_SHOW != 0,
            old_rect: w.geo.rect,
            old_client: w.geo.client,
            old_visible: w.visible,
            rect: w.geo.rect,
            flags,
            state: w.geo.pending.and_then(|p| p.state),
            old_state: w.geo.state,
        };
        ui.windows.get_mut(hwnd)?.geo.pending = Some(p);
        drop(ui);
        self.write_windowpos(a[7], hwnd, after, r, flags)?;
        Ok(if flags & SWP_NOSENDCHANGING != 0 { 0 } else { pos::CHANGING } | pos::CHANGED)
    }

    /// `[hwnd, MINMAXINFO*]`.
    fn pos_minmax(&self, a: [u64; 12]) -> R {
        let (mm, sends) = {
            let ui = lock(&self.windows);
            let w = ui.windows.get(a[0])?;
            (default_minmax(&ui.display, w), gets_minmax(w.style))
        };
        self.mem.write_pod(GuestPtr::new(a[1]), &minmax_struct(&mm)).map_err(|_| BAD_POINTER)?;
        Ok(u64::from(sends))
    }

    fn read_minmax(&self, at: u64) -> std::result::Result<[i32; 10], u32> {
        let m = self.mem.read_pod(GuestPtr::<MinMaxInfo>::new(at)).map_err(|_| BAD_POINTER)?;
        Ok(minmax_array(&m))
    }

    /// `[WINDOWPOS*, MINMAXINFO* or 0, NCCALCSIZE_PARAMS*]`.
    fn pos_calc(&self, a: [u64; 12]) -> R {
        let (hwnd, _after, r, flags) = self.read_windowpos(a[0])?;
        let mm = if a[1] != 0 { Some(self.read_minmax(a[1])?) } else { None };
        let mut ui = lock(&self.windows);
        let default = default_minmax(&ui.display, ui.windows.get(hwnd)?);
        // A top-level window's z-order move is a change (M9 Task 26, D366;
        // run r3 act-swp-top-a-trace: WM_WINDOWPOSCHANGED 0x1803 after it).
        let z_changes = flags & (SWP_NOZORDER | SWP_HIDEWINDOW) == 0 && ui.windows.would_place(hwnd, _after);
        let w = ui.windows.get_mut(hwnd)?;
        let Some(mut p) = w.geo.pending else { return Ok(pos::DONE) };
        let mut nr = w.geo.rect;
        if flags & SWP_NOMOVE == 0 {
            nr = Rect::sized(r.left, r.top, nr.width(), nr.height());
        }
        if flags & SWP_NOSIZE == 0 {
            let (mut cx, mut cy) = (r.width().max(0), r.height().max(0));
            // The track sizes bound a window that is not being minimized
            // (run r2: a minimized window is 160 by 28 whatever they say).
            if let Some(mut m) = mm
                && p.state != Some(ShowState::Minimized)
            {
                if p.from_compositor {
                    unbound_by_default(&mut m, &default);
                }
                cx = cx.clamp(m[6].min(m[8]), m[8].max(m[6]));
                cy = cy.clamp(m[7].min(m[9]), m[9].max(m[7]));
            }
            nr = Rect::sized(nr.left, nr.top, cx, cy);
        }
        // A minimized window keeps its place until its state changes; it is
        // minimized at -32000. A child is in its parent, where it can be moved
        // (D1314).
        let child = w.style & WS_CHILD != 0 && w.parent != 0;
        if w.geo.state == ShowState::Minimized && flags & SWP_STATECHANGED == 0 {
            let old = w.geo.rect;
            nr = if child { Rect::sized(nr.left, nr.top, old.width(), old.height()) } else { old };
        }
        if p.state == Some(ShowState::Minimized) && !child {
            nr = Rect::sized(ICONIC.0, ICONIC.1, nr.width(), nr.height());
        }
        let shows = flags & SWP_SHOWWINDOW != 0 && !w.visible;
        let hides = flags & SWP_HIDEWINDOW != 0 && w.visible;
        let topmost = if flags & SWP_NOZORDER != 0 {
            None
        } else {
            match _after {
                0xFFFF_FFFF_FFFF_FFFF => Some(true),
                0xFFFF_FFFF_FFFF_FFFE => Some(false),
                _ => None,
            }
        };
        let topmost_changes = topmost.is_some_and(|t| t != (w.ex_style & WS_EX_TOPMOST != 0));
        let sized = nr.width() != w.geo.rect.width() || nr.height() != w.geo.rect.height();
        let changes = nr != w.geo.rect
            || w.geo.reparented
            || flags & (SWP_FRAMECHANGED | SWP_STATECHANGED) != 0
            || shows
            || hides
            || topmost_changes
            || z_changes;
        if !changes {
            w.geo.pending = None;
            return Ok(pos::DONE);
        }
        if let Some(t) = topmost {
            if t {
                w.ex_style |= WS_EX_TOPMOST;
            } else {
                w.ex_style &= !WS_EX_TOPMOST;
            }
        }
        p.rect = nr;
        p.flags = flags;
        w.geo.pending = Some(p);
        if sized || flags & SWP_FRAMECHANGED != 0 {
            // NCCALCSIZE_PARAMS: the new window rectangle, the old one and
            // the old client rectangle, then the WINDOWPOS.
            let old = w.geo.rect;
            let oc = w.geo.client_screen();
            drop(ui);
            let p = NcCalcSizeParams { rgrc: [abi_rect(nr), abi_rect(old), abi_rect(oc)], lppos: a[0] };
            self.mem.write_pod(GuestPtr::new(a[2]), &p).map_err(|_| BAD_POINTER)?;
            return Ok(pos::NCCALC);
        }
        Ok(0)
    }

    /// `[WINDOWPOS*, NCCALCSIZE_PARAMS* or 0]`: apply.
    fn pos_commit(&self, a: [u64; 12]) -> R {
        let (hwnd, after, _, _) = self.read_windowpos(a[0])?;
        let client = if a[1] != 0 { Some(self.read_rect_at(a[1])?) } else { None };
        let now = self.now_ms();
        let (bits, final_flags, final_rect, native) = {
            let mut ui = lock(&self.windows);
            let class_style = {
                let w = ui.windows.get(hwnd)?;
                ui.windows.class(w.class).map_or(0, |c| c.style)
            };
            let Desktop { windows, display, queues, input, menus, .. } = &mut *ui;
            // The z-order move (M9 Task 26, D366).
            let pending_flags = windows.get(hwnd)?.geo.pending.map_or(SWP_NOZORDER, |p| p.flags);
            let orders = pending_flags & (SWP_NOZORDER | SWP_HIDEWINDOW) == 0;
            let was = if orders { windows.child_place(hwnd) } else { None };
            let moved = orders && windows.place(hwnd, after);
            let w = windows.get_mut(hwnd)?;
            let Some(p) = w.geo.pending.take() else { return Ok(0) };
            let flags = p.flags;
            let nr = p.rect;
            // The client: WM_NCCALCSIZE's answer, or where it was in the window.
            let nc = match client {
                Some(c) => {
                    let c = c.offset(-nr.left, -nr.top);
                    Rect::new(c.left, c.top, c.right.max(c.left), c.bottom.max(c.top))
                }
                None => w.geo.client,
            };
            let old_client_screen = p.old_client.offset(p.old_rect.left, p.old_rect.top);
            let p = PendingPos { old_state: w.geo.state, ..p };
            w.geo.rect = nr;
            w.geo.client = nc;
            if let Some(s) = p.state {
                w.geo.state = s;
            }
            w.geo.bar = bar_of(display, menus, w);
            w.geo.scroll = scroll_of(display, w);
            let to_bottom = p.state == Some(ShowState::Minimized) && p.old_state != ShowState::Minimized;
            match w.geo.state {
                ShowState::Minimized if w.style & WS_CHILD != 0 && w.parent != 0 => {
                    w.geo.min_pos = (nr.left, nr.top);
                }
                ShowState::Minimized => w.geo.min_pos = ICONIC,
                ShowState::Normal => w.geo.normal = nr,
                ShowState::Maximized => {}
            }
            let mut native = Native { hwnd, ..Native::default() };
            let was_visible = w.visible;
            if flags & SWP_SHOWWINDOW != 0 && !was_visible {
                w.visible = true;
                w.style |= WS_VISIBLE;
                native.show = Some(true);
                native.activate = flags & SWP_NOACTIVATE == 0;
                if !native.activate {
                    input.shown_quietly(hwnd, now);
                } else if input.native {
                    // SDL asks the compositor to focus a window it shows.
                    input.asked_focus(hwnd, now);
                    input.native_window = hwnd;
                }
                w.geo.settling = 8;
            } else if flags & SWP_HIDEWINDOW != 0 && was_visible {
                w.visible = false;
                w.style &= !WS_VISIBLE;
                w.validate_all();
                w.internal = false;
                w.frame = false;
                native.show = Some(false);
            }
            // The client's size and the paint it needs (D336).
            let (cw, ch) = (nc.width(), nc.height());
            let resized = (cw, ch) != (p.old_client.width(), p.old_client.height());
            let mut kick = false;
            if resized {
                kick |= w.resized(cw, ch, class_style);
            } else {
                w.width = cw;
                w.height = ch;
            }
            let redraw = w.visible && flags & SWP_NOREDRAW == 0;
            if !redraw {
                w.validate_all();
            }
            // SWP_NOCOPYBITS: none of the old client is kept (run r2,
            // spw-update-nocopybits).
            if redraw && resized && flags & 0x100 != 0 {
                kick |= w.invalidate(None, true);
            }
            // A visible window whose frame changes (sized, framed anew, or
            // moved while maximized) gets WM_NCPAINT and WM_ERASEBKGND over
            // its client; the area gained stays invalid (D336; run r2:
            // spw-trace-*, spw-update-*).
            let sized = (nr.width(), nr.height()) != (p.old_rect.width(), p.old_rect.height());
            let moved_max = w.geo.state == ShowState::Maximized && nr != p.old_rect;
            let iconic = w.geo.state == ShowState::Minimized;
            let mut erased = false;
            if redraw && !iconic && (sized || flags & SWP_FRAMECHANGED != 0 || moved_max) {
                w.geo.erase_once = true;
                w.frame = true;
                erased = true;
            }
            let shown = native.show == Some(true);
            if shown {
                kick |= w.invalidate(None, true);
            }
            if redraw && shown && w.geo.state != ShowState::Minimized {
                w.frame = true;
            }
            // A child's frame and background wait for its WM_PAINT; its
            // parent's area under it is erased now (M9 Task 26, run r3
            // own-create-child-visible-trace: B.erase between posing and
            // posed, the child's WM_NCPAINT and WM_ERASEBKGND in its paint).
            let child = w.parent != 0;
            let erase = !child && redraw && (w.frame || w.geo.erase_once || (w.erase && !w.update.is_empty()));
            // The flags WM_WINDOWPOSCHANGED sees (run r2, swp: items).
            let mut f = flags;
            if (cw, ch) == (p.old_client.width(), p.old_client.height()) {
                f |= SWP_NOCLIENTSIZE;
            }
            let ncs = nc.offset(nr.left, nr.top);
            if (ncs.left, ncs.top) == (old_client_screen.left, old_client_screen.top) && !w.geo.reparented {
                f |= SWP_NOCLIENTMOVE;
            }
            w.geo.reparented = false;
            if !w.visible && !was_visible {
                f |= SWP_NOREDRAW;
            }
            // Windows' bits 0x10000000 and 0x20000000 go with a window the
            // taskbar would show: not a child, an owned window, a tool
            // window or a WS_EX_NOACTIVATE window without WS_EX_APPWINDOW
            // (M9 Task 26, run r3 own-destroy-owner-trace P.posed:0x1897,
            // act-show-noactivate-style-trace N.posed:0x1847).
            // The show bit leaves out WS_EX_NOACTIVATE windows; the hide bit
            // owned windows too (run r3 own-restore-owner-trace
            // P.posed:0x10001857, own-minimize-owner-trace P.posed:0x1897).
            let app = w.ex_style & 0x4_0000 != 0;
            let tool = w.ex_style & WS_EX_TOOLWINDOW != 0 || child || (!app && w.ex_style & 0x0800_0000 != 0);
            let hide_tool = tool || (!app && w.owner_window != 0);
            if flags & SWP_SHOWWINDOW != 0 {
                if was_visible {
                    f &= !SWP_SHOWWINDOW;
                } else if !tool {
                    // 0x40000000 marks SetWindowPos's own no-activate show
                    // (Task 25 run r2, spw-trace-show), not ShowWindow's (M9
                    // Task 26, run r3 act-show-b-noactivate-trace).
                    f |= 0x1000_0000
                        | if flags & SWP_NOACTIVATE != 0 && flags & SWP_STATECHANGED == 0 && !p.from_show {
                            0x4000_0000
                        } else {
                            0
                        };
                }
            }
            if flags & SWP_HIDEWINDOW != 0 {
                f |= SWP_NOZORDER;
                if !hide_tool {
                    f |= 0x2000_0000;
                }
            }
            if flags & SWP_STATECHANGED != 0 && w.geo.state == ShowState::Maximized {
                f |= SWP_NOZORDER;
            }
            // HWND_TOP for a window on top changes no z-order (run r2, spw-trace-fs-cover).
            if after == 0 && !moved && flags & (SWP_STATECHANGED | SWP_SHOWWINDOW | SWP_HIDEWINDOW) == 0 {
                f |= SWP_NOZORDER;
            }
            // A show without activation leaves the z-order (M9 Task 26, run
            // r3 act-showna-on-hidden-trace: 0x10001857).
            if flags & SWP_SHOWWINDOW != 0 && !was_visible && flags & SWP_NOACTIVATE != 0 {
                f |= SWP_NOZORDER;
            }
            // A hidden window minimized keeps "no client size" (run r2, cs-trace-minimize).
            if !w.visible && w.geo.state == ShowState::Minimized {
                f |= SWP_NOCLIENTSIZE;
            }
            // Fullscreen (D342): a borderless visible window covering a
            // monitor. The monitor is the one whose rectangle it covers, as
            // MonitorFromWindow finds it on Windows, not the output the
            // compositor first showed it on (D824): the compositor is asked
            // for fullscreen on that output.
            let tid = w.owner.tid;
            let view = window_view(display, w);
            let covered = covered_monitor(display, w);
            let fs = covered.is_some();
            let fs_monitor = covered.unwrap_or(0);
            // The program placed a top-level window on another monitor (or
            // made it fullscreen on one): the record follows it there, as
            // MonitorFromWindow does on Windows (D994). A per-monitor window
            // keeps its old DPI until its WM_DPICHANGED, queued here as for a
            // drag (D340); any other window takes the monitor's DPI now.
            if w.parent == 0 && w.geo.state != ShowState::Minimized && (fs || !p.from_compositor) {
                let target_mon = if fs {
                    Some(fs_monitor)
                } else if nr != p.old_rect {
                    display.topology.from_rect(view, &nr, topology::DEFAULTTONEAREST)
                } else {
                    None
                };
                if let Some(mon) = target_mon.filter(|&m| m != 0)
                    && let Some(m) = display.topology.get(mon)
                {
                    w.geo.monitor = mon;
                    let pm = w.geo.context.is_some_and(|c| c.awareness.per_monitor());
                    let old = w.geo.monitor_dpi;
                    if !pm || old == 0 {
                        w.geo.monitor_dpi = m.dpi;
                    } else if old != m.dpi && w.geo.dpi_queued != m.dpi {
                        w.geo.dpi_queued = m.dpi;
                        let e = Envelope::new(hwnd, private::DPI_CHANGED, u64::from(m.dpi), 0, false, SendKind::Notify);
                        let _ = queues.send(0, tid, e, now);
                    }
                }
            }
            // The SDL window follows (unless the compositor said so).
            let (lw, lh, _) = logical_request(display, w);
            let was_fs = w.geo.fullscreen;
            if !p.from_compositor {
                if let Some(s) = p.state {
                    let n = match s {
                        ShowState::Normal => 0,
                        ShowState::Minimized => 1,
                        ShowState::Maximized => 2,
                    };
                    native.state = Some(n);
                    // Leaving the minimized state SDL reports a restore first.
                    if p.old_state == ShowState::Minimized && n == 2 {
                        w.geo.ask_state(0);
                    }
                    w.geo.ask_state(n);
                }
                if !fs && w.geo.state != ShowState::Minimized && resized && w.geo.asked != (lw, lh) {
                    native.size = Some((lw, lh));
                    w.geo.ask_new_size((lw, lh), now);
                }
            } else if w.geo.state != ShowState::Minimized {
                w.geo.asked = (lw, lh);
            }
            if record_fullscreen(display, w, covered, &mut native) && !fs {
                // Leaving fullscreen: the compositor restores the toplevel
                // to its pre-fullscreen output; treat that report as
                // placement, not a user drag.
                if was_fs {
                    w.geo.placed = false;
                }
                if w.geo.state != ShowState::Minimized {
                    native.size = Some((lw, lh));
                    w.geo.ask_new_size((lw, lh), now);
                }
            }
            // Decorations (D824): the compositor's title bar stands for a
            // caption; a window without one (WS_POPUP) shows none.
            let decorated = w.style & WS_CAPTION == WS_CAPTION;
            if w.parent == 0 && !w.geo.own_frame && w.geo.decorated != Some(decorated) {
                w.geo.decorated = Some(decorated);
                native.decorated = Some(decorated);
            }
            let mon = if fs { fs_monitor } else { window_monitor(display, w) };
            let emulated = display.topology.get(mon).is_some_and(|m| m.emulated.is_some());
            let fit = fs && emulated;
            if kick && w.phase == nt_layer::windows::Phase::Live {
                queues.invalidated(tid, now);
            }
            let mut bits = pos::CHANGED;
            if erase {
                bits |= pos::ERASE;
            }
            // A shown window is asked its size again (it maps at its first),
            // unless it is entering fullscreen (the compositor sizes it).
            if native.show == Some(true) && !fs && w.geo.state != ShowState::Minimized && native.size.is_none() {
                native.size = Some(w.geo.asked);
            }
            let (nw, nh) = w.geo.native_size();
            crate::paint::resize_frame(&self.frames, hwnd, nw.min(16384), nh.min(16384));
            crate::paint::set_fit(&self.frames, hwnd, fit);
            // A window minimized goes to the bottom of the z-order (M9 Task
            // 26, run r3 act-minimize-active-trace: the next window's z
            // step changes nothing).
            if to_bottom && !child {
                windows.place(hwnd, 1);
            }
            // Children that a z-order move brought out from under another are
            // painted (D1314).
            if let Some(was) = was.filter(|_| moved && child) {
                for h in brought_out(windows, hwnd, was) {
                    for k in windows.subtree(h) {
                        let Ok(c) = windows.get_mut(k) else { continue };
                        if c.visible {
                            let ctid = c.owner.tid;
                            c.frame = true;
                            if c.invalidate(None, true) {
                                queues.invalidated(ctid, now);
                            }
                        }
                    }
                }
            }
            // A window shown or resized: its visible descendants are
            // painted again too (run r3 own-restore-owner-trace: the
            // children's WM_PAINT after their parent's).
            // The whole client erased (a size or frame change) erases over
            // the children too (no WS_CLIPCHILDREN): they paint again, as
            // they stay visible on Windows (the physical desktop's restore
            // from maximized left a dialog's controls blank, D403).
            if kick || erased || (was_visible != windows.get(hwnd).is_ok_and(|w| w.visible)) {
                for k in windows.subtree(hwnd).into_iter().skip(1) {
                    if let Ok(c) = windows.get_mut(k)
                        && c.visible
                    {
                        let ctid = c.owner.tid;
                        // Their frames too (WM_NCPAINT: a WS_EX_CLIENTEDGE
                        // edge was erased with the rest).
                        c.frame = true;
                        if c.invalidate(None, true) {
                            queues.invalidated(ctid, now);
                        }
                    }
                }
            }
            // A child shown, hidden, moved or sized: the parent's area it
            // covered or uncovers is invalid and erased now (D366).
            if child {
                native = Native { hwnd, ..Native::default() };
                let now_visible = windows.get(hwnd).is_ok_and(|w| w.visible);
                let g = |r: Rect| gdi::rect::Rect::new(r.left, r.top, r.right, r.bottom);
                let mut area = gdi::region::Region::new();
                if was_visible && (nr != p.old_rect || !now_visible) {
                    area = gdi::region::Region::from_rect(g(p.old_rect));
                }
                if now_visible && (nr != p.old_rect || !was_visible) {
                    // Two rectangles: this is never refused.
                    let both = g(p.old_rect).union(&g(nr));
                    area = area.union_rect(g(nr)).unwrap_or_else(|_| gdi::region::Region::from_rect(both));
                }
                let parent = windows.get(hwnd).map_or(0, |w| w.parent);
                if !area.is_empty()
                    && let Ok(pw) = windows.get_mut(parent)
                {
                    let ptid = pw.owner.tid;
                    if pw.invalidate(Some(&area), true) {
                        queues.invalidated(ptid, now);
                    }
                    bits |= pos::PARENT_ERASE;
                }
            }
            (bits, f, nr, native)
        };
        // Visibility may have changed: other processes see it (D538).
        lock(&self.windows).windows.publish(hwnd);
        self.write_windowpos(a[0], hwnd, after, final_rect, final_flags)?;
        if crate::window_trace::get().is_some() {
            let ui = lock(&self.windows);
            if let Ok(w) = ui.windows.get(hwnd)
                && w.parent == 0
            {
                crate::window_trace::trace_window!(
                    "commit {hwnd:#x} style {:#010x} ex {:#x} rect {final_rect:?} flags {final_flags:#x} visible {} state {:?} fullscreen {} monitor {:#x} native {native:?}",
                    w.style,
                    w.ex_style,
                    w.visible,
                    w.geo.state,
                    w.geo.fullscreen,
                    w.geo.monitor
                );
            }
        }
        let shown = native.show == Some(true);
        if shown && let Ok(w) = lock(&self.windows).windows.get_mut(hwnd) {
            w.geo.begin_show();
        }
        self.apply_native(native);
        if shown {
            show_answered(&mut lock(&self.windows), hwnd, self.now_ms());
        }
        // Keep pointer confinement and relative mode in step with window
        // geometry and fullscreen transitions (D432).
        self.sync_pointer();
        Ok(bits)
    }

    fn apply_native(&self, n: Native) {
        // A combo box's list: its SDL popup comes and goes (D396).
        if let Some(v) = n.show
            && self.combo_list_native(n.hwnd, v)
        {
            return;
        }
        if let Some(s) = n.state
            && s != 0
        {
            self.video(Video::State { id: n.hwnd, state: s });
        }
        if let Some(on) = n.decorated {
            self.video(Video::Decorated { id: n.hwnd, on });
        }
        if let Some(on) = n.fullscreen {
            // The Vulkan surface has the mode's size from now on (D1205).
            self.wsi.set_mode(n.hwnd, n.fullscreen_mode);
            let (display, mode) = (n.fullscreen_display.unwrap_or(0), n.fullscreen_mode);
            self.video(Video::Fullscreen { id: n.hwnd, on, display, mode });
        }
        if n.state == Some(0) {
            self.video(Video::State { id: n.hwnd, state: 0 });
        }
        if let Some(v) = n.show {
            self.video(Video::Show { id: n.hwnd, visible: v, activate: n.activate });
        }
        if let Some((w, h)) = n.size {
            self.video(Video::Resize { id: n.hwnd, width: w, height: h });
        }
    }

    /// `[hwnd, WINDOWPOS*, record*]`: DefWindowProc's WM_WINDOWPOSCHANGED
    /// (run r2: WM_MOVE unless SWP_NOCLIENTMOVE, WM_SIZE unless
    /// SWP_NOCLIENTSIZE, both while the window still needs them, then
    /// WM_SIZE first; a visible window needs them no more).
    fn pos_default(&self, a: [u64; 12]) -> R {
        let (_, _, _, flags) = self.read_windowpos(a[1])?;
        let (bits, mv, wp, sz) = {
            let mut ui = lock(&self.windows);
            let w = ui.windows.get_mut(a[0])?;
            // A window that still needs them gets WM_SIZE whatever the flags,
            // and WM_MOVE too unless only SWP_NOCLIENTMOVE holds it back (run
            // r2: both, WM_SIZE first, under both flags; Task 25 run r5
            // cs-trace-minimize: both under SWP_NOCLIENTSIZE; M9 Task 26 run
            // r3 ctl-win-setinfo-hidden-bar-trace: WM_SIZE alone under
            // SWP_NOCLIENTMOVE).
            let need = w.geo.need_size;
            let mut bits = 0;
            if flags & SWP_NOCLIENTMOVE == 0 || (need && flags & SWP_NOCLIENTSIZE != 0) {
                bits |= pos::MOVE;
            }
            if flags & SWP_NOCLIENTSIZE == 0 || need {
                bits |= pos::SIZE;
            }
            // Only messages both due because the window still needs them come
            // WM_SIZE first (run r2: cs-trace-maximize).
            if need && flags & (SWP_NOCLIENTMOVE | SWP_NOCLIENTSIZE) == SWP_NOCLIENTMOVE | SWP_NOCLIENTSIZE {
                bits |= 512;
            }
            if w.visible {
                w.geo.need_size = false;
            }
            let c = w.geo.client_screen();
            let mv = u64::from((c.left as u32 & 0xFFFF) | ((c.top as u32 & 0xFFFF) << 16));
            let wp = match w.geo.state {
                ShowState::Normal => 0,
                ShowState::Minimized => 1,
                ShowState::Maximized => 2,
            };
            let (cw, ch) = if w.geo.state == ShowState::Minimized {
                (0, 0)
            } else {
                (w.geo.client.width(), w.geo.client.height())
            };
            let sz = u64::from((cw as u32 & 0xFFFF) | ((ch as u32 & 0xFFFF) << 16));
            (bits, mv, wp, sz)
        };
        let answer = MoveSize { _reserved: 0, move_lparam: mv, size_wparam: wp, size_lparam: sz };
        self.write_answer(GuestPtr::new(a[2]), &answer)?;
        Ok(bits)
    }

    /// `[hwnd, RECT*]`: DefWindowProc's WM_NCCALCSIZE: the window rectangle
    /// less the frame (a minimized window has no client, run r2).
    fn nccalc_default(&self, a: [u64; 12]) -> R {
        let r = self.read_rect_at(a[1])?;
        let c = {
            let ui = lock(&self.windows);
            let w = ui.windows.get(a[0])?;
            let iconic = match w.geo.pending.and_then(|p| p.state) {
                Some(s) => s == ShowState::Minimized,
                None => w.geo.state == ShowState::Minimized,
            };
            if iconic {
                Rect::new(r.left, r.top, r.left, r.top)
            } else {
                let d = window_dpi(&ui.display, w);
                let f = frame_of(w, d);
                // The scroll bars are inside the frame (D395).
                let (sx, sy) = scroll_bars(w.style, d);
                let c = Rect::new(r.left + f[0], r.top + f[1], r.right - f[2] - sx, r.bottom - f[3] - sy);
                Rect::new(c.left, c.top, c.right.max(c.left), c.bottom.max(c.top))
            }
        };
        self.write_rect_at(a[1], c)?;
        Ok(0)
    }

    // ------------------------------------------------------------ ShowWindow

    /// `[hwnd, command, record*, source]`: ShowWindow's plan (run r2,
    /// sw-*): what to send and the SetWindowPos that follows.
    fn show_plan(&self, a: [u64; 12]) -> R {
        let (hwnd, cmd, out) = (a[0], a[1] as u32, GuestPtr::<ShowPlan>::new(a[2]));
        let step_at = field!(out, ShowPlan.step);
        if hwnd == DESKTOP_HWND {
            return Ok(0);
        }
        if a[3] == pos::FROM_COMPOSITOR && mm_unset(&self.mem, out) {
            // A compositor state report may be stale: follow its state now.
            let st = self.native_place(hwnd).map_or(0, |p| p.4);
            let maximized = st & 2 != 0;
            let want = cmd == SW_MAXIMIZE;
            if maximized != want {
                self.write_answer(step_at, &ShowStep { bits: show::NOTHING, ..ShowStep::default() })?;
                return Ok(0);
            }
        }
        if cmd > SW_FORCEMINIMIZE && !matches!(cmd, SW_FORCED | SW_CREATE_MAXIMIZE | SW_CREATE_MINIMIZE) {
            return Err(INVALID_PARAMETER);
        }
        let tid = self.caller_tid();
        // The second call of a maximize brings WM_GETMINMAXINFO's answer.
        let mm_in = self.mem.read_pod(field!(out, ShowPlan.minmax)).map_err(|_| BAD_POINTER)?;
        let mm = if mm_in != 0 { Some(self.read_minmax(mm_in)?) } else { None };
        let mut ui = lock(&self.windows);
        let w = ui.windows.get(hwnd)?;
        if w.owner.tid != tid {
            return Err(nt_layer::windows::ACCESS);
        }
        let visible = w.visible;
        let old = if visible { 24 } else { 0 };
        let state = w.geo.state;
        let mut rec = ShowStep::default();
        let none = |rec: &mut ShowStep| rec.bits = show::NOTHING;
        let setpos = |rec: &mut ShowStep, r: Rect, flags: u32| {
            rec.bits |= show::SETPOS;
            rec.x = r.left as i64 as u64;
            rec.y = r.top as i64 as u64;
            rec.cx = r.width() as i64 as u64;
            rec.cy = r.height() as i64 as u64;
            rec.flags = u64::from(flags);
        };
        let parent = parent_client(&ui.windows, w);
        let mut next_state = None;
        match cmd {
            SW_HIDE => {
                if visible {
                    rec.bits = show::SHOWWINDOW;
                    setpos(&mut rec, Rect::default(), SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE);
                } else {
                    none(&mut rec);
                }
            }
            SW_SHOWMINIMIZED | SW_MINIMIZE | SW_SHOWMINNOACTIVE | SW_FORCED | SW_CREATE_MINIMIZE => {
                if state == ShowState::Minimized {
                    none(&mut rec);
                } else {
                    let flags = match cmd {
                        SW_SHOWMINIMIZED => 0x8160,
                        SW_FORCED => 0x8120,
                        SW_CREATE_MINIMIZE => 0x8130,
                        _ => 0x8170,
                    };
                    next_state = Some(ShowState::Minimized);
                    // WM_WINDOWPOSCHANGING sees a WPF_SETMINPOSITION position;
                    // the window goes to -32000 all the same (run r2,
                    // swp-place-trace-min).
                    let mp = w.geo.min_pos;
                    let at = match parent {
                        _ if mp != (-1, -1) && mp != ICONIC => mp,
                        Some(client) => iconic_place(&ui.display, &ui.windows, hwnd, (160, 28), client),
                        None => ICONIC,
                    };
                    setpos(&mut rec, Rect::sized(at.0, at.1, 160, 28), flags);
                }
            }
            SW_MAXIMIZE | SW_CREATE_MAXIMIZE => {
                if state == ShowState::Maximized {
                    none(&mut rec);
                } else if let Some(m) = mm {
                    next_state = Some(ShowState::Maximized);
                    let r = maximized_rect(&ui.display, w, &m, parent);
                    let flags = if cmd == SW_CREATE_MAXIMIZE {
                        0x8030
                    } else if visible {
                        0x8020
                    } else {
                        0x8060
                    };
                    setpos(&mut rec, r, flags);
                } else {
                    rec.bits = show::MINMAX;
                }
            }
            SW_SHOWNORMAL | SW_RESTORE | SW_SHOWDEFAULT | SW_SHOWNOACTIVATE => {
                let noact = if cmd == SW_SHOWNOACTIVATE { SWP_NOACTIVATE } else { 0 };
                match state {
                    ShowState::Minimized => {
                        rec.bits = show::QUERYOPEN;
                        if w.geo.restore_max {
                            if let Some(m) = mm {
                                next_state = Some(ShowState::Maximized);
                                setpos(&mut rec, maximized_rect(&ui.display, w, &m, parent), 0x8120 | noact);
                            } else {
                                rec.bits = show::MINMAX;
                            }
                        } else {
                            next_state = Some(ShowState::Normal);
                            setpos(&mut rec, w.geo.normal, 0x8120 | noact);
                        }
                    }
                    ShowState::Maximized => {
                        next_state = Some(ShowState::Normal);
                        setpos(&mut rec, w.geo.normal, 0x8020 | noact);
                    }
                    _ if !visible => {
                        rec.bits = show::SHOWWINDOW | show::VISIBLE;
                        // SW_SHOWNOACTIVATE keeps the z-order too (M9 Task
                        // 26, run r3 act-show-b-noactivate-trace: 0x57).
                        let keep = if noact != 0 { SWP_NOZORDER } else { 0 };
                        setpos(&mut rec, Rect::default(), SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | noact | keep);
                    }
                    _ => none(&mut rec),
                }
            }
            SW_SHOW => {
                if visible {
                    none(&mut rec);
                } else {
                    rec.bits = show::SHOWWINDOW | show::VISIBLE;
                    setpos(&mut rec, Rect::default(), SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE);
                }
            }
            SW_SHOWNA => {
                rec.bits = show::SHOWWINDOW | show::VISIBLE;
                setpos(&mut rec, Rect::default(), SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            SW_FORCEMINIMIZE => {
                // Minimized later, from the window's thread (run r2,
                // sw-pumped-forceminimize).
                let now = self.now_ms();
                queue_private(&mut ui, hwnd, private::SHOW, u64::from(SW_FORCED), 0, now);
                none(&mut rec);
            }
            _ => none(&mut rec),
        }
        // A window shown in a new state is shown by that SetWindowPos.
        if next_state.is_some() && !visible && cmd != SW_CREATE_MAXIMIZE && cmd != SW_CREATE_MINIMIZE {
            rec.flags |= u64::from(SWP_SHOWWINDOW);
            rec.bits |= show::SHOWWINDOW | show::VISIBLE;
        }
        if let Some(s) = next_state {
            let w = ui.windows.get_mut(hwnd)?;
            // WPF_RESTORETOMAXIMIZED changes only when the window is
            // minimized (run r2: sw-place-restore-again keeps it).
            if s == ShowState::Minimized {
                w.geo.restore_max = state == ShowState::Maximized;
            }
            // POS_BEGIN takes the state from here.
            w.geo.pending = Some(PendingPos {
                from_compositor: a[3] == pos::FROM_COMPOSITOR,
                from_show: true,
                old_rect: w.geo.rect,
                old_client: w.geo.client,
                old_visible: visible,
                rect: w.geo.rect,
                flags: 0,
                state: Some(s),
                old_state: state,
            });
        }
        // A child is shown and hidden without activation or a z-order move
        // (M9 Task 26, run r3 own-create-child-visible-trace 0x57,
        // act-hide-focus-child-trace 0x97).
        if rec.bits & show::SETPOS != 0 && ui.windows.get(hwnd).is_ok_and(|w| w.parent != 0) {
            rec.flags |= u64::from(SWP_NOACTIVATE | SWP_NOZORDER);
        }
        drop(ui);
        self.write_answer(step_at, &rec)?;
        Ok(old)
    }

    /// `[hwnd, WINDOWPLACEMENT*, set]` (run r2): GetWindowPlacement writes
    /// 44 bytes whatever the length says; SetWindowPlacement needs the
    /// length 44 and takes the restored rectangle (user32 then moves the
    /// window and shows it).
    fn placement(&self, a: [u64; 12]) -> R {
        let (hwnd, at, set) = (a[0], a[1], a[2] != 0);
        let tid = self.caller_tid();
        if set {
            let p = self.mem.read_pod(GuestPtr::<WindowPlacement>::new(at)).map_err(|_| BAD_POINTER)?;
            if p.length != WindowPlacement::SIZE as u32 {
                return Err(INVALID_PARAMETER);
            }
            let mut ui = lock(&self.windows);
            let w = ui.windows.get_mut(hwnd)?;
            let flags = p.flags;
            let n = p.normal_position;
            w.geo.normal = Rect::new(n.left, n.top, n.right, n.bottom);
            // Without WPF_SETMINPOSITION a minimized window keeps its
            // minimized position, another forgets it (run r2, swp-place-*).
            if flags & 1 != 0 {
                w.geo.min_pos = (p.min_position.x, p.min_position.y);
            } else if w.geo.state != ShowState::Minimized {
                w.geo.min_pos = (-1, -1);
            }
            w.geo.max_pos = (-1, -1);
            w.geo.restore_max = flags & 2 != 0;
            return Ok(u64::from(w.geo.state == ShowState::Normal));
        }
        let (flags, cmd, min, max, normal) = {
            let ui = lock(&self.windows);
            if hwnd == DESKTOP_HWND {
                let r = self.rect_for_caller(&ui, tid, hwnd)?;
                (0, 1, (-1, -1), (-1, -1), r)
            } else {
                let w = ui.windows.get(hwnd)?;
                let ds = &ui.display;
                let wv = window_view(ds, w);
                let normal = ds.topology.rect(wv, ds.thread_view(tid), &w.geo.normal);
                let restore_max = w.geo.state == ShowState::Maximized || w.geo.restore_max;
                let cmd = match w.geo.state {
                    ShowState::Normal => 1,
                    ShowState::Minimized => 2,
                    ShowState::Maximized => 3,
                };
                (if restore_max { 2 } else { 0 }, cmd, w.geo.min_pos, w.geo.max_pos, normal)
            }
        };
        let p = WindowPlacement {
            length: WindowPlacement::SIZE as u32,
            flags,
            show_cmd: cmd,
            min_position: Point { x: min.0, y: min.1 },
            max_position: Point { x: max.0, y: max.1 },
            normal_position: abi_rect(normal),
        };
        self.mem.write_pod(GuestPtr::new(at), &p).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }

    fn show_async(&self, a: [u64; 12]) -> R {
        let (hwnd, cmd) = (a[0], a[1] as u32);
        let now = self.now_ms();
        let mut ui = lock(&self.windows);
        ui.windows.get(hwnd)?;
        if cmd > SW_FORCEMINIMIZE {
            return Err(INVALID_PARAMETER);
        }
        queue_private(&mut ui, hwnd, private::SHOW, u64::from(cmd), 0, now);
        Ok(1)
    }

    // ------------------------------------------------------------ creation

    /// The window rectangle a CREATESTRUCT asks for (run r2, cs-*): a
    /// CW_USEDEFAULT position cascades from (104, 104) by 26 for an
    /// overlapped window and is (0, 0) otherwise; a CW_USEDEFAULT size is
    /// three quarters of the work area for an overlapped window and 0
    /// otherwise; negative sizes are 0.
    pub(crate) fn initial_rect(&self, style: u32, x: i32, y: i32, cx: i32, cy: i32) -> Rect {
        let tid = self.caller_tid();
        let mut ui = lock(&self.windows);
        let overlapped = style & (WS_POPUP | WS_CHILD) == 0;
        let view = ui.display.thread_view(tid);
        let s = screen(&ui.display, view);
        let (mut x, mut y) = (x, y);
        if x == i32::MIN {
            if overlapped {
                let step = ui.display.cascade;
                ui.display.cascade = (step + 1) % 8;
                x = s.work.left + 104 + 26 * step as i32;
                y = s.work.top + 104 + 26 * step as i32;
            } else {
                x = 0;
                y = 0;
            }
        }
        let (mut cx, mut cy) = (cx, cy);
        if cx == i32::MIN {
            if overlapped {
                let (dw, dh) = metrics::default_size(&s.work);
                cx = dw;
                cy = dh;
            } else {
                cx = 0;
                cy = 0;
            }
        }
        Rect::sized(x, y, cx.max(0), cy.max(0))
    }

    /// The new window's geometry, set at its creation: the context it is
    /// made in, its rectangle and a client of its size less the default
    /// frame (WM_NCCALCSIZE may change it), its monitor.
    pub(crate) fn begin_geometry(&self, hwnd: u64, rect: Rect) -> (i32, i32, i32, i32, bool) {
        let tid = self.caller_tid();
        let mut ui = lock(&self.windows);
        let thread = ui.display.thread(tid);
        let ctx = ui.display.process.window_context(thread);
        let Desktop { windows, display, menus, .. } = &mut *ui;
        let Ok(w) = windows.get_mut(hwnd) else { return (1, 1, 0, 0, false) };
        w.geo.context = Some(ctx);
        w.geo.rect = rect;
        w.geo.normal = rect;
        // An overlapped window gets WM_SIZE and WM_MOVE at its first
        // WM_WINDOWPOSCHANGED; others right after WM_CREATE (run r2, create-trace-*).
        w.geo.need_size = w.style & (WS_POPUP | WS_CHILD) == 0;
        let mon = window_monitor(display, w);
        w.geo.monitor = mon;
        w.geo.monitor_dpi = display.topology.get(mon).map_or(dpi::BASE, |m| m.dpi);
        let d = window_dpi(display, w);
        let f = frame_of(w, d);
        let (sx, sy) = scroll_bars(w.style, d);
        let c = Rect::new(f[0], f[1], (rect.width() - f[2] - sx).max(f[0]), (rect.height() - f[3] - sy).max(f[1]));
        w.geo.client = c;
        w.width = c.width();
        w.height = c.height();
        w.geo.bar = bar_of(display, menus, w);
        w.geo.scroll = scroll_of(display, w);
        let (lw, lh, hd) = logical_request(display, w);
        w.geo.ask_size((lw, lh));
        // The frame covers the native rectangle.
        let (nw, nh) = w.geo.native_size();
        (lw, lh, nw, nh, hd)
    }

    /// `[hwnd, step, ptr]`.
    fn create_geometry(&self, a: [u64; 12]) -> R {
        let (hwnd, step, at) = (a[0], a[1], a[2]);
        match step {
            // The window rectangle after WM_GETMINMAXINFO (a MINMAXINFO in
            // record slot 1 or 0) into the RECT in slot 0.
            0 => {
                let CreateGeometry { rect: rect_at, minmax: mm_at } =
                    self.mem.read_pod(GuestPtr::new(at)).map_err(|_| BAD_POINTER)?;
                let mm = if mm_at != 0 { Some(self.read_minmax(mm_at)?) } else { None };
                let r = {
                    let mut ui = lock(&self.windows);
                    let w = ui.windows.get_mut(hwnd)?;
                    if let Some(m) = mm {
                        let r = w.geo.rect;
                        let cx = r.width().clamp(m[6].min(m[8]), m[8].max(m[6]));
                        let cy = r.height().clamp(m[7].min(m[9]), m[9].max(m[7]));
                        w.geo.rect = Rect::sized(r.left, r.top, cx, cy);
                        w.geo.normal = w.geo.rect;
                    }
                    w.geo.rect
                };
                self.write_rect_at(rect_at, r)?;
                Ok(1)
            }
            // WM_NCCALCSIZE(FALSE)'s answer: the client.
            1 => {
                let c = self.read_rect_at(at)?;
                let (size, native) = {
                    let mut ui = lock(&self.windows);
                    let Desktop { windows, display, menus, .. } = &mut *ui;
                    let w = windows.get_mut(hwnd)?;
                    let r = w.geo.rect;
                    let c = c.offset(-r.left, -r.top);
                    let c = Rect::new(c.left, c.top, c.right.max(c.left), c.bottom.max(c.top));
                    w.geo.client = c;
                    w.width = c.width();
                    w.height = c.height();
                    w.geo.bar = bar_of(display, menus, w);
                    w.geo.scroll = scroll_of(display, w);
                    let (lw, lh, _) = logical_request(display, w);
                    let native = (w.geo.asked != (lw, lh)).then_some((lw, lh));
                    if native.is_some() {
                        w.geo.ask_size((lw, lh));
                    }
                    (w.geo.native_size(), native)
                };
                crate::paint::resize_frame(&self.frames, hwnd, size.0.min(16384), size.1.min(16384));
                let top = lock(&self.windows).windows.get(hwnd).is_ok_and(|w| w.parent == 0);
                if let Some((lw, lh)) = native.filter(|_| top) {
                    self.video(Video::Resize { id: hwnd, width: lw, height: lh });
                }
                Ok(1)
            }
            // A WH_CBT hook changed the CREATESTRUCT at HCBT_CREATEWND (M9
            // Task 46, D442): `[hwnd, 3, cs*, hwndInsertAfter, moved]`. The
            // rectangle again from the CREATESTRUCT (with CW_USEDEFAULT as
            // at creation), and a top-level window placed in the z-order.
            3 => {
                if a[4] != 0 {
                    let cs = self.mem.read_pod(GuestPtr::<CreateStructW>::new(at)).map_err(|_| BAD_POINTER)?;
                    let (cy, cx, y, x, style) = (cs.cy, cs.cx, cs.y, cs.x, cs.style as u32);
                    let rect = self.initial_rect(style, x, y, cx, cy);
                    let (lw, lh, cw, ch, _) = self.begin_geometry(hwnd, rect);
                    crate::paint::resize_frame(&self.frames, hwnd, cw.min(16384), ch.min(16384));
                    let top = lock(&self.windows).windows.get(hwnd).is_ok_and(|w| w.parent == 0);
                    if top {
                        self.video(Video::Resize { id: hwnd, width: lw, height: lh });
                    }
                }
                if a[3] != 0 {
                    lock(&self.windows).windows.place(hwnd, a[3]);
                }
                Ok(1)
            }
            // After WM_CREATE: WM_SIZE and WM_MOVE now for a window that does
            // not wait for its first WM_WINDOWPOSCHANGED.
            _ => {
                let (need, mv, sz) = {
                    let ui = lock(&self.windows);
                    let w = ui.windows.get(hwnd)?;
                    let c = w.geo.client_screen();
                    let mv = u64::from((c.left as u32 & 0xFFFF) | ((c.top as u32 & 0xFFFF) << 16));
                    let (cw, ch) = (w.geo.client.width() as u32, w.geo.client.height() as u32);
                    (w.geo.need_size, mv, u64::from((cw & 0xFFFF) | ((ch & 0xFFFF) << 16)))
                };
                if need {
                    self.write_answer(GuestPtr::new(at), &MoveSize::default())?;
                    return Ok(0);
                }
                // WM_SIZE, then WM_MOVE (run r2, create-trace-popup).
                let answer = MoveSize { _reserved: 0, move_lparam: mv, size_wparam: 0, size_lparam: sz };
                self.write_answer(GuestPtr::new(at), &answer)?;
                Ok(pos::MOVE | pos::SIZE | 512)
            }
        }
    }

    // ------------------------------------------------------------ DPI changes

    /// `[hwnd, RECT*, record*]`: a per-monitor window's DPI changed: the
    /// suggested rectangle keeps its top-left and scales its size (0 and
    /// no WM_DPICHANGED when the window is at its monitor's DPI already). The SDL
    /// window keeps its logical size (the frame is scaled to it) until the
    /// program resizes the window; one that does not keeps its pixels, as
    /// on Windows.
    fn dpi_change(&self, a: [u64; 12]) -> R {
        let (r, new_dpi, v2) = {
            let mut ui = lock(&self.windows);
            let Desktop { windows, display, .. } = &mut *ui;
            let w = windows.get_mut(a[0])?;
            let old = w.geo.monitor_dpi.max(1);
            let mon = w.geo.monitor;
            let new_dpi = display.topology.get(mon).map_or(old, |m| m.dpi);
            w.geo.dpi_queued = 0;
            // Work queued for a change that another one undid or did first.
            if new_dpi == old {
                return Ok(0);
            }
            let r = w.geo.rect;
            let s = if w.geo.fullscreen {
                display.topology.rect_of(mon, window_view(display, w)).map_or(r, |(mr, _)| mr)
            } else {
                Rect::sized(r.left, r.top, dpi::scale(r.width(), old, new_dpi), dpi::scale(r.height(), old, new_dpi))
            };
            let v2 = w.geo.context.is_some_and(|c| c.awareness == Awareness::PerMonitorV2);
            w.geo.monitor_dpi = new_dpi;
            (s, new_dpi, v2)
        };
        self.write_rect_at(a[1], r)?;
        let answer = DpiChange { _reserved: 0, dpi: u64::from(new_dpi), per_monitor_v2: u64::from(v2) };
        self.write_answer(GuestPtr::new(a[2]), &answer)?;
        Ok(1)
    }
}

/// A monitor's device instance id (D825): the host monitor's on its
/// connector, else a `Default_Monitor`.
fn monitor_instance(m: &topology::Monitor) -> String {
    use crate::display_devices as dd;
    let host = m.output.connector.as_deref().and_then(|c| dd::monitors().iter().find(|h| h.connector == c));
    host.map_or_else(|| dd::default_instance(m.device), |h| h.instance.clone())
}

/// `EnumDisplayDevices`' monitor `DeviceID` (D825): with
/// `EDD_GET_DEVICE_INTERFACE_NAME` its `GUID_DEVINTERFACE_MONITOR` device
/// path (Learn), else its hardware id, monitor class and index (inferred
/// from published device listings: `MONITOR\ABC1234\{4d36e96e-...}\0001`).
fn monitor_device_id(instance: &str, interface: bool, index: u32) -> String {
    if interface {
        return format!(r"\\?\{}#{}", instance.replace('\\', "#"), nt_types::window::monitor_device::INTERFACE_GUID);
    }
    let model = instance.split('\\').nth(1).unwrap_or("Default_Monitor");
    format!(r"MONITOR\{model}\{{4d36e96e-e325-11ce-bfc1-08002be10318}}\{index:04}")
}

#[cfg(test)]
mod tests {
    use super::{mouse_metric, mouse_spi};

    #[test]
    fn the_wheel_metrics_follow_sdls_mouse() {
        // D429: both wheels while SDL has a mouse (r1 had 0 for the
        // horizontal one: the runner's mouse has none), neither without.
        let mut mouse = nt_layer::mouse::Mouse::default();
        assert_eq!([75, 91, 23, 19].map(|i| mouse_metric(i, &mouse)), [Some(1), Some(1), Some(0), None]);
        (mouse.present, mouse.swapped) = (false, true);
        assert_eq!([75, 91, 23, 19].map(|i| mouse_metric(i, &mouse)), [Some(0), Some(0), Some(1), None]);
    }

    #[test]
    fn the_mouse_settings_follow_the_native_runs() {
        // D429, D430, D447: r1 to r4's `spi-*` lines.
        assert_eq!(mouse_spi(0x68), Some(&[3][..]));
        assert_eq!(mouse_spi(0x6C), Some(&[3][..]));
        assert_eq!(mouse_spi(0x66), Some(&[400][..]));
        assert_eq!(mouse_spi(0x62), Some(&[4][..]));
        assert_eq!(mouse_spi(0x64), Some(&[4][..]));
        assert_eq!(mouse_spi(0x70), Some(&[10][..]));
        assert_eq!(mouse_spi(0x201C), Some(&[2][..]));
        assert_eq!(mouse_spi(0x5E), Some(&[0][..]));
        assert_eq!(mouse_spi(0x101C), Some(&[0][..]));
        assert_eq!(mouse_spi(0x3), Some(&[6, 10, 1][..]));
        // A setter is not a query.
        assert_eq!(mouse_spi(0x67), None);
    }
}
