//! The seats with their keyboards and pointers: what the compositor says of
//! them goes to [`Keyboard`], with what the seat's keymap says of the keys,
//! and to [`Pointer`].

use std::time::Instant;

use wayland_client::protocol::{wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};

use super::cursor::{Cursors, Hand};
use super::keyboard::Keyboard;
use super::pointer::{Pointer, Turn};
use super::windows::Windows;
use super::xkb::{Characters, Keymap};
use super::{Global, State};
use crate::window::WindowEvent;

#[derive(Debug)]
struct Seat {
    /// Its name in the registry.
    global: u32,
    seat: wl_seat::WlSeat,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    keymap: Option<Keymap>,
    keys: Keyboard,
    pointer: Option<Hand>,
    mouse: Pointer,
}

impl Seat {
    /// The keyboard goes, with the focus it has.
    fn drop_keyboard(&mut self, out: &mut Vec<WindowEvent>) -> bool {
        let Some(k) = self.keyboard.take() else { return false };
        if k.version() >= wl_keyboard::REQ_RELEASE_SINCE {
            k.release();
        }
        self.keys.leave(out);
        self.keys = Keyboard::default();
        self.keymap = None;
        true
    }

    /// The pointer goes, out of the window it is in.
    fn drop_pointer(&mut self, out: &mut Vec<WindowEvent>) -> bool {
        let Some(hand) = self.pointer.take() else { return false };
        hand.destroy();
        self.mouse.leave(out);
        true
    }
}

/// Every seat of the compositor.
#[derive(Debug, Default)]
pub(super) struct Seats {
    list: Vec<Seat>,
    /// The layout the program was told last.
    told: Option<Characters>,
}

/// Tell the program `keymap`'s layout, when it is another one than `told`.
fn tell_layout(told: &mut Option<Characters>, keymap: &Option<Keymap>, out: &mut Vec<WindowEvent>) {
    if let Some(m) = keymap {
        let now = Some(m.characters());
        if *told != now {
            out.extend(now.clone().map(WindowEvent::Keymap));
            *told = now;
        }
    }
}

impl Seats {
    /// Bind seat `g`; its events follow. Version 10 lets the compositor
    /// repeat the keys, which is ours to do up to 9.
    pub(super) fn add(&mut self, registry: &wl_registry::WlRegistry, g: &Global, qh: &QueueHandle<State>) {
        let seat = registry.bind(g.name, g.version.min(9), qh, g.name);
        self.list.push(Seat {
            global: g.name,
            seat,
            keyboard: None,
            keymap: None,
            keys: Keyboard::default(),
            pointer: None,
            mouse: Pointer::default(),
        });
    }

    /// Global `name` went: a seat, perhaps.
    pub(super) fn remove(&mut self, name: u32, out: &mut Vec<WindowEvent>) {
        let Some(at) = self.list.iter().position(|s| s.global == name) else { return };
        let mut seat = self.list.remove(at);
        let (keyboard, pointer) = (seat.drop_keyboard(out), seat.drop_pointer(out));
        if seat.seat.version() >= wl_seat::REQ_RELEASE_SINCE {
            seat.seat.release();
        }
        if keyboard {
            self.keyboard_gone(out);
        }
        if pointer {
            self.pointer_gone(out);
        }
    }

    /// The program hears when the last keyboard went.
    fn keyboard_gone(&self, out: &mut Vec<WindowEvent>) {
        if self.list.iter().all(|s| s.keyboard.is_none()) {
            out.push(WindowEvent::Keyboard(false));
        }
    }

    /// And when the last mouse went.
    fn pointer_gone(&self, out: &mut Vec<WindowEvent>) {
        if self.list.iter().all(|s| s.pointer.is_none()) {
            out.push(WindowEvent::Pointers(false));
        }
    }

    fn get(&mut self, global: u32) -> Option<&mut Seat> {
        self.list.iter_mut().find(|s| s.global == global)
    }

    /// Window `id` is destroyed.
    pub(super) fn forget(&mut self, id: u64, out: &mut Vec<WindowEvent>) {
        for s in &mut self.list {
            s.keys.forget(id);
            s.mouse.forget(id, out);
        }
    }

    /// The program changed its cursor.
    pub(super) fn cursor_changed(&mut self, cursors: &mut Cursors, windows: &Windows, qh: &QueueHandle<State>) {
        for s in &mut self.list {
            if let (Some(hand), Some(id)) = (&mut s.pointer, s.mouse.focus()) {
                hand.update(id, cursors, windows, qh);
            }
        }
    }

    /// The key repeats and the moving cursors that are due `now`.
    pub(super) fn tick(&mut self, now: Instant, cursors: &mut Cursors, windows: &mut Windows, qh: &QueueHandle<State>) {
        for s in &mut self.list {
            s.keys.tick(now, &s.keymap, &mut windows.events);
            if let (Some(hand), Some(id)) = (&mut s.pointer, s.mouse.focus()) {
                hand.tick(now, id, cursors, windows, qh);
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, u32> for State {
    fn event(
        s: &mut Self,
        proxy: &wl_seat::WlSeat,
        event: wl_seat::Event,
        &global: &u32,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities { capabilities } = event else { return };
        // Bits this version does not know do not hide the others.
        let bits = match capabilities {
            WEnum::Value(c) => c.bits(),
            WEnum::Unknown(bits) => bits,
        };
        let out = &mut s.windows.events;
        let Some(seat) = s.seats.get(global) else { return };
        match (bits & wl_seat::Capability::Keyboard.bits() != 0, seat.keyboard.is_some()) {
            (true, false) => {
                seat.keyboard = Some(proxy.get_keyboard(qh, global));
                out.push(WindowEvent::Keyboard(true));
            }
            (false, true) => {
                seat.drop_keyboard(out);
                s.seats.keyboard_gone(out);
            }
            _ => {}
        }
        let Some(seat) = s.seats.get(global) else { return };
        match (bits & wl_seat::Capability::Pointer.bits() != 0, seat.pointer.is_some()) {
            (true, false) => {
                seat.pointer = Some(Hand::new(proxy.get_pointer(qh, global), &s.cursors, qh));
                out.push(WindowEvent::Pointers(true));
            }
            (false, true) => {
                seat.drop_pointer(out);
                s.seats.pointer_gone(out);
            }
            _ => {}
        }
    }
}

/// The window of `surface`, unless it is destroyed.
fn window(windows: &Windows, surface: &wl_surface::WlSurface) -> Option<u64> {
    surface.data::<u64>().copied().filter(|id| windows.surface(*id).is_ok_and(|own| own == surface))
}

impl Dispatch<wl_keyboard::WlKeyboard, u32> for State {
    fn event(
        s: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        &global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let State { seats: Seats { list, told }, windows, .. } = s;
        let Some(Seat { keymap, keys, .. }) = list.iter_mut().find(|s| s.global == global) else { return };
        match event {
            wl_keyboard::Event::Keymap { format, fd, size } => {
                *keymap = match format {
                    WEnum::Value(wl_keyboard::KeymapFormat::XkbV1) => {
                        Keymap::read(fd, size).map_err(|e| windows.events.push(WindowEvent::Report(e))).ok()
                    }
                    _ => None,
                };
                // The first one is the program's layout before any window has
                // the focus.
                if told.is_none() || keys.focus().is_some() {
                    tell_layout(told, keymap, &mut windows.events);
                }
            }
            wl_keyboard::Event::Enter { serial: _, surface, keys: held } => {
                if let Some(id) = window(windows, &surface) {
                    let held = held.as_chunks::<4>().0.iter().filter_map(|k| u32::from_ne_bytes(*k).try_into().ok());
                    keys.enter(id, held.collect(), &mut windows.events);
                    if let Some(m) = keymap {
                        m.reset();
                    }
                }
            }
            wl_keyboard::Event::Leave { serial: _, surface } => {
                if keys.focus().is_some() && window(windows, &surface) == keys.focus() {
                    keys.leave(&mut windows.events);
                }
            }
            wl_keyboard::Event::Modifiers { serial: _, mods_depressed, mods_latched, mods_locked, group } => {
                if let Some(m) = keymap {
                    m.update(mods_depressed, mods_latched, mods_locked, group);
                }
                let mods = keymap.as_ref().map(Keymap::mods).unwrap_or_default();
                // They come after an enter too, when another seat's layout may
                // have been told.
                if keys.focus().is_some() {
                    tell_layout(told, keymap, &mut windows.events);
                }
                keys.modifiers(mods, keymap, &mut windows.events);
            }
            wl_keyboard::Event::Key { serial: _, time, key, state } => {
                let down = match state {
                    WEnum::Value(wl_keyboard::KeyState::Pressed) => true,
                    WEnum::Value(wl_keyboard::KeyState::Released) => false,
                    _ => return,
                };
                if let Ok(raw) = u16::try_from(key) {
                    keys.key(raw, down, time, Instant::now(), keymap, &mut windows.events);
                    let error = keymap.as_mut().and_then(Keymap::compose_error);
                    windows.events.extend(error.map(WindowEvent::Report));
                }
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => keys.set_rate(rate, delay),
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, u32> for State {
    fn event(
        s: &mut Self,
        proxy: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        &global: &u32,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let State { seats, windows, cursors, .. } = s;
        let Some(Seat { mouse, pointer: Some(hand), .. }) = seats.get(global) else { return };
        let horizontal = |axis| match axis {
            WEnum::Value(wl_pointer::Axis::VerticalScroll) => Some(false),
            WEnum::Value(wl_pointer::Axis::HorizontalScroll) => Some(true),
            _ => None,
        };
        match event {
            wl_pointer::Event::Enter { serial, surface, surface_x, surface_y } => {
                if let Some(id) = window(windows, &surface) {
                    hand.enter(serial, id, cursors, windows, qh);
                    mouse.enter(id, (surface_x, surface_y), &mut windows.events);
                }
            }
            wl_pointer::Event::Leave { serial: _, surface } => {
                if mouse.focus().is_some() && window(windows, &surface) == mouse.focus() {
                    hand.leave();
                    mouse.leave(&mut windows.events);
                }
            }
            wl_pointer::Event::Motion { time: _, surface_x, surface_y } => mouse.motion((surface_x, surface_y)),
            wl_pointer::Event::Button { serial: _, time: _, button, state } => match state {
                WEnum::Value(wl_pointer::ButtonState::Pressed) => mouse.button(button, true, &mut windows.events),
                WEnum::Value(wl_pointer::ButtonState::Released) => mouse.button(button, false, &mut windows.events),
                _ => {}
            },
            wl_pointer::Event::Axis { time: _, axis, value } => {
                if let Some(h) = horizontal(axis) {
                    mouse.turn(Turn::Way, h, value);
                }
            }
            wl_pointer::Event::AxisDiscrete { axis, discrete } => {
                if let Some(h) = horizontal(axis) {
                    mouse.turn(Turn::Notches, h, discrete.into());
                }
            }
            wl_pointer::Event::AxisValue120 { axis, value120 } => {
                if let Some(h) = horizontal(axis) {
                    mouse.turn(Turn::Fine, h, value120.into());
                }
            }
            wl_pointer::Event::Frame => mouse.frame(&mut windows.events),
            // Where a turn came from and its natural direction change nothing
            // (D429).
            _ => {}
        }
        // An old seat has no frames: every event is one.
        if proxy.version() < wl_pointer::EVT_FRAME_SINCE {
            mouse.frame(&mut windows.events);
        }
    }
}
