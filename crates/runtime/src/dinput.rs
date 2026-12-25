//! DirectInput in the runtime (M9 Task 30, D463): window-bridge operation
//! 113, DINPUT, over `nt_layer::dinput`'s devices in `Desktop`; the
//! keyboard and mouse events that make window messages and raw input feed
//! them at [`crate::rawinput::deliver`], decoded once; the focus rules, the
//! exclusive keyboard's and mouse's suppressed messages, and the exclusive
//! mouse's relative mode and cursor. Like GAMEPAD (112), the operation
//! gives the calling thread no message queue.
use crate::{Runtime, dispatch::lock, vm::Host};
use display::topology::View;
use nt_layer::dinput::{self as model, CoopWindow, Focus, Input, Kind, Notify, NotifyArg};
use nt_layer::rawinput::{self as raw, Data, Kind as RawKind};
use nt_layer::windows::{Desktop, Phase};
use nt_types::window::dinput as sel;
use std::sync::atomic::Ordering;

type R = std::result::Result<u64, u32>;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOACCESS: u32 = 998;

/// The focus as the devices need it: the foreground window, the
/// compositor's keyboard focus, the pointer over the process.
pub(crate) fn focus(ui: &Desktop) -> Focus {
    Focus { foreground: ui.input.foreground_window(), keyboard: ui.input.keyboard, pointer: ui.mouse.over != 0 }
}

fn kind(k: RawKind) -> Kind {
    match k {
        RawKind::Keyboard => Kind::Keyboard,
        RawKind::Mouse => Kind::Mouse,
    }
}

/// A raw record's event as DirectInput's input (D463): a key's DIK code
/// (the set-1 code, 0x80 for `E0`, Pause 0xC5), a button, the wheel in
/// WHEEL_DELTA units, or motion (SDL relative mode's deltas, and the
/// pointer's place in physical pixels).
fn input(ui: &Desktop, data: Data) -> Input {
    match data {
        // An injected key with no scan code changes no DirectInput key
        // (the runs' DirectInput digest, section 9; D1208).
        Data::Keyboard { make, .. } if make & 0x7F == 0 => Input::Other,
        Data::Keyboard { make, flags, .. } => {
            let dik = if flags & raw::RI_KEY_E1 != 0 {
                0xC5
            } else {
                (make as u8 & 0x7F) | if flags & raw::RI_KEY_E0 != 0 { 0x80 } else { 0 }
            };
            Input::Key { dik, down: flags & raw::RI_KEY_BREAK == 0 }
        }
        Data::Mouse { buttons: raw::RI_MOUSE_WHEEL, data, .. } => Input::Wheel(i32::from(data as i16)),
        Data::Mouse { buttons: 0, flags, x, y, .. } => {
            Input::Motion { relative: (flags == 0).then_some((x, y)), at: (ui.mouse.x, ui.mouse.y) }
        }
        Data::Mouse { buttons, .. } => match (0..5u8).find(|&b| buttons & (0b11 << (2 * b)) != 0) {
            Some(index) => Input::Button { index, down: buttons & (1 << (2 * index)) != 0 },
            None => Input::Other,
        },
    }
}

/// Feed the devices one keyboard or mouse event (D463), before raw input
/// sees it. True when an exclusive device of the kind suppresses the
/// process's legacy messages.
pub(crate) fn feed(ui: &mut Desktop, k: RawKind, data: Data, time: u32) -> bool {
    let i = input(ui, data);
    let f = focus(ui);
    let Desktop { dinput, windows, .. } = ui;
    dinput.feed(i, &f, time, &|h| alive(windows, h));
    ui.dinput.suppresses(kind(k), &focus(ui))
}

pub(crate) fn alive(w: &nt_layer::windows::Windows, h: u64) -> bool {
    w.get(h).is_ok_and(|w| w.phase != Phase::Destroying)
}

/// An exclusive device of `k` suppresses the process's legacy messages.
pub(crate) fn suppresses(ui: &Desktop, k: RawKind) -> bool {
    ui.dinput.suppresses(kind(k), &focus(ui))
}

/// After anything that may have moved the foreground or ended a window:
/// foreground devices whose window is not the foreground are lost, and the
/// cursor follows the exclusive mouse (D463). True when something changed
/// that relative mode follows.
pub(crate) fn sync(ui: &mut Desktop) -> bool {
    let f = focus(ui);
    let Desktop { dinput, windows, .. } = ui;
    let lost = dinput.sync_focus(&f, &|h| alive(windows, h));
    cursor(ui, &f) || lost
}

/// The exclusive mouse's cursor (D463; r3 `dx-mouse-*-cursor-rel`): at the
/// centre of the window's rectangle while it holds the mouse, then back
/// where it was. True when it moved.
fn cursor(ui: &mut Desktop, f: &Focus) -> bool {
    match (ui.dinput.exclusive_mouse(f), ui.dinput.saved_cursor) {
        (Some(w), None) => {
            ui.dinput.saved_cursor = Some((ui.mouse.x, ui.mouse.y));
            if let Some((x, y)) = centre(ui, w) {
                (ui.mouse.x, ui.mouse.y) = (x, y);
                ui.mouse.known = true;
                ui.dinput.pointer_at((x, y));
            }
            true
        }
        (None, Some(p)) => {
            (ui.mouse.x, ui.mouse.y) = p;
            ui.dinput.saved_cursor = None;
            ui.dinput.pointer_at(p);
            true
        }
        _ => false,
    }
}

/// The centre of window `w`'s rectangle, physical.
fn centre(ui: &Desktop, w: u64) -> Option<(i32, i32)> {
    let win = ui.windows.get(w).ok()?;
    let r = win.geo.rect;
    let view = crate::geometry::window_view(&ui.display, win);
    Some(ui.display.topology.point(view, View::Physical, (r.left + r.right) / 2, (r.top + r.bottom) / 2))
}

/// SetCooperativeLevel's window: a live top-level window of the process
/// (any thread) or the desktop window; a child or destroyed one is not.
fn coop_window(ui: &Desktop, hwnd: u64) -> CoopWindow {
    if hwnd == 0 {
        return CoopWindow::Null;
    }
    if hwnd == crate::geometry::DESKTOP_HWND {
        return CoopWindow::Valid(hwnd);
    }
    match ui.windows.get(hwnd) {
        Ok(w) if w.parent == 0 && w.phase != Phase::Destroying => CoopWindow::Valid(hwnd),
        _ => CoopWindow::Invalid,
    }
}

impl<H: Host> Runtime<H> {
    /// Operation 113; `None` for another operation.
    pub(crate) fn dinput_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == nt_types::window::DINPUT).then(|| self.dinput_op(a))
    }

    /// SetEventNotification's handle: the event object it names (D463).
    fn notify_arg(&self, h: u64) -> NotifyArg {
        if h == 0 {
            return NotifyArg::Clear;
        }
        let Some(g) = &self.in_process else { return NotifyArg::Invalid };
        g.with_nt_layer(|nt| {
            nt.event_object(nt_types::Handle(h))
                .map(|event| NotifyArg::Event(Notify { engine: nt.engine().clone(), event }))
                .unwrap_or(NotifyArg::Invalid)
        })
    }

    /// Does this call need the game controllers (D463)? EnumDevices for
    /// every device or a game controller class or type; CreateDevice and
    /// GetDeviceStatus for a GUID that is not the keyboard's or the
    /// mouse's (or their aliases'); FindDevice.
    fn needs_controllers(&self, a: &[u64; 12]) -> bool {
        match a[0] {
            sel::ENUM if a[3] != 0 => matches!(a[1] & 0xFF, 0 | 4),
            sel::ENUM => matches!(a[1], 0 | 4 | 0x14..=0x18),
            sel::CREATE | sel::STATUS => {
                guest_mem::GuestMemoryExt::read_pod(&*self.mem, guest_mem::GuestPtr::<model::Guid>::new(a[1]))
                    .is_ok_and(|g| a[1] != 0 && model::system_instance(&g).is_none())
            }
            sel::FIND => a[1] != 0,
            _ => false,
        }
    }

    fn dinput_op(&self, a: [u64; 12]) -> R {
        let mem = &*self.mem;
        // The gamepad part starts at the first call that may involve a game
        // controller, as at XInput's first call (D463); its first pump's
        // records are in the devices before it answers. No lock is held.
        if self.needs_controllers(&a) && self.ensure_gamepads() {
            self.gamepad_logs();
        }
        // Resolved before the windows lock: the NT layer has its own.
        let mut notify = (a[0] == sel::NOTIFY).then(|| self.notify_arg(a[2]));
        let id = a[1];
        let mut note = None;
        let (r, pointer, watching, truncated) = {
            let mut ui = lock(&self.windows);
            let mut changed = sync(&mut ui);
            let f = focus(&ui);
            let coop = coop_window(&ui, a[2]);
            let d = &mut ui.dinput;
            let r = match a[0] {
                sel::ENUM => {
                    d.enumerate(mem, a[1] as u32, a[2] as u32, a[3] != 0, a[4] != 0, a[5], a[6] as u32, a[7] as u32)
                }
                sel::STATUS => d.status(mem, a[1]),
                sel::FIND => d.find(mem, a[1], a[2], a[3]),
                sel::CREATE => d.create(mem, a[1], a[2] != 0, a[3]),
                sel::CLOSE => d.close(id),
                sel::INFO => d.info(mem, id, a[2] != 0, a[3] as u32, a[4]),
                sel::CAPS => d.caps(mem, id, a[2] as u32, a[3]),
                sel::OBJECTS => d.objects(mem, id, a[2] as u32, a[3] != 0, a[4], a[5] as u32, a[6] as u32),
                sel::OBJECT_INFO => d.object_info(mem, id, a[2] as u32, a[3] as u32, a[4] != 0, a[5] as u32, a[6]),
                sel::SET_FORMAT => d.set_format(mem, id, a[2]),
                sel::SET_COOP => d.set_coop(id, coop, a[3] as u32),
                sel::GET_PROP => d.get_prop(mem, id, a[2], a[3], a[4]),
                sel::SET_PROP => d.set_prop(mem, id, a[2], a[3]),
                sel::ACQUIRE => d.acquire(id, &f).map(|(code, n)| {
                    if code == model::S_OK {
                        note = Some(n);
                    }
                    u64::from(code)
                }),
                sel::UNACQUIRE => d.unacquire(id),
                sel::POLL => d.poll(id),
                sel::STATE => d.state(mem, id, a[2] as u32, a[3]),
                sel::DATA => d.data(mem, id, a[2] as u32, a[3], a[4] as u32, a[5] as u32),
                sel::NOTIFY => d.notify(id, notify.take().expect("resolved above")),
                sel::SEND => d.send(id),
                _ => return Err(ERROR_INVALID_PARAMETER),
            };
            // The exclusive mouse may have started or ended.
            changed |= sync(&mut ui);
            let truncated = ui.dinput.take_truncated();
            (r, changed, ui.dinput.watching(), truncated)
        };
        self.dinput_watch.store(watching, Ordering::Relaxed);
        if truncated {
            self.restriction(
                "directinput-joystick-objects",
                "truncated",
                "a joystick presents its first 8 axes, 4 hats and 128 buttons only (DIJOYSTATE2's layout)",
            );
        }
        if let Some(n) = note {
            if n.accelerated_motion {
                self.restriction(
                    "directinput-mouse-motion",
                    "accelerated",
                    "a non-exclusive DirectInput mouse reports the pointer's motion as the compositor accelerated it",
                );
            }
            if n.background {
                self.restriction(
                    "directinput-background",
                    "absent",
                    "a background DirectInput keyboard or mouse gets input only while the process has the keyboard \
                     focus or the pointer",
                );
            }
        }
        if pointer || matches!(a[0], sel::ACQUIRE | sel::UNACQUIRE | sel::CLOSE) {
            self.sync_pointer();
        }
        r.map_err(|e| match e {
            model::Error::Fault => ERROR_NOACCESS,
            model::Error::BadId => ERROR_INVALID_HANDLE,
        })
    }

    /// After a window call, while a foreground device is acquired: the
    /// foreground may have moved (D463).
    pub(crate) fn dinput_after_window_call(&self) {
        if !self.dinput_watch.load(Ordering::Relaxed) {
            return;
        }
        let (changed, watching) = {
            let mut ui = lock(&self.windows);
            (sync(&mut ui), ui.dinput.watching())
        };
        self.dinput_watch.store(watching, Ordering::Relaxed);
        if changed {
            self.sync_pointer();
        }
    }

    /// The process ends: every device is unacquired (D463).
    pub(crate) fn end_dinput(&self) {
        lock(&self.windows).dinput.end();
        self.dinput_watch.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "dinput_tests.rs"]
mod tests;
