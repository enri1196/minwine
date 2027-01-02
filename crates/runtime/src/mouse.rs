//! The mouse in the runtime (M9 Task 28, D429, D430): SDL's pointer events
//! become pointer records in the input lists, with their point converted
//! once from SDL's logical window units to the physical view; window-bridge
//! operation 107 completes them and answers the mouse's settings.
use crate::{Runtime, dispatch::lock, vm::Host};
use display::topology::View;
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_layer::messages::Message;
use nt_layer::mouse::{Kind, Pointer};
use nt_layer::rawinput::Kind as RawKind;
use nt_layer::windows::Desktop;
use nt_types::abi::Point;
use nt_types::window::{MovePoint, TrackState, mouse as sel};
use platform::video::{Command as Video, WindowEvent};

type R = std::result::Result<u64, u32>;

const VK_SHIFT: usize = 0x10;
const VK_CONTROL: usize = 0x11;
const CS_DBLCLKS: u32 = 0x8;
/// SM_CXDOUBLECLK and SM_CYDOUBLECLK (r1 `sm-cxdoubleclk 4`).
const DOUBLE_CX: i32 = 4;
const DOUBLE_CY: i32 = 4;

/// The centred, aspect-keeping part of `w`'s `l` logical units that
/// `sys::sdl::Owner::present` draws its frame of `n` pixels in while it is
/// fullscreen (D342); `None` when the picture fills the native window, as a
/// Vulkan surface's always does (D1205).
fn fitted(w: &nt_layer::windows::Window, (nw, nh): (i64, i64), (lw, lh): (i64, i64)) -> Option<(i64, i64)> {
    if !w.geo.fullscreen || w.geo.surface || lw * nh == lh * nw {
        return None;
    }
    Some(if lw * nh <= lh * nw { (lw, (lw * nh / nw).max(1)) } else { ((lh * nw / nh).max(1), lh) })
}

/// SDL's point in toplevel `id`'s logical units (fixed point, D429) as a
/// point of the physical view: through the frame (and a fullscreen fit,
/// D342), then the native rectangle's place in the window's view.
pub(crate) fn canonical(ui: &Desktop, id: u64, x: i32, y: i32) -> Option<(i32, i32)> {
    let w = ui.windows.get(id).ok()?;
    let one = i64::from(platform::video::FIXED_ONE);
    let n = w.geo.native_rect();
    let (nw, nh) = w.geo.native_size();
    let (lw, lh) = match w.geo.asked {
        (a, b) if a > 0 && b > 0 => (a, b),
        _ => (nw, nh),
    };
    let (nw, nh, lw, lh) = (i64::from(nw.max(1)), i64::from(nh.max(1)), i64::from(lw.max(1)), i64::from(lh.max(1)));
    let (x, y) = (i64::from(x), i64::from(y));
    let (fx, fy) = if let Some((tw, th)) = fitted(w, (nw, nh), (lw, lh)) {
        let (ox, oy) = ((lw - tw) * one / 2, (lh - th) * one / 2);
        (((x - ox) * nw / tw).clamp(0, nw * one - 1), ((y - oy) * nh / th).clamp(0, nh * one - 1))
    } else {
        (x * nw / lw, y * nh / lh)
    };
    let px = i64::from(w.geo.rect.left + n.left) + fx.div_euclid(one);
    let py = i64::from(w.geo.rect.top + n.top) + fy.div_euclid(one);
    let view = crate::geometry::window_view(&ui.display, w);
    Some(ui.display.topology.point(view, View::Physical, px as i32, py as i32))
}

/// The physical point (`px`, `py`) in toplevel `id`'s logical units, fixed
/// point: the inverse of [`canonical`]; `None` when it is outside the
/// window's surface (D432).
pub(crate) fn logical_of(ui: &Desktop, id: u64, px: i32, py: i32) -> Option<(i32, i32)> {
    let w = ui.windows.get(id).ok()?;
    let one = i64::from(platform::video::FIXED_ONE);
    let view = crate::geometry::window_view(&ui.display, w);
    let (vx, vy) = ui.display.topology.point(View::Physical, view, px, py);
    let n = w.geo.native_rect();
    let (nw, nh) = w.geo.native_size();
    let (fx, fy) = (i64::from(vx - (w.geo.rect.left + n.left)), i64::from(vy - (w.geo.rect.top + n.top)));
    if fx < 0 || fy < 0 || fx >= i64::from(nw) || fy >= i64::from(nh) {
        return None;
    }
    let (lw, lh) = match w.geo.asked {
        (a, b) if a > 0 && b > 0 => (a, b),
        _ => (nw, nh),
    };
    let (nw, nh, lw, lh) = (i64::from(nw.max(1)), i64::from(nh.max(1)), i64::from(lw.max(1)), i64::from(lh.max(1)));
    // The pixel's centre, so the warp lands on it.
    let (fx, fy) = (fx * one + one / 2, fy * one + one / 2);
    let (x, y) = if let Some((tw, th)) = fitted(w, (nw, nh), (lw, lh)) {
        ((lw - tw) * one / 2 + fx * tw / nw, (lh - th) * one / 2 + fy * th / nh)
    } else {
        (fx * lw / nw, fy * lh / nh)
    };
    Some((x as i32, y as i32))
}

/// Toplevel `id`'s surface in the physical view (left, top, right, bottom).
pub(crate) fn surface(ui: &Desktop, id: u64) -> Option<display::Rect> {
    let w = ui.windows.get(id).ok()?;
    let n = w.geo.native_rect();
    let (nw, nh) = w.geo.native_size();
    let r = display::Rect::sized(w.geo.rect.left + n.left, w.geo.rect.top + n.top, nw, nh);
    let view = crate::geometry::window_view(&ui.display, w);
    Some(ui.display.topology.rect(view, View::Physical, &r))
}

/// The virtual screen in the physical view (left, top, right, bottom).
pub(crate) fn screen(ui: &Desktop) -> (i32, i32, i32, i32) {
    let v = ui.display.topology.virtual_screen(View::Physical);
    (v.left, v.top, v.right, v.bottom)
}

/// SDL's relative motion (`dx`, `dy`, toplevel `id`'s logical units,
/// fixed point) in the physical view, still fixed point: the surface's
/// physical size over the logical size it shows (a fullscreen fit's part,
/// D342). No acceleration is applied (D432).
fn physical_delta(ui: &Desktop, id: u64, dx: i32, dy: i32) -> Option<(i64, i64)> {
    let w = ui.windows.get(id).ok()?;
    let (nw, nh) = w.geo.native_size();
    let (lw, lh) = match w.geo.asked {
        (a, b) if a > 0 && b > 0 => (a, b),
        _ => (nw, nh),
    };
    let (nw, nh, lw, lh) = (i64::from(nw.max(1)), i64::from(nh.max(1)), i64::from(lw.max(1)), i64::from(lh.max(1)));
    let (tw, th) = fitted(w, (nw, nh), (lw, lh)).unwrap_or((lw, lh));
    let s = surface(ui, id)?;
    let (sw, sh) = (i64::from(s.width().max(1)), i64::from(s.height().max(1)));
    Some((i64::from(dx) * sw / tw, i64::from(dy) * sh / th))
}

/// Where SDL's relative motion takes the virtual cursor (D432), without
/// moving it: for a low-level hook that sees the event first (D442).
pub(crate) fn virtual_point(ui: &Desktop, id: u64, dx: i32, dy: i32) -> (i32, i32) {
    let one = i64::from(platform::video::FIXED_ONE);
    match physical_delta(ui, id, dx, dy) {
        Some((x, y)) => ui.mouse.virtual_step(x, y, one, screen(ui)).0,
        None => (ui.mouse.x, ui.mouse.y),
    }
}

/// The point of SDL's button or wheel event: the virtual cursor in
/// relative mode (D432), else SDL's point.
pub(crate) fn press_point(ui: &Desktop, id: u64, x: i32, y: i32) -> (i32, i32) {
    if ui.mouse.relative_sent.is_some() {
        return (ui.mouse.x, ui.mouse.y);
    }
    canonical(ui, id, x, y).unwrap_or((ui.mouse.x, ui.mouse.y))
}

/// Toplevel `id`'s client in the physical view.
fn client_rect(ui: &Desktop, id: u64) -> Option<display::Rect> {
    let w = ui.windows.get(id).ok()?;
    let c = ui.windows.screen_client(id).ok()?;
    let view = crate::geometry::window_view(&ui.display, w);
    Some(ui.display.topology.rect(view, View::Physical, &c))
}

/// The toplevel SDL relative mode should be on for (D432, D428 item 3):
/// the foreground state's active toplevel while the process holds the
/// native focus, when a raw mouse is registered with RIDEV_NOLEGACY or
/// RIDEV_CAPTUREMOUSE, or the cursor is hidden (D369) and the clip lies
/// inside that window's client.
pub(crate) fn wanted_relative(ui: &Desktop) -> Option<u64> {
    if !ui.input.keyboard {
        return None;
    }
    let root = ui.windows.root(ui.input.foreground_window()).ok().filter(|&r| r != 0)?;
    if ui.raw.captures_mouse() {
        return Some(root);
    }
    // A foreground exclusive DirectInput mouse acquired on it (D463).
    if ui.dinput.exclusive_mouse(&crate::dinput::focus(ui)) == Some(root) {
        return Some(root);
    }
    let (l, t, r, b) = ui.mouse.clip?;
    let c = client_rect(ui, root)?;
    (ui.cursors.hidden() && l >= c.left && t >= c.top && r <= c.right && b <= c.bottom).then_some(root)
}

/// The SDL commands that bring relative mode and the confinement to what
/// the process asks now (D432), recording them as sent; empty when nothing
/// changed. In order: leaving relative mode (and the pointer back at the
/// virtual cursor), the confinement, entering relative mode. The flag is
/// set when a confinement sent reaches outside the surface.
pub(crate) fn pointer_plan(ui: &mut Desktop) -> (Vec<Video>, bool) {
    let mut out = Vec::new();
    let want_relative = wanted_relative(ui);
    let sent_relative = ui.mouse.relative_sent;
    if let Some(old) = sent_relative.filter(|&old| want_relative != Some(old)) {
        out.push(Video::RelativeMouse { id: old, on: false });
        // SDL puts the pointer back at its own idea of it: the virtual
        // cursor is the process's. Not after a focus loss: the pointer is
        // another client's then.
        if ui.input.keyboard
            && let Some((x, y)) = logical_of(ui, old, ui.mouse.x, ui.mouse.y)
        {
            out.push(Video::Warp { id: old, x, y });
        }
    }
    ui.mouse.relative_sent = want_relative;
    // The confinement: the clip's part inside the foreground toplevel's
    // surface while the process has the native focus, in that toplevel's
    // logical units. When no clip is active, a focused fullscreen window
    // with a hidden cursor still confines to its surface so fast motion
    // cannot escape onto an adjacent monitor before SetCursorPos runs.
    let fg = ui.input.foreground_window();
    let root = ui.windows.root(fg).unwrap_or(0);
    let mut beyond = false;
    // The surface only when a clip can use it: it walks the topology.
    let clip = ui.mouse.clip.filter(|_| ui.input.keyboard && root != 0);
    let want = match (clip, clip.and_then(|_| surface(ui, root))) {
        (Some((l, t, r, b)), Some(s)) => {
            // An empty clip rectangle (l == r or t == b) pins to (l - 1, t - 1)
            // in nt_layer::mouse::clipped; give it a 1x1 physical rect so
            // intersection and Wayland confinement still hold.
            let (cl, cr) = if l == r {
                let px = l.saturating_sub(1);
                (px, px.saturating_add(1))
            } else {
                (l, r)
            };
            let (ct, cb) = if t == b {
                let py = t.saturating_sub(1);
                (py, py.saturating_add(1))
            } else {
                (t, b)
            };
            let c = display::Rect::new(cl, ct, cr, cb);
            let i = c.intersect(&s);
            beyond = i != c;
            let tl = logical_of(ui, root, i.left, i.top);
            let br = logical_of(ui, root, i.right - 1, i.bottom - 1);
            match (tl, br, i.is_empty()) {
                (Some((x0, y0)), Some((x1, y1)), false) => {
                    let one = platform::video::FIXED_ONE;
                    let (x0, y0, x1, y1) = (x0 / one, y0 / one, x1 / one, y1 / one);
                    Some((root, (x0, y0, (x1 - x0 + 1).max(1), (y1 - y0 + 1).max(1))))
                }
                _ => None,
            }
        }
        (None, _) if ui.input.keyboard && root != 0 && ui.cursors.hidden() => {
            // The surface covers its output (D995): the output's logical
            // size, which holds before the compositor's first E::Size too.
            ui.windows.get(root).ok().filter(|w| w.geo.fullscreen).map(|w| {
                let out = ui.display.topology.get(w.geo.fullscreen_monitor).map(|m| m.output.logical);
                let (lw, lh) = match (out, w.geo.asked) {
                    (Some(o), _) if o.width() > 0 && o.height() > 0 => (o.width(), o.height()),
                    (_, (a, b)) if a > 0 && b > 0 => (a, b),
                    _ => w.geo.native_size(),
                };
                (root, (0, 0, lw.max(1), lh.max(1)))
            })
        }
        _ => None,
    };
    let sent = ui.mouse.rect_sent;
    let mut confined = false;
    if want != sent {
        ui.mouse.rect_sent = want;
        if let Some((old, _)) = sent
            && want.is_none_or(|(id, _)| id != old)
        {
            out.push(Video::MouseRect { id: old, rect: None });
        }
        if let Some((id, rect)) = want {
            out.push(Video::MouseRect { id, rect: Some(rect) });
            confined = beyond;
        }
    }
    if let Some(new) = want_relative
        && sent_relative != Some(new)
    {
        ui.mouse.virtual_reset();
        out.push(Video::RelativeMouse { id: new, on: true });
    }
    // An injected move's (D1208); under the pointer lock there is nothing
    // to warp.
    if let Some((id, x, y)) = ui.mouse.warp.take()
        && want_relative.is_none()
    {
        out.push(Video::Warp { id, x, y });
    }
    (out, confined)
}

/// Everything [`pointer_plan`] reads to decide what it wants, with what it
/// last recorded as sent (D432, D995): two states with equal keys want the
/// same relative mode and confinement. Taken right after a plan, the sent
/// half equals the wanted half, so every state with that key has an empty
/// plan, and the plan can be skipped while the key stays the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PointerKey {
    keyboard: bool,
    foreground: u64,
    root: u64,
    captures: bool,
    exclusive: Option<u64>,
    clip: Option<(i32, i32, i32, i32)>,
    hidden: bool,
    relative_sent: Option<u64>,
    rect_sent: Option<(u64, (i32, i32, i32, i32))>,
    /// The foreground toplevel's geometry as the plan reads it: its
    /// surface, client, logical size and fullscreen state, and its view.
    /// `None` when the plan reads none of it, which the fields above
    /// decide: no native focus, no foreground toplevel, or neither a clip
    /// nor a hidden cursor.
    root_geo: Option<RootGeo>,
    /// The monitors' rectangles in every view follow the topology.
    topology: u64,
    /// An injected move's warp not yet sent (D1208).
    warp: Option<(u64, i32, i32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RootGeo {
    rect: display::Rect,
    client: display::Rect,
    bar: i32,
    scroll: (i32, i32),
    own_frame: bool,
    asked: (i32, i32),
    fullscreen: bool,
    fullscreen_monitor: u64,
    view: View,
}

/// [`pointer_plan`]'s inputs now; no topology walk and no allocation.
pub(crate) fn pointer_key(ui: &Desktop) -> PointerKey {
    let foreground = ui.input.foreground_window();
    let root = ui.windows.root(foreground).unwrap_or(0);
    let hidden = ui.cursors.hidden();
    // The plan reads the toplevel's geometry only for a clip (the client,
    // the surface) or a hidden cursor (a fullscreen surface).
    let reads_geo = ui.input.keyboard && root != 0 && (ui.mouse.clip.is_some() || hidden);
    let root_geo = reads_geo.then(|| ui.windows.get(root).ok()).flatten().map(|w| RootGeo {
        rect: w.geo.rect,
        client: w.geo.client,
        bar: w.geo.bar,
        scroll: w.geo.scroll,
        own_frame: w.geo.own_frame,
        asked: w.geo.asked,
        fullscreen: w.geo.fullscreen,
        fullscreen_monitor: w.geo.fullscreen_monitor,
        view: crate::geometry::window_view(&ui.display, w),
    });
    PointerKey {
        keyboard: ui.input.keyboard,
        foreground,
        root,
        captures: ui.raw.captures_mouse(),
        exclusive: ui.dinput.exclusive_mouse(&crate::dinput::focus(ui)),
        clip: ui.mouse.clip,
        hidden,
        relative_sent: ui.mouse.relative_sent,
        rect_sent: ui.mouse.rect_sent,
        root_geo,
        topology: ui.display.topology.generation,
        warp: ui.mouse.warp,
    }
}

thread_local! {
    /// The key this thread took after its last [`pointer_plan`].
    static PLANNED: std::cell::Cell<Option<PointerKey>> = const { std::cell::Cell::new(None) };
}

/// [`pointer_plan`] unless nothing it reads changed since this thread's
/// last plan (a message loop's empty PeekMessage, D600): `None` then, as
/// the plan would have been empty. A key is a property of the state alone,
/// so a plan made on another thread in between needs no notice: its changes
/// are in the key.
pub(crate) fn pointer_plan_if_changed(ui: &mut Desktop) -> Option<(Vec<Video>, bool)> {
    if PLANNED.with(std::cell::Cell::get) == Some(pointer_key(ui)) {
        return None;
    }
    let plan = pointer_plan(ui);
    PLANNED.with(|p| p.set(Some(pointer_key(ui))));
    Some(plan)
}

/// SetCursorPos in relative mode (D432): the virtual cursor takes the
/// point (`px`, `py`, physical, already clamped) with no warp, and a move
/// record follows as after a warp, unless RIDEV_NOLEGACY or an exclusive
/// DirectInput mouse (D463) leaves the mouse without legacy messages.
pub(crate) fn relative_set_pos(ui: &mut Desktop, px: i32, py: i32, now: u64, errors: &mut Vec<String>) {
    let Some(id) = ui.mouse.relative_sent else { return };
    (ui.mouse.x, ui.mouse.y) = (px, py);
    ui.mouse.known = true;
    ui.mouse.virtual_reset();
    if !crate::rawinput::nolegacy(ui, RawKind::Mouse) {
        record(ui, id, Kind::Move, 0, now, errors);
    }
}

/// The cursor (physical) in thread `tid`'s view.
pub(crate) fn view_point(ui: &Desktop, tid: u32, x: i32, y: i32) -> (i32, i32) {
    ui.display.topology.point(View::Physical, ui.display.thread_view(tid), x, y)
}

/// A point as MAKELPARAM of signed 16-bit values, sign-extended from 32
/// bits as 64-bit Windows does (r2 `capture-negative-lparam`).
pub(crate) fn pack(x: i32, y: i32) -> u64 {
    i64::from(((x as u32) & 0xFFFF | ((y as u32) & 0xFFFF) << 16) as i32) as u64
}

/// Where a pointer event goes before hit testing (D430): the capture
/// window of the foreground state, else the toplevel SDL gave it to.
pub(crate) fn route(ui: &Desktop, id: u64) -> Option<(u32, u64, bool)> {
    let fg = ui.input.foreground_window();
    if let Ok(f) = ui.windows.get(fg) {
        let cap = ui.input.state(f.owner.tid).capture;
        if let Ok(c) = ui.windows.get(cap) {
            return Some((c.owner.tid, cap, true));
        }
    }
    let w = ui.windows.get(id).ok()?;
    Some((w.owner.tid, id, false))
}

/// GetMessageExtraInfo's value for SDL's source (D429).
pub(crate) fn extra_of(source: u8) -> u64 {
    match source {
        platform::video::SOURCE_PEN => nt_layer::mouse::EXTRA_PEN,
        platform::video::SOURCE_TOUCH => nt_layer::mouse::EXTRA_TOUCH,
        _ => 0,
    }
}

/// Queue a pointer record of `kind` for SDL window `id`.
fn record(ui: &mut Desktop, id: u64, kind: Kind, extra: u64, now: u64, errors: &mut Vec<String>) {
    record_at(ui, id, kind, (extra, now as u32, false), now, errors);
}

/// [`record`] with the extra information and the time stamp of its event, and
/// whether a program made it.
pub(crate) fn record_at(
    ui: &mut Desktop,
    id: u64,
    kind: Kind,
    (extra, time, synthetic): (u64, u32, bool),
    now: u64,
    errors: &mut Vec<String>,
) {
    let Some((tid, root, captured)) = route(ui, id) else { return };
    let kind = ui.mouse.told(kind);
    let p = Pointer { kind, root, captured, x: ui.mouse.x, y: ui.mouse.y, buttons: ui.mouse.mk(), replay: false };
    let m = Message {
        hwnd: root,
        message: p.base(),
        wparam: p.wparam(),
        time,
        x: p.x,
        y: p.y,
        extra,
        synthetic,
        pointer: Some(p),
        ..Message::default()
    };
    if let Err(e) = ui.queues.pointer(tid, m, now) {
        errors.push(format!("pointer input for thread {tid}: error {e}"));
    }
}

/// The press that ended a menu, given back (D446, MOUSE REPLAY): a new
/// record of `button` going down at the cursor, for the toplevel under the
/// pointer, routed as [`route`] routes now (the menu's capture is gone),
/// ahead of that thread's other input. The button and double-click state
/// stay as the first record left them. False when the pointer is over no
/// surface of the process.
pub(crate) fn replay(ui: &mut Desktop, button: u8, now: u64) -> bool {
    let button = button.min(4);
    let over = ui.mouse.over;
    if over == 0 {
        return false;
    }
    let Some((tid, root, captured)) = route(ui, over) else { return false };
    let mk = nt_layer::mouse::BUTTONS[usize::from(button)].1;
    let p = Pointer {
        kind: Kind::Button(button, true),
        root,
        captured,
        x: ui.mouse.x,
        y: ui.mouse.y,
        buttons: ui.mouse.mk() | mk,
        replay: true,
    };
    let m = Message {
        hwnd: root,
        message: p.base(),
        wparam: p.wparam(),
        time: now as u32,
        x: p.x,
        y: p.y,
        pointer: Some(p),
        ..Message::default()
    };
    ui.queues.pointer_front(tid, m, now).is_ok()
}

/// WM_MOUSELEAVE (or WM_NCMOUSELEAVE) to tracked windows the pointer left
/// (D430).
pub(crate) fn post_leaves(ui: &mut Desktop, left: Vec<(u32, u64, bool)>, now: u64) {
    for (tid, hwnd, nonclient) in left {
        let message = if nonclient { nt_layer::mouse::WM_NCMOUSELEAVE } else { nt_layer::mouse::WM_MOUSELEAVE };
        let (x, y) = view_point(ui, tid, ui.mouse.x, ui.mouse.y);
        let m = Message { hwnd, message, time: now as u32, x, y, ..Message::default() };
        let _ = ui.queues.post(tid, m, now);
    }
}

/// A button on toplevel `id` that makes no message (RIDEV_NOLEGACY, an
/// exclusive DirectInput mouse): the key state follows (D431).
pub(crate) fn unseen_button(ui: &mut Desktop, id: u64, button: u8, down: bool) {
    let Some((tid, ..)) = route(ui, id) else { return };
    let kind = ui.mouse.told(Kind::Button(button, down));
    let p = Pointer { kind, root: id, captured: false, x: 0, y: 0, buttons: 0, replay: false };
    let m = Message { message: p.base(), wparam: p.wparam(), ..Message::default() };
    ui.input.key_removed(tid, &m);
}

/// Is `e` the compositor's motion after an injected move's warp (D1208)?
/// The move was delivered when it was injected.
pub(crate) fn injected_echo(ui: &mut Desktop, e: &WindowEvent, now: u64) -> bool {
    let WindowEvent::PointerMotion { id, x, y, relative: false, .. } = *e else { return false };
    id != 0 && canonical(ui, id, x, y).is_some_and(|at| ui.mouse.echo(at, now))
}

/// SDL's pointer events (D429); false for any other event.
pub(crate) fn pointer_event(ui: &mut Desktop, e: &WindowEvent, now: u64, errors: &mut Vec<String>) -> bool {
    let at = |ui: &mut Desktop, id: u64, x: i32, y: i32| {
        if let Some((cx, cy)) = canonical(ui, id, x, y) {
            ui.mouse.x = cx;
            ui.mouse.y = cy;
            ui.mouse.known = true;
        }
    };
    match *e {
        WindowEvent::PointerMotion { id, x, y, dx, dy, relative, source } => {
            if id == 0 {
                return true;
            }
            if relative {
                // SDL relative mode (D432): the deltas move the virtual
                // cursor; SDL's own position means nothing under the lock.
                if let Some((px, py)) = physical_delta(ui, id, dx, dy) {
                    let v = screen(ui);
                    ui.mouse.virtual_move(px, py, i64::from(platform::video::FIXED_ONE), v);
                }
            } else {
                at(ui, id, x, y);
            }
            ui.mouse.over = id;
            ui.mouse.stepped(now as u32, extra_of(source));
            // Raw input first (D431): SDL relative mode's unaccelerated
            // deltas, else the absolute place.
            ui.raw.relative = relative;
            let rel = relative.then(|| ui.raw.relative_motion(dx, dy, platform::video::FIXED_ONE));
            let data = crate::rawinput::mouse_data(ui, rel, 0, 0);
            if !crate::rawinput::deliver(ui, RawKind::Mouse, data, now, errors) {
                record(ui, id, Kind::Move, extra_of(source), now, errors);
            }
        }
        WindowEvent::PointerButton { id, button, down, x, y, source } => {
            if id == 0 {
                return true;
            }
            // In relative mode a press acts at the virtual cursor (D432).
            if ui.mouse.relative_sent.is_none() {
                at(ui, id, x, y);
            }
            ui.mouse.button(button, down);
            let data = crate::rawinput::mouse_data(ui, None, nt_layer::rawinput::button_flags(button, down), 0);
            if !crate::rawinput::deliver(ui, RawKind::Mouse, data, now, errors) {
                record(ui, id, Kind::Button(button, down), extra_of(source), now, errors);
            } else {
                unseen_button(ui, id, button, down);
            }
        }
        WindowEvent::PointerWheel { id, x, y, wheel_x, wheel_y } => {
            if id == 0 {
                return true;
            }
            if ui.mouse.relative_sent.is_none() {
                at(ui, id, x, y);
            }
            for (horizontal, milli) in [(false, wheel_y), (true, wheel_x)] {
                if milli == 0 {
                    continue;
                }
                // The raw wheel: one record per SDL event, never coalesced.
                let units = ui.raw.wheel_units(horizontal, milli);
                let nolegacy = crate::rawinput::nolegacy(ui, RawKind::Mouse);
                if units != 0 {
                    use nt_layer::rawinput::{RI_MOUSE_HWHEEL, RI_MOUSE_WHEEL};
                    let flag = if horizontal { RI_MOUSE_HWHEEL } else { RI_MOUSE_WHEEL };
                    let data = crate::rawinput::mouse_data(ui, None, flag, units as i16 as u16);
                    crate::rawinput::deliver(ui, RawKind::Mouse, data, now, errors);
                }
                let d = ui.mouse.wheel(id, horizontal, milli);
                if d != 0 && !nolegacy {
                    record(ui, id, Kind::Wheel(horizontal, d), 0, now, errors);
                }
            }
        }
        WindowEvent::PointerFocus { id, inside } => {
            if inside {
                ui.mouse.over = id;
            } else if ui.mouse.over == id {
                // Off the process's surfaces: every tracked leave is due.
                let left = ui.mouse.left_process();
                post_leaves(ui, left, now);
            }
        }
        WindowEvent::Pointers(present) => crate::rawinput::device_change(ui, RawKind::Mouse, present, now),
        WindowEvent::PointerIgnored => {}
        _ => return false,
    }
    true
}

impl<H: Host> Runtime<H> {
    pub(crate) fn mouse_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == nt_types::window::MOUSE).then(|| {
            let r = self.mouse_op(a);
            // Relative mode and the confinement follow registrations, clips
            // and the cursor (D432); a completion changes none of them.
            if a[0] != sel::COMPLETE {
                self.sync_pointer();
            }
            r
        })
    }

    fn mouse_op(&self, a: [u64; 12]) -> R {
        match a[0] {
            sel::COMPLETE => self.complete(a[1], a[2] as i64, a[3]),
            sel::GET_DOUBLE_TIME => Ok(u64::from(lock(&self.windows).mouse.double_time)),
            sel::SET_DOUBLE_TIME => {
                lock(&self.windows).mouse.set_double_time(a[1] as u32);
                Ok(1)
            }
            sel::SWAP => {
                let mut ui = lock(&self.windows);
                let old = ui.mouse.swapped;
                if a[1] != 0 {
                    ui.mouse.swapped = a[2] != 0;
                }
                Ok(u64::from(old))
            }
            sel::TRACK => self.track(a[1], a[2] as u32, a[3] as u32),
            sel::GET_POS => self.get_pos(a[1], a[2] != 0),
            sel::SET_POS => self.set_pos(a[1] as i32, a[2] as i32, a[3] != 0),
            sel::CLIP => self.clip(a[1]),
            sel::GET_CLIP => self.get_clip(a[1]),
            sel::LAST_INPUT => {
                let now = self.now_ms();
                Ok(*lock(&self.windows).input.last_input.get_or_insert(now))
            }
            sel::REPLAY => {
                let now = self.now_ms();
                Ok(u64::from(replay(&mut lock(&self.windows), a[1] as u8, now)))
            }
            sel::RAW_REGISTER..=sel::RAW_BUFFER => self.raw_call(a),
            sel::SEND_INPUT => self.send_input(a[1], a[2]),
            sel::HELD => {
                self.release_held();
                Ok(u64::from(lock(&self.windows).hooks.holding()))
            }
            sel::HISTORY => self.history((a[1] as i32, a[2] as i32), a[3] as u32, a[4], a[5] as usize, a[6] != 0),
            // A refusal sets no last error (native run r2, for another thread's
            // unblocking; for a second block it is inferred).
            sel::BLOCK => Ok(u64::from(lock(&self.windows).input.block(self.tid(), a[1] != 0))),
            sel::TRACK_QUERY => {
                let tid = self.tid();
                let t = lock(&self.windows).mouse.tracks.get(&tid).copied();
                let v = t.map_or(TrackState::default(), |t| TrackState {
                    flags: u64::from(t.flags()),
                    hwnd: t.hwnd,
                    hover: u64::from(t.hover.unwrap_or(0)),
                });
                self.mem.write_pod(GuestPtr::new(a[1]), &v).map_err(|_| 998u32)?;
                Ok(1)
            }
            _ => Err(87),
        }
    }

    /// The caller's view, or the physical one.
    fn caller_view(&self, ui: &Desktop, physical: bool) -> View {
        if physical { View::Physical } else { ui.display.thread_view(self.tid()) }
    }

    fn write_point(&self, at: u64, x: i32, y: i32) -> R {
        self.mem.write_pod(GuestPtr::new(at), &Point { x, y }).map_err(|_| 998u32)?;
        Ok(1)
    }

    /// GetCursorPos (D432): the last point seen over the process's
    /// surfaces (or set), in the caller's view.
    fn get_pos(&self, at: u64, physical: bool) -> R {
        let (x, y, stale) = {
            let ui = lock(&self.windows);
            let view = self.caller_view(&ui, physical);
            let (x, y) = ui.display.topology.point(View::Physical, view, ui.mouse.x, ui.mouse.y);
            (x, y, ui.mouse.over == 0 && ui.mouse.known)
        };
        if stale {
            self.restriction(
                "cursor-position-stale",
                "absent",
                "the pointer is over another client; GetCursorPos answers the last point seen over the process",
            );
        }
        self.write_point(at, x, y)
    }

    /// GetMouseMovePointsEx (D1317), in the caller's view: coordinates in
    /// their low 16 bits (Learn's example takes a negative one back from
    /// those).
    fn history(&self, at: (i32, i32), time: u32, out: u64, n: usize, high: bool) -> R {
        const ERROR_POINT_NOT_FOUND: u32 = 1171;
        let steps = {
            let ui = lock(&self.windows);
            let view = self.caller_view(&ui, false);
            let s = ui.display.topology.virtual_screen(view);
            let steps = ui
                .mouse
                .trail
                .up_to(at, time, n.min(nt_layer::mouse_trail::KEPT), |x, y| {
                    ui.display.topology.point(View::Physical, view, x, y)
                })
                .ok_or(ERROR_POINT_NOT_FOUND)?;
            let place = |x: i32, y: i32| {
                if high {
                    nt_layer::rawinput::normalized(x, y, s.left, s.top, s.width(), s.height())
                } else {
                    (x & 0xFFFF, y & 0xFFFF)
                }
            };
            let point = |s: nt_layer::mouse_trail::Step| {
                let (x, y) = place(s.x, s.y);
                MovePoint { x, y, time: s.time, reserved: 0, extra: s.extra }
            };
            steps.into_iter().map(point).collect::<Vec<_>>()
        };
        let out = GuestPtr::<MovePoint>::new(out);
        for (i, p) in steps.iter().enumerate() {
            self.mem
                .write_pod(GuestPtr::new(out.addr() + (i * size_of::<MovePoint>()) as u64), p)
                .map_err(|_| 998u32)?;
        }
        Ok(steps.len() as u64)
    }

    /// SetCursorPos (D432, r1 `cursor-*`): clamped to the clip and the
    /// virtual screen; a warp inside the surface the pointer is over,
    /// else ERROR_ACCESS_DENIED.
    fn set_pos(&self, x: i32, y: i32, physical: bool) -> R {
        let now = self.now_ms();
        let warp = {
            let mut ui = lock(&self.windows);
            let view = self.caller_view(&ui, physical);
            let (px, py) = ui.display.topology.point(view, View::Physical, x, y);
            let (px, py) = ui.mouse.bounded(px, py, screen(&ui));
            if ui.mouse.relative_sent.is_some() {
                // DirectInput sees no motion from SetCursorPos (r2 `dm-*`).
                ui.dinput.pointer_at((px, py));
                let mut errors = Vec::new();
                relative_set_pos(&mut ui, px, py, now, &mut errors);
                drop(ui);
                for e in errors {
                    self.log(&e);
                }
                return Ok(1);
            }
            let over = ui.mouse.over;
            match logical_of(&ui, over, px, py) {
                Some((lx, ly)) if over != 0 => {
                    ui.mouse.x = px;
                    ui.mouse.y = py;
                    ui.dinput.pointer_at((px, py));
                    Some((over, lx, ly))
                }
                _ => None,
            }
        };
        let Some((id, lx, ly)) = warp else {
            self.restriction(
                "cursor-warp-outside",
                "absent",
                "SetCursorPos outside the surface the pointer is over: the compositor cannot move the pointer there",
            );
            return Err(5);
        };
        if !self.video(Video::Warp { id, x: lx, y: ly }) {
            self.log(&format!("SDL warp in {id:#x} failed"));
        }
        Ok(1)
    }

    /// ClipCursor (D432, r1 and r2 `clip-*`).
    fn clip(&self, at: u64) -> R {
        let rect = if at == 0 {
            None
        } else {
            let b = self.mem.read_vec(at, 16).map_err(|_| 998u32)?;
            Some(display::Rect::from_bytes(b.as_slice().try_into().expect("16 bytes")))
        };
        {
            let mut ui = lock(&self.windows);
            match rect {
                None => ui.mouse.clip = None,
                Some(r) => {
                    // A rectangle needs the foreground (r1 0 5, r2 1 0).
                    if ui.input.foreground_window() == 0 {
                        return Err(5);
                    }
                    if r.left > r.right || r.top > r.bottom {
                        // Inverted: no clip (r2 `getclip-after-fg-inverted`).
                        ui.mouse.clip = None;
                    } else {
                        let view = ui.display.thread_view(self.tid());
                        let v = ui.display.topology.virtual_screen(view);
                        let c = display::Rect::new(
                            r.left.max(v.left),
                            r.top.max(v.top),
                            r.right.min(v.right),
                            r.bottom.min(v.bottom),
                        );
                        let p = ui.display.topology.rect(view, View::Physical, &c);
                        ui.mouse.clip = Some((p.left, p.top, p.right, p.bottom));
                        let (x, y) = ui.mouse.clipped(ui.mouse.x, ui.mouse.y);
                        (ui.mouse.x, ui.mouse.y) = (x, y);
                    }
                }
            }
        }
        self.sync_pointer();
        Ok(1)
    }

    /// GetClipCursor: the clip, or the virtual screen, in the caller's view.
    fn get_clip(&self, at: u64) -> R {
        let r = {
            let ui = lock(&self.windows);
            let view = ui.display.thread_view(self.tid());
            match ui.mouse.clip {
                Some((l, t, r, b)) => ui.display.topology.rect(View::Physical, view, &display::Rect::new(l, t, r, b)),
                None => ui.display.topology.virtual_screen(view),
            }
        };
        self.mem.write(at, &r.to_bytes()).map_err(|_| 998u32)?;
        Ok(1)
    }

    /// SDL's pointer state follows the process's (D432, D418's pattern):
    /// relative mode and the confinement, each sent only when it changed
    /// ([`pointer_plan`]).
    pub(crate) fn sync_pointer(&self) {
        let plan = pointer_plan(&mut lock(&self.windows));
        self.send_pointer_plan(plan);
    }

    /// Send what [`pointer_plan`] found.
    pub(crate) fn send_pointer_plan(&self, (commands, beyond): (Vec<Video>, bool)) {
        if beyond {
            self.restriction(
                "clip-beyond-surface",
                "absent",
                "ClipCursor's rectangle reaches outside the process's surface; the pointer is confined to the part \
                 inside it",
            );
        }
        // A window already gone takes nothing: SDL ended its modes with it.
        for c in commands {
            self.video(c);
        }
    }

    /// TrackMouseEvent (D430): leave at once when the pointer is not
    /// there; a hover is watched by a timer on the window.
    fn track(&self, hwnd: u64, flags: u32, hover: u32) -> R {
        use nt_layer::mouse::{TME_CANCEL, TME_HOVER};
        // The desktop window is accepted (r1 to r4 `tme-desktop 1 0`, D447).
        // It belongs to no thread of the process, so no request is kept:
        // its leave and hover could reach no procedure here.
        if hwnd == crate::geometry::DESKTOP_HWND {
            return Ok(1);
        }
        let tid = self.tid();
        let now = self.now_ms();
        let mut ui = lock(&self.windows);
        let owner = ui.windows.get(hwnd).map_err(|_| 1400u32)?.owner.tid;
        let at = view_point(&ui, owner, ui.mouse.x, ui.mouse.y);
        if ui.mouse.track(tid, hwnd, flags, hover, at, now) {
            let nonclient = flags & nt_layer::mouse::TME_NONCLIENT != 0;
            post_leaves(&mut ui, vec![(tid, hwnd, nonclient)], now);
        }
        if flags & TME_HOVER != 0 && flags & TME_CANCEL == 0 {
            let ms = ui.mouse.tracks.get(&tid).and_then(|t| t.hover).unwrap_or(nt_layer::mouse::HOVER_TIME);
            ui.queues.set_timer(owner, hwnd, sel::HOVER_TIMER, ms.max(10), 0, now);
        }
        Ok(1)
    }

    /// The hover timer of `hwnd` fired for thread `tid` (D430): WM_MOUSEHOVER
    /// once the pointer rested there for the hover time.
    pub(crate) fn hover_timer(&self, tid: u32, hwnd: u64) {
        let now = self.now_ms();
        let mut ui = lock(&self.windows);
        let due = ui.mouse.hover_due(tid, hwnd, now);
        let still = ui.mouse.tracks.get(&tid).is_some_and(|t| t.hwnd == hwnd && t.hover.is_some());
        if !still {
            ui.queues.kill_timer(tid, hwnd, sel::HOVER_TIMER);
        }
        let Some((x, y)) = due else { return };
        let Ok((ox, oy)) = self.client_origin(&ui, tid, hwnd) else { return };
        let mk = ui.mouse.mk();
        let m = Message {
            hwnd,
            message: nt_layer::mouse::WM_MOUSEHOVER,
            wparam: mk,
            lparam: pack(x - ox, y - oy),
            time: now as u32,
            x,
            y,
            ..Message::default()
        };
        let _ = ui.queues.post(tid, m, now);
    }

    /// The calling thread's first pointer record is complete (D430): its
    /// message, or nothing.
    fn complete(&self, target: u64, hit: i64, flags: u64) -> R {
        let tid = self.tid();
        let now = self.now_ms();
        let mut ui = lock(&self.windows);
        let Some(m) = ui.queues.queue(tid).and_then(|q| q.first_pointer()) else { return Ok(0) };
        let Some(p) = m.pointer else { return Ok(0) };
        let done = if flags & sel::COMPLETE_DROP != 0 { None } else { self.finished(&mut ui, &m, &p, target, hit) };
        if let Some((to, d)) = &done {
            // TrackMouseEvent: the windows the pointer left, the hover's
            // resting point (D430).
            let client = nt_layer::mouse::is_mouse(d.message) && d.message >= 0x200;
            let left = ui.mouse.moved_to(d.hwnd, client);
            post_leaves(&mut ui, left, now);
            if p.kind == Kind::Move {
                let at = view_point(&ui, *to, p.x, p.y);
                ui.mouse.rest(d.hwnd, at, now);
            }
        }
        Ok(u64::from(ui.queues.complete(tid, done, now)))
    }

    /// The message record `m` completes to on `target` with `hit`, and the
    /// thread it belongs to.
    fn finished(&self, ui: &mut Desktop, m: &Message, p: &Pointer, target: u64, hit: i64) -> Option<(u32, Message)> {
        let w = ui.windows.get(target).ok()?;
        let (to, class) = (w.owner.tid, w.class);
        let dblclks = ui.windows.class(class).is_ok_and(|c| c.style & CS_DBLCLKS != 0);
        let keys = ui.input.state(to).keys;
        let mut wparam = p.wparam();
        if keys.0[VK_SHIFT] & 0x80 != 0 {
            wparam |= nt_layer::mouse::MK_SHIFT;
        }
        if keys.0[VK_CONTROL] & 0x80 != 0 {
            wparam |= nt_layer::mouse::MK_CONTROL;
        }
        let (sx, sy) = view_point(ui, to, p.x, p.y);
        let mut message = p.base();
        let client = p.captured || hit == nt_layer::mouse::HTCLIENT || matches!(p.kind, Kind::Wheel(..));
        let lparam = if matches!(p.kind, Kind::Wheel(..)) {
            pack(sx, sy)
        } else if client {
            let (ox, oy) = self.client_origin(ui, to, target).ok()?;
            pack(sx - ox, sy - oy)
        } else {
            // A non-client message: the hit code in wParam's low word.
            message = message - 0x200 + 0xA0;
            let x = if matches!(p.kind, Kind::Button(3..=4, _)) { wparam & 0xFFFF_0000 } else { 0 };
            wparam = x | (hit as u64 & 0xFFFF);
            pack(sx, sy)
        };
        // A replayed press (D446) is no second click of the first.
        if let Kind::Button(b, true) = p.kind
            && !p.replay
            && ui.mouse.press(b, target, u64::from(m.time), (sx, sy), dblclks, (DOUBLE_CX, DOUBLE_CY))
        {
            message += 2;
        }
        Some((
            to,
            Message {
                hwnd: target,
                message,
                wparam,
                lparam,
                time: m.time,
                x: sx,
                y: sy,
                extra: m.extra,
                synthetic: m.synthetic,
                ..Message::default()
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_layer::CallCtx;
    use nt_layer::messages::{Filter, Next};
    use nt_layer::sync::Engine;
    use nt_layer::windows::{Class, Phase};

    /// A visible, unaware top-level window of thread 2 at (100, 50), its
    /// client 240 by 200 with no menu bar, SDL's logical size the same.
    fn desktop() -> (Desktop, u64, Engine) {
        let engine = Engine::new();
        let mut ui = Desktop::default();
        ui.display.known = true;
        ui.display.topology.update(&crate::geometry::stand_in());
        let ctx = CallCtx { pid: 1, tid: 2 };
        ui.queues.create(ctx.tid, engine.ready_source());
        let class = Class {
            pid: 1,
            instance: 1,
            name: "m".into(),
            proc: 1,
            style: 0,
            class_extra: Vec::new(),
            window_extra: 0,
            icon: 0,
            cursor: 0,
            brush: 0,
            menu: 0,
            small_icon: 0,
            live: 0,
            unicode: true,
            system: false,
        };
        let atom = ui.windows.register(class).unwrap();
        let hwnd = ui.windows.reserve(atom, ctx, 0x1000_0000, 0, 100, 50, 240).unwrap();
        let w = ui.windows.get_mut(hwnd).unwrap();
        w.phase = Phase::Live;
        w.visible = true;
        w.geo.context = Some(display::dpi::Context::of(display::dpi::Awareness::Unaware, 96));
        w.geo.rect = display::Rect::new(100, 50, 340, 250);
        w.geo.client = display::Rect::new(0, 0, 240, 200);
        w.geo.asked = (240, 200);
        (ui, hwnd, engine)
    }

    fn fixed(v: f64) -> i32 {
        (v * f64::from(platform::video::FIXED_ONE)).round() as i32
    }

    #[test]
    fn sdl_points_convert_once_through_the_frame_and_a_fullscreen_fit() {
        let (mut ui, hwnd, _e) = desktop();
        // 1:1, fractions down (D429).
        assert_eq!(canonical(&ui, hwnd, fixed(10.7), fixed(0.2)), Some((110, 50)));
        // A per-monitor-like buffer: the frame twice SDL's logical size.
        ui.windows.get_mut(hwnd).unwrap().geo.asked = (120, 100);
        assert_eq!(canonical(&ui, hwnd, fixed(10.0), fixed(5.0)), Some((120, 60)));
        // A fullscreen window of an emulated 800x600 on a 1920x1080 output:
        // the centred 1440x1080 part maps to the frame (D342's fit).
        let w = ui.windows.get_mut(hwnd).unwrap();
        w.geo.fullscreen = true;
        w.geo.rect = display::Rect::new(0, 0, 800, 600);
        w.geo.client = display::Rect::new(0, 0, 800, 600);
        w.geo.asked = (1920, 1080);
        assert_eq!(canonical(&ui, hwnd, fixed(960.0), fixed(540.0)), Some((400, 300)));
        // The black border maps to the nearest edge.
        assert_eq!(canonical(&ui, hwnd, fixed(10.0), fixed(0.0)), Some((0, 0)));
        // A Vulkan surface's picture fills the native window (D1205).
        ui.windows.get_mut(hwnd).unwrap().geo.surface = true;
        assert_eq!(canonical(&ui, hwnd, fixed(240.0), fixed(540.0)), Some((100, 300)));
        let (x, y) = logical_of(&ui, hwnd, 799, 599).unwrap();
        assert!(x > fixed(1917.6) && y > fixed(1078.2), "{x} {y}");
        assert_eq!(canonical(&ui, hwnd, x, y), Some((799, 599)));
        // SDL's window in the mode's own size: one to one.
        ui.windows.get_mut(hwnd).unwrap().geo.asked = (800, 600);
        assert_eq!(canonical(&ui, hwnd, fixed(400.0), fixed(300.0)), Some((400, 300)));
        assert_eq!(pack(-30, -20), 0xFFFF_FFFF_FFEC_FFE2);
    }

    #[test]
    fn warps_map_back_to_sdl_units_and_stay_on_the_surface() {
        let (mut ui, hwnd, _e) = desktop();
        // The inverse of `canonical`: the pixel's centre.
        assert_eq!(logical_of(&ui, hwnd, 110, 50), Some((fixed(10.5), fixed(0.5))));
        assert_eq!(canonical(&ui, hwnd, fixed(10.5), fixed(0.5)), Some((110, 50)));
        // Outside the surface: no warp (D432).
        assert_eq!(logical_of(&ui, hwnd, 99, 60), None);
        assert_eq!(logical_of(&ui, hwnd, 340, 60), None);
        // The clip clamps as r1 shows: an empty one pins at right - 1.
        ui.mouse.clip = Some((100, 100, 200, 150));
        assert_eq!(ui.mouse.clipped(10, 10), (100, 100));
        assert_eq!(ui.mouse.clipped(500, 500), (199, 149));
        ui.mouse.clip = Some((150, 120, 150, 120));
        assert_eq!(ui.mouse.clipped(150, 120), (149, 119));
    }

    #[test]
    fn sdl_pointer_events_become_records_for_the_window_thread() {
        let (mut ui, hwnd, _e) = desktop();
        let mut errors = Vec::new();
        let ev = |e: WindowEvent, ui: &mut Desktop, errors: &mut Vec<String>| pointer_event(ui, &e, 5, errors);
        assert!(ev(
            WindowEvent::PointerMotion {
                id: hwnd,
                x: fixed(20.0),
                y: fixed(30.0),
                dx: 0,
                dy: 0,
                relative: false,
                source: 0
            },
            &mut ui,
            &mut errors
        ));
        assert!(ev(
            WindowEvent::PointerButton { id: hwnd, button: 0, down: true, x: fixed(20.0), y: fixed(30.0), source: 2 },
            &mut ui,
            &mut errors
        ));
        assert!(ev(
            WindowEvent::PointerWheel { id: hwnd, x: fixed(20.0), y: fixed(30.0), wheel_x: 0, wheel_y: 500 },
            &mut ui,
            &mut errors
        ));
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((ui.mouse.x, ui.mouse.y, ui.mouse.over, ui.mouse.down), (120, 80, hwnd, 1));
        let mut kinds = Vec::new();
        while let Next::Pointer(m) = ui.queues.next(2, Filter::default(), true, u32::MAX, 5, &(), &|_| true) {
            let p = m.pointer.unwrap();
            kinds.push((p.kind, p.root, p.x, p.y, p.buttons, m.extra));
            ui.queues.complete(2, None, 5);
        }
        use nt_layer::mouse::Kind;
        assert_eq!(
            kinds,
            [
                (Kind::Move, hwnd, 120, 80, 0, 0),
                (Kind::Button(0, true), hwnd, 120, 80, 1, nt_layer::mouse::EXTRA_PEN),
                (Kind::Wheel(false, 60), hwnd, 120, 80, 1, 0),
            ]
        );
        // Another event kind is not the mouse's.
        assert!(!ev(WindowEvent::Exposed(hwnd), &mut ui, &mut errors));
    }

    #[test]
    fn a_replayed_press_comes_first_for_the_window_under_the_pointer() {
        // D446: the press that ended a menu reaches the window under the
        // pointer as if no menu had been there.
        let (mut ui, hwnd, _e) = desktop();
        (ui.mouse.x, ui.mouse.y) = (120, 80);
        // Over no surface of the process: nothing to give back.
        assert!(!replay(&mut ui, 0, 5));
        ui.mouse.over = hwnd;
        // The first press set the double-click state, and the button is up
        // again by the time the menu gives the press back.
        assert!(!ui.mouse.press(0, hwnd, 5, (120, 80), true, (DOUBLE_CX, DOUBLE_CY)));
        let mut errors = Vec::new();
        record(&mut ui, hwnd, Kind::Move, 0, 6, &mut errors);
        assert!(replay(&mut ui, 0, 7));
        assert_eq!(ui.mouse.down, 0);
        let Next::Pointer(m) = ui.queues.next(2, Filter::default(), true, u32::MAX, 7, &(), &|_| true) else {
            panic!("the replayed press first")
        };
        let p = m.pointer.unwrap();
        assert_eq!(
            (p.kind, p.root, p.captured, p.x, p.y, p.buttons, p.replay),
            (Kind::Button(0, true), hwnd, false, 120, 80, nt_layer::mouse::MK_LBUTTON, true)
        );
        assert_eq!((m.message, m.time), (nt_layer::mouse::WM_LBUTTONDOWN, 7));
        ui.queues.complete(2, None, 7);
        let Next::Pointer(m) = ui.queues.next(2, Filter::default(), true, u32::MAX, 7, &(), &|_| true) else {
            panic!("then the move")
        };
        assert_eq!(m.pointer.unwrap().kind, Kind::Move);
        // The double-click state is the first press's: a real second press
        // now is still its double click.
        assert!(ui.mouse.press(0, hwnd, 8, (120, 80), true, (DOUBLE_CX, DOUBLE_CY)));
    }
}

#[cfg(test)]
#[path = "mouse_relative_tests.rs"]
mod relative_tests;
