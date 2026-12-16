//! Window-bridge operation 112, GAMEPAD (M9 Task 29, D453, D454): XInput's
//! pads. Like POWER (D436) it comes before the thread's queue is made: it is
//! xinput1_4's, not a user32 call. The XInput view (slots, state, packet
//! numbers, keystrokes, vibration) is `nt_layer::gamepad`'s model under its
//! own lock, never the desktop's and never held across a round trip to the
//! main thread. The platform's gamepad part starts at the process's first
//! call; its pad records reach the model after every pump through the pad
//! waker, which also sends again the vibrations SDL would end. XInputGetState
//! never makes a round trip.
//!
//! The same records feed DirectInput's game controllers (M9 Task 30, D462,
//! D463): every pad that has an XInput slot, with SDL's state as it is
//! (XInputEnable does not gate it), and every joystick that is not a
//! gamepad, which XInput never sees. They are applied in the order they
//! were drained, under the pads' lock, then the windows lock (never the
//! other way round): no code holds the windows lock across a round trip to
//! the main thread, which is where the waker runs.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{
    Runtime,
    dispatch::{blocked, lock},
    vm::Host,
};
use nt_layer::dinput::{self as di, Controller, CtrlEvent, CtrlInput};
use nt_layer::gamepad::{Gamepads, Input, Pad, Power, Rumble};
use nt_layer::windows::Desktop;
use nt_types::window::gamepad as sel;
use platform::gamepad::{Command as G, JoystickInfo, JoystickState, PadEvent, PadInfo, PadPower, PadState};
use platform::service::Command;

type R = std::result::Result<u64, u32>;

const INVALID_PARAMETER: u32 = 87;
const BAD_POINTER: u32 = 998;

/// The process's pads (D454).
#[derive(Debug, Default)]
pub(crate) struct GamepadState {
    pub(crate) model: Gamepads,
    /// A test script was given (`MINWINE_TEST_GAMEPADS`): XInputEnable(TRUE)
    /// applies its next step.
    scripted: bool,
    /// Lines for the log, from the pad waker (which runs on the main
    /// thread), written at the next call.
    logs: Vec<String>,
    /// Every connected pad as DirectInput sees it (D462): its description
    /// (with its XInput slot once it has one; a pad waiting for a slot is
    /// not listed) and its input.
    dinput_pads: BTreeMap<u32, (Controller, CtrlInput)>,
}

fn input(s: &PadState) -> Input {
    Input { buttons: s.buttons, axes: s.axes }
}

fn power(p: PadPower) -> Power {
    match p {
        PadPower::Unknown => Power::Unknown,
        PadPower::Wired => Power::Wired,
        PadPower::Battery(v) => Power::Battery(v),
        PadPower::Charging(v) => Power::Charging(v),
        PadPower::Charged => Power::Charged,
    }
}

fn pad_controller(i: &PadInfo) -> Controller {
    Controller {
        key: i.instance,
        kind: di::Kind::Pad,
        slot: None,
        name: i.name.clone(),
        vendor: i.vendor,
        product: i.product,
        axes: 6,
        buttons: 15,
        hats: 0,
    }
}

fn pad_ctrl_input(s: &PadState) -> CtrlInput {
    di::pad_input(s.buttons, s.axes)
}

fn joystick_controller(i: &JoystickInfo) -> Controller {
    Controller {
        key: i.instance,
        kind: di::Kind::Joystick,
        slot: None,
        name: i.name.clone(),
        vendor: i.vendor,
        product: i.product,
        axes: i.axes,
        buttons: i.buttons,
        hats: i.hats,
    }
}

fn joystick_ctrl_input(s: &JoystickState) -> CtrlInput {
    di::joystick_input(&s.axes, s.buttons, &s.hats)
}

/// The pads DirectInput lists: those that took an XInput slot since the
/// last look (a new pad, or a waiting one a removal let in).
fn pads_listed(g: &mut GamepadState, out: &mut Vec<CtrlEvent>) {
    let GamepadState { model, dinput_pads, .. } = g;
    for (key, (c, input)) in dinput_pads.iter_mut() {
        if c.slot.is_none()
            && let Some(slot) = model.slot_of(*key)
        {
            c.slot = Some(slot as u8);
            out.push(CtrlEvent::Added(c.clone(), input.clone()));
        }
    }
}

/// Apply the platform's pad records to the model at `now` (milliseconds);
/// the game controller records DirectInput gets from them, in order
/// (D462, D463). XInput ignores the joystick records.
fn apply(g: &mut GamepadState, events: Vec<PadEvent>, now: u64) -> Vec<CtrlEvent> {
    let mut out = Vec::new();
    for e in events {
        match e {
            PadEvent::Added(i, s) => {
                g.dinput_pads.insert(i.instance, (pad_controller(&i), pad_ctrl_input(&s)));
                // Its HID twin's identity (D943): the HID device behind
                // SDL's device node, else vendor, product and serial.
                if let Some(t) = g.model.twins() {
                    let sysfs = i.path.as_deref().and_then(|p| sys::hidraw::hid_dir_of(std::path::Path::new(p)));
                    t.pad_added(
                        i.instance,
                        nt_layer::hid::TwinKey {
                            sysfs: sysfs.map(|p| p.to_string_lossy().into_owned()),
                            vendor: i.vendor,
                            product: i.product,
                            serial: i.serial.clone(),
                        },
                    );
                }
                let pad = Pad {
                    key: i.instance,
                    name: i.name,
                    vendor: i.vendor,
                    product: i.product,
                    version: i.version,
                    wireless: i.wireless,
                    rumble: i.rumble,
                    power: power(i.power),
                };
                g.model.added(pad, &input(&s));
                pads_listed(g, &mut out);
            }
            PadEvent::Removed(key) => {
                if let Some(t) = g.model.twins() {
                    t.pad_removed(key);
                }
                g.model.removed(key);
                if g.dinput_pads.remove(&key).is_some_and(|(c, _)| c.slot.is_some()) {
                    out.push(CtrlEvent::Removed(key));
                }
                pads_listed(g, &mut out);
            }
            PadEvent::State(key, s) => {
                g.model.state(key, &input(&s), now);
                if let Some((c, i)) = g.dinput_pads.get_mut(&key) {
                    *i = pad_ctrl_input(&s);
                    if c.slot.is_some() {
                        out.push(CtrlEvent::State(key, i.clone()));
                    }
                }
            }
            PadEvent::Power(key, p) => g.model.power(key, power(p)),
            PadEvent::Error(e) => g.logs.push(format!("gamepad: {e}")),
            PadEvent::JoystickAdded(i, s) => {
                out.push(CtrlEvent::Added(joystick_controller(&i), joystick_ctrl_input(&s)))
            }
            PadEvent::JoystickRemoved(key) => out.push(CtrlEvent::Removed(key)),
            PadEvent::JoystickState(key, s) => out.push(CtrlEvent::State(key, joystick_ctrl_input(&s))),
        }
    }
    out
}

/// DirectInput's game controller records into the devices (D463), at the
/// pump's time `now`; called with the pads' lock held, so records from
/// two drains keep their order.
fn feed_dinput(windows: &Mutex<Desktop>, events: Vec<CtrlEvent>, now: u64) {
    if events.is_empty() {
        return;
    }
    let mut ui = lock(windows);
    for e in events {
        let f = crate::dinput::focus(&ui);
        let Desktop { dinput, windows, .. } = &mut *ui;
        dinput.controller(e, &f, now as u32, &|h| crate::dinput::alive(windows, h));
    }
}

fn rumble_command(r: Rumble) -> Command {
    Command::Gamepad(G::Rumble { instance: r.key, low: r.low, high: r.high })
}

impl<H: Host> Runtime<H> {
    /// The gamepad operation; `None` for another operation.
    pub(crate) fn gamepad_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == nt_types::window::GAMEPAD).then(|| self.gamepad_op(a))
    }

    fn gamepad_op(&self, a: [u64; 12]) -> R {
        let on = self.ensure_gamepads();
        let now = self.now_ms();
        if on && let Some(c) = self.platform.get() {
            let mut g = lock(&self.gamepads);
            let events = c.drain_pad_events();
            let controllers = apply(&mut g, events, now);
            feed_dinput(&self.windows, controllers, now);
        }
        let (index, mem) = (a[1] as u32, &*self.mem);
        let reply = {
            let mut g = lock(&self.gamepads);
            let m = &mut g.model;
            match a[0] {
                sel::STATE => m.get_state(mem, index, a[2], false),
                sel::STATE_EX => m.get_state(mem, index, a[2], true),
                sel::SET_STATE => m.set_state(mem, index, a[2]),
                sel::CAPS => m.capabilities(mem, index, a[2] as u32, a[3], false),
                sel::CAPS_EX => m.capabilities(mem, index, a[2] as u32, a[3], true),
                sel::BATTERY => m.battery(mem, index, a[2] as u8, a[3]),
                sel::KEYSTROKE => m.keystroke(mem, index, a[2], now),
                sel::AUDIO => m.audio(mem, index, (a[2], a[3]), (a[4], a[5])),
                sel::ENABLE => {
                    m.enable(index != 0, now);
                    Ok(nt_layer::gamepad::Reply { code: 0, clear_last_error: false })
                }
                _ => return Err(INVALID_PARAMETER),
            }
        };
        self.gamepad_logs();
        if on {
            self.send_rumble(now);
            // A test script's next step (D454): XInputEnable(TRUE) only.
            if a[0] == sel::ENABLE && index != 0 && lock(&self.gamepads).scripted {
                self.gamepad_test_step();
            }
        }
        let reply = reply.map_err(|_| BAD_POINTER)?;
        Ok(u64::from(reply.code) | if reply.clear_last_error { sel::LAST_ERROR_ZERO } else { 0 })
    }

    /// The platform's gamepad part, started once by XInput's or
    /// DirectInput's first call that needs it (D454, D463): false when
    /// there is none.
    pub(crate) fn ensure_gamepads(&self) -> bool {
        *self.gamepad_start.get_or_init(|| self.start_gamepads())
    }

    /// Start the platform's gamepad part, once: false when there is none
    /// (logged once as a restriction; every slot then reads disconnected).
    fn start_gamepads(&self) -> bool {
        let Some(c) = self.platform.get() else {
            self.log("restriction gamepads-unavailable: no platform service");
            return false;
        };
        let script = match platform::gamepad::test_script() {
            Some(Ok(text)) => Some(text),
            Some(Err(e)) => {
                self.log(&format!("gamepad-test FAIL script: {e}"));
                None
            }
            None => None,
        };
        lock(&self.gamepads).scripted = script.is_some();
        // The XInput twin rule's state, the NT layer's (D943).
        if let Some(gw) = &self.in_process {
            let twins = gw.with_nt_layer(|nt| nt.hid_twins());
            lock(&self.gamepads).model.set_twins(twins);
        }
        // The records of the first pump reach the model before the answer.
        let (state, client, time, ticks) = (self.gamepads.clone(), c.clone(), self.time(), self.ticks());
        let windows = self.windows.clone();
        c.set_pad_waker(Arc::new(move || pad_waker(&state, &windows, &client, ticks.now(&time))));
        let result = c
            .submit(c.generation(), Command::Gamepad(G::Start { script }))
            .and_then(|p| blocked(|| p.wait(Duration::from_secs(10))));
        match result {
            Ok(done) => {
                self.test_failures(&done.payload);
                self.gamepad_logs();
                true
            }
            Err(e) => {
                self.log(&format!("restriction gamepads-unavailable: {e:?}"));
                false
            }
        }
    }

    /// Log a test step's failed lines.
    fn test_failures(&self, payload: &[u8]) {
        for line in String::from_utf8_lossy(payload).lines() {
            self.log(&format!("gamepad-test FAIL {line}"));
        }
    }

    /// Apply the test script's next step on the main thread, then a pump.
    fn gamepad_test_step(&self) {
        let Some(c) = self.platform.get() else { return };
        let result = c
            .submit(c.generation(), Command::Gamepad(G::TestStep))
            .and_then(|p| blocked(|| p.wait(Duration::from_secs(10))));
        match result {
            Ok(done) => self.test_failures(&done.payload),
            Err(e) => self.log(&format!("gamepad-test FAIL step: {e:?}")),
        }
        self.gamepad_logs();
    }

    /// Send the host the vibrations that changed (D454); nobody waits.
    fn send_rumble(&self, now: u64) {
        let Some(c) = self.platform.get() else { return };
        let rumbles = lock(&self.gamepads).model.rumble(now);
        for r in rumbles {
            if let Err(e) = c.post(c.generation(), rumble_command(r)) {
                self.log(&format!("gamepad: rumble of pad {}: {e:?}", r.key));
            }
        }
    }

    /// Write the lines the pad waker kept.
    pub(crate) fn gamepad_logs(&self) {
        let lines = std::mem::take(&mut lock(&self.gamepads).logs);
        for l in lines {
            self.log(&l);
        }
    }

    /// At the process's end: every running vibration stops before the
    /// platform stops (D454; SDL's owner also stops them as it closes the
    /// pads).
    pub(crate) fn stop_gamepads(&self) {
        if self.gamepad_start.get() != Some(&true) {
            return;
        }
        let Some(c) = self.platform.get() else { return };
        let rumbles = lock(&self.gamepads).model.stop_all();
        for r in rumbles {
            if let Ok(p) = c.submit(c.generation(), rumble_command(r)) {
                let _ = blocked(|| p.wait(Duration::from_secs(1)));
            }
        }
    }
}

/// After every pump, on the main thread: the pad records into the model
/// and DirectInput's devices, and the vibrations to send (again) posted.
/// Never waits for the main thread, which is the caller: the windows lock
/// is never held across a round trip to it.
fn pad_waker(state: &Mutex<GamepadState>, windows: &Mutex<Desktop>, client: &platform::service::Client, now: u64) {
    let rumbles = {
        let mut g = lock(state);
        let events = client.drain_pad_events();
        let controllers = apply(&mut g, events, now);
        feed_dinput(windows, controllers, now);
        g.model.rumble(now)
    };
    for r in rumbles {
        if let Err(e) = client.post(client.generation(), rumble_command(r)) {
            lock(state).logs.push(format!("gamepad: rumble of pad {}: {e:?}", r.key));
        }
    }
}

#[cfg(test)]
#[path = "gamepad_tests.rs"]
mod tests;
