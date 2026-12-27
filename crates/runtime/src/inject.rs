//! Injected input (D1208): SendInput, keybd_event and mouse_event behind
//! operation 107's `SEND_INPUT`. An injected event takes the way of SDL's
//! own: the low-level hooks (D442), DirectInput (D463), raw input (D431),
//! then the queues, each with the marks Windows gives it (the injected
//! flags, device 0, the caller's extra information and time stamp).
//!
//! A Wayland client can inject into no other program: keys go to the
//! process's own foreground window, the pointer to its own windows. Where
//! Windows would give an event to another program it is refused with
//! ERROR_ACCESS_DENIED, and said so in the log.
use crate::rawinput::{Source, deliver_from};
use crate::windows::{deliver_events, queue_keys, release_held};
use crate::{Runtime, dispatch::lock, mouse, vm::Host};
use guest_mem::{GuestMemoryExt, Plain};
use keyboard::scan::E0;
use nt_layer::keys::{self, InjectedCode};
use nt_layer::mouse::Kind;
use nt_layer::rawinput::{self as raw, Data, Kind as RawKind};
use nt_layer::windows::Desktop;
use nt_types::window::{InjectedInput, mouse as sel};
use platform::video::WindowEvent;

const INPUT_MOUSE: u32 = 0;
const INPUT_KEYBOARD: u32 = 1;

/// KEYEVENTF_*.
const KEY_EXTENDED: u32 = 0x1;
const KEY_UP: u32 = 0x2;
const KEY_UNICODE: u32 = 0x4;
const KEY_SCANCODE: u32 = 0x8;

/// MOUSEEVENTF_*.
const MOUSE_MOVE: u32 = 0x1;
/// The buttons' down and up flags, in Windows' order; the X buttons' pair
/// names both, `mouseData` says which.
const MOUSE_BUTTONS: [(u32, u32); 3] = [(0x2, 0x4), (0x8, 0x10), (0x20, 0x40)];
const MOUSE_XDOWN: u32 = 0x80;
const MOUSE_XUP: u32 = 0x100;
const MOUSE_WHEEL: u32 = 0x800;
const MOUSE_HWHEEL: u32 = 0x1000;
const MOUSE_VIRTUALDESK: u32 = 0x4000;
const MOUSE_ABSOLUTE: u32 = 0x8000;

/// MOUSE_MOVE_ABSOLUTE and MOUSE_VIRTUAL_DESKTOP of RAWMOUSE's usFlags.
const RAW_ABSOLUTE: u16 = 1;
const RAW_VIRTUAL: u16 = 2;

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOACCESS: u32 = 998;

/// An input event on its way to the queues: the platform's or an injected
/// one. The low-level hooks hold both in one order (D442).
#[derive(Debug)]
pub(crate) enum Event {
    Window(WindowEvent),
    Injected(Injected),
}

/// One injected event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Injected {
    pub(crate) act: Act,
    /// `dwExtraInfo`.
    pub(crate) extra: u64,
    /// The caller's time stamp; 0 for the time of the injection.
    time: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Key(keys::Injected),
    Move(Move),
    /// A button (Windows' order) goes down or up at the cursor.
    Button(u8, bool),
    /// A turn of the horizontal wheel or the other, in WHEEL_DELTA units.
    Wheel(bool, i32),
}

/// An injected move: by (`x`, `y`) in pixels, or to a point of 0 to 65535
/// over the primary monitor or the virtual desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Move {
    x: i32,
    y: i32,
    absolute: bool,
    desktop: bool,
}

impl Injected {
    /// Its messages' time.
    pub(crate) fn stamp(&self, now: u64) -> u32 {
        if self.time == 0 { now as u32 } else { self.time }
    }
}

/// The events of one INPUT, in the order they take effect: a mouse input
/// that names several is a move, then the buttons, then the wheels
/// (inferred).
fn events(i: &InjectedInput) -> Vec<Injected> {
    let mut acts = Vec::new();
    let has = |f: u32| i.flags & f != 0;
    if i.kind == INPUT_KEYBOARD {
        let (scan, ext) = (i.x as u8, has(KEY_EXTENDED));
        let key = if has(KEY_UNICODE) {
            InjectedCode::Unicode(i.x as u16)
        } else if has(KEY_SCANCODE) {
            InjectedCode::Scan { scan, ext }
        } else {
            InjectedCode::Vk { vk: i.data as u8, scan, ext }
        };
        acts.push(Act::Key(keys::Injected { key, down: !has(KEY_UP) }));
    } else {
        if has(MOUSE_MOVE) {
            let absolute = has(MOUSE_ABSOLUTE);
            acts.push(Act::Move(Move { x: i.x, y: i.y, absolute, desktop: absolute && has(MOUSE_VIRTUALDESK) }));
        }
        for (b, (down, up)) in MOUSE_BUTTONS.into_iter().enumerate() {
            acts.extend([(down, true), (up, false)].iter().filter(|f| has(f.0)).map(|f| Act::Button(b as u8, f.1)));
        }
        for (f, down) in [(MOUSE_XDOWN, true), (MOUSE_XUP, false)] {
            acts.extend((0..2u8).filter(|b| has(f) && i.data & (1 << b) != 0).map(|b| Act::Button(3 + b, down)));
        }
        for (f, horizontal) in [(MOUSE_WHEEL, false), (MOUSE_HWHEEL, true)] {
            if has(f) {
                acts.push(Act::Wheel(horizontal, i.data as i32));
            }
        }
    }
    acts.into_iter().map(|act| Injected { act, extra: i.extra, time: i.time }).collect()
}

/// Where move `m` takes the cursor in the physical view, inside the clip
/// and the virtual screen. A relative move is taken as given: Windows
/// applies the user's pointer speed and acceleration to it (Task 28 r1
/// `sic-rel-moved 3,0` for a move by 5), which is the compositor's here.
pub(crate) fn destination(ui: &Desktop, m: Move) -> (i32, i32) {
    let screen = mouse::screen(ui);
    let (x, y) = if m.absolute {
        let r = if m.desktop { screen } else { primary(ui).unwrap_or(screen) };
        // 0 to 65535 over the monitor, rounded down: Task 28 r1 `t-raw-abs`
        // lands at 139 for a value just below 140's.
        let on =
            |v: i32, l: i32, r: i32| (i64::from(l) + (i64::from(v) * i64::from(r - l)).div_euclid(0x1_0000)) as i32;
        (on(m.x, r.0, r.2), on(m.y, r.1, r.3))
    } else {
        (ui.mouse.x.saturating_add(m.x), ui.mouse.y.saturating_add(m.y))
    };
    ui.mouse.bounded(x, y, screen)
}

/// The primary monitor in the physical view.
fn primary(ui: &Desktop) -> Option<(i32, i32, i32, i32)> {
    let t = &ui.display.topology;
    let (r, _) = t.rect_of(t.primary()?.handle, display::topology::View::Physical)?;
    Some((r.left, r.top, r.right, r.bottom))
}

/// Is point (`x`, `y`) of the physical view on toplevel `id`'s surface?
fn on_surface(ui: &Desktop, id: u64, (x, y): (i32, i32)) -> bool {
    mouse::surface(ui, id).is_some_and(|s| x >= s.left && x < s.right && y >= s.top && y < s.bottom)
}

/// The visible toplevel or popup of the process at `p`, topmost first.
fn own_at(ui: &Desktop, p: (i32, i32)) -> Option<u64> {
    let shown = |h: &u64| ui.windows.get(*h).is_ok_and(|w| w.visible && !w.message_only);
    ui.windows.top_level().into_iter().filter(shown).find(|&h| on_surface(ui, h, p))
}

/// The capture window's toplevel, when a window of the foreground state has
/// the capture.
fn captured(ui: &Desktop) -> Option<u64> {
    let (_, h, true) = mouse::route(ui, ui.input.foreground_window())? else { return None };
    ui.windows.root(h).ok().filter(|&r| r != 0)
}

/// Where a move lands: the toplevel it is for, the cursor's point, and
/// whether the pointer itself can follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    root: u64,
    at: (i32, i32),
    warp: bool,
}

/// Move `m`'s place; `None` when it would go to another program.
fn place(ui: &Desktop, m: Move) -> Option<Place> {
    let at = destination(ui, m);
    // Under the pointer lock the cursor is the process's own (D432).
    if let Some(root) = ui.mouse.relative_sent {
        return Some(Place { root, at, warp: false });
    }
    let over = Some(ui.mouse.over).filter(|&h| h != 0);
    if let Some(root) = own_at(ui, at) {
        return Some(Place { root, at, warp: over == Some(root) });
    }
    if let Some(root) = captured(ui) {
        return Some(Place { root, at, warp: false });
    }
    // A relative move off the window's surface: the cursor stops at its
    // edge (a Wayland client cannot take the pointer further); raw input
    // and DirectInput see the whole motion.
    let root = over.filter(|_| !m.absolute)?;
    let s = mouse::surface(ui, root).filter(|s| !s.is_empty())?;
    let at = (at.0.clamp(s.left, s.right - 1), at.1.clamp(s.top, s.bottom - 1));
    Some(Place { root, at, warp: true })
}

/// The toplevel a button or the wheel acts on: the one the pointer is on;
/// `None` when that is another program's.
fn pressed(ui: &Desktop) -> Option<u64> {
    ui.mouse
        .relative_sent
        .or(Some(ui.mouse.over).filter(|&h| h != 0))
        .or_else(|| own_at(ui, (ui.mouse.x, ui.mouse.y)))
        .or_else(|| captured(ui))
}

/// Can the process take `i`? A key needs its foreground window.
fn admitted(ui: &Desktop, i: &Injected) -> bool {
    match i.act {
        Act::Key(_) => ui.input.foreground_window() != 0 || ui.input.foreground_focus() != 0,
        Act::Move(m) => place(ui, m).is_some(),
        Act::Button(..) | Act::Wheel(..) => pressed(ui).is_some(),
    }
}

/// Deliver an injected event the hooks have let through, as
/// `deliver_events` does SDL's.
pub(crate) fn deliver(ui: &mut Desktop, i: &Injected, now: u64, errors: &mut Vec<String>) {
    let time = i.stamp(now);
    let from = Source { device: 0, extra: i.extra as u32, time };
    let mark = (i.extra, time, true);
    let mouse_data = |flags: u16, buttons: u16, data: u16, x: i32, y: i32| Data::Mouse { flags, buttons, data, x, y };
    match i.act {
        Act::Key(k) => {
            let mut messages = {
                let Desktop { keys, input, windows, .. } = &mut *ui;
                keys.inject(input, windows, k, now)
            };
            for (_, m) in &mut messages {
                (m.extra, m.time, m.synthetic) = mark;
            }
            // The last message is the key's own; AltGr's fake Ctrl makes no
            // record (D431).
            let Some((_, m)) = messages.last() else { return };
            let lp = m.lparam as u32;
            let sc = u16::from((lp >> 16) as u8) | if lp & (1 << 24) != 0 { E0 } else { 0 };
            let data = raw::key_data(sc, k.down, m.wparam as u8, m.message);
            let repeat = k.down && lp & keyboard::lparam::PREVIOUS != 0;
            let legacy = !deliver_from(ui, RawKind::Keyboard, data, from, now, errors);
            queue_keys(ui, messages, legacy, repeat, now, errors);
        }
        Act::Move(m) => {
            let Some(p) = place(ui, m) else { return };
            (ui.mouse.x, ui.mouse.y) = p.at;
            ui.mouse.known = true;
            ui.mouse.over = p.root;
            ui.mouse.stepped(time, i.extra);
            if p.warp {
                if let Some(to) = mouse::logical_of(ui, p.root, p.at.0, p.at.1) {
                    ui.mouse.injected_warp(p.root, to, p.at, now);
                }
            } else if ui.mouse.relative_sent.is_none() && ui.input.note_restriction("injected-pointer-apart") {
                errors.push(
                    "restriction injected-pointer-apart absent (protocol): an injected move to a window the pointer \
                     is not over; the program sees it, the compositor's pointer stays"
                        .to_string(),
                );
            }
            // DirectInput takes the whole relative motion and nothing of an
            // absolute one (Task 28 r2 `dm-*`).
            let before = if m.absolute { p.at } else { (p.at.0.wrapping_sub(m.x), p.at.1.wrapping_sub(m.y)) };
            ui.dinput.pointer_at(before);
            let flags = if m.absolute { RAW_ABSOLUTE } else { 0 } | if m.desktop { RAW_VIRTUAL } else { 0 };
            if !deliver_from(ui, RawKind::Mouse, mouse_data(flags, 0, 0, m.x, m.y), from, now, errors) {
                mouse::record_at(ui, p.root, Kind::Move, mark, now, errors);
            }
        }
        Act::Button(b, down) => {
            let Some(root) = pressed(ui) else { return };
            ui.mouse.button(b, down);
            let data = mouse_data(0, raw::button_flags(b, down), 0, 0, 0);
            if !deliver_from(ui, RawKind::Mouse, data, from, now, errors) {
                mouse::record_at(ui, root, Kind::Button(b, down), mark, now, errors);
            } else {
                mouse::unseen_button(ui, root, b, down);
            }
        }
        Act::Wheel(horizontal, delta) => {
            let Some(root) = pressed(ui) else { return };
            let flag = if horizontal { raw::RI_MOUSE_HWHEEL } else { raw::RI_MOUSE_WHEEL };
            let data = mouse_data(0, flag, delta as i16 as u16, 0, 0);
            if !deliver_from(ui, RawKind::Mouse, data, from, now, errors) {
                mouse::record_at(ui, root, Kind::Wheel(horizontal, delta), mark, now, errors);
            }
        }
    }
}

/// What a call of `SEND_INPUT` did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sent {
    count: u64,
    error: u32,
    held: bool,
}

/// Inject `inputs` in order, until one is refused or waits for a low-level
/// hook.
fn send(ui: &mut Desktop, inputs: &[InjectedInput], now: u64, errors: &mut Vec<String>) -> Sent {
    let mut s = Sent::default();
    for i in inputs {
        for e in events(i) {
            if !admitted(ui, &e) {
                s.error = ERROR_ACCESS_DENIED;
                return s;
            }
            errors.extend(deliver_events(ui, vec![Event::Injected(e)], now, true));
            errors.extend(release_held(ui, now));
        }
        s.count += 1;
        if ui.hooks.holding() {
            s.held = true;
            return s;
        }
    }
    s
}

impl<H: Host> Runtime<H> {
    /// `SEND_INPUT`: the count, `SEND_HELD` and the error in one value.
    pub(crate) fn send_input(&self, at: u64, count: u64) -> Result<u64, u32> {
        if count == 0 || count > sel::SEND_MAX as u64 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let b = self.mem.read_vec(at, count as usize * InjectedInput::SIZE).map_err(|_| ERROR_NOACCESS)?;
        let inputs: Vec<InjectedInput> =
            b.as_chunks::<{ InjectedInput::SIZE }>().0.iter().filter_map(|c| InjectedInput::read_from(c)).collect();
        if inputs.iter().any(|i| i.kind != INPUT_MOUSE && i.kind != INPUT_KEYBOARD) {
            return Err(ERROR_INVALID_PARAMETER);
        }
        // The focus and the pointer as the compositor last reported them.
        self.native_events();
        // Learn, BlockInput: no other thread's SendInput has an effect (the
        // error is inferred).
        if lock(&self.windows).input.blocked.is_some_and(|t| t != self.tid()) {
            return Ok(u64::from(ERROR_ACCESS_DENIED) << 32);
        }
        let now = self.now_ms();
        let mut errors = Vec::new();
        let s = send(&mut lock(&self.windows), &inputs, now, &mut errors);
        for e in errors {
            self.log(&e);
        }
        if s.error != 0 {
            self.restriction(
                "input-injection-local",
                "absent (protocol)",
                "SendInput, keybd_event and mouse_event reach the process's own windows only: an event for another \
                 program, or with no foreground window of the process, is refused",
            );
        }
        Ok(u64::from(s.error) << 32 | if s.held { sel::SEND_HELD } else { 0 } | s.count)
    }
}

#[cfg(test)]
#[path = "inject_tests.rs"]
mod tests;
