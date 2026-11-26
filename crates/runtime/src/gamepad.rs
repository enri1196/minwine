//! Window-bridge operation 112, GAMEPAD (M9 Task 29, D453, D454): XInput's
//! pads. Like POWER (D436) it comes before the thread's queue is made: it is
//! xinput1_4's, not a user32 call. The XInput view (slots, state, packet
//! numbers, keystrokes, vibration) is `nt_layer::gamepad`'s model under its
//! own lock, never the desktop's and never held across a round trip to the
//! main thread. The platform's gamepad part starts at the process's first
//! call; its pad records reach the model after every pump through the pad
//! waker, which also sends again the vibrations SDL would end. XInputGetState
//! never makes a round trip.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{
    Runtime,
    dispatch::{blocked, lock},
    vm::Host,
};
use nt_layer::gamepad::{Gamepads, Input, Pad, Power, Rumble};
use nt_types::window::gamepad as sel;
use platform::gamepad::{Command as G, PadEvent, PadPower, PadState};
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

/// Apply the platform's pad records to the model at `now` (milliseconds).
fn apply(g: &mut GamepadState, events: Vec<PadEvent>, now: u64) {
    for e in events {
        match e {
            PadEvent::Added(i, s) => {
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
            }
            PadEvent::Removed(key) => {
                g.model.removed(key);
            }
            PadEvent::State(key, s) => g.model.state(key, &input(&s), now),
            PadEvent::Power(key, p) => g.model.power(key, power(p)),
            PadEvent::Error(e) => g.logs.push(format!("gamepad: {e}")),
        }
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
        let on = *self.gamepad_start.get_or_init(|| self.start_gamepads());
        let now = self.now_ms();
        if on && let Some(c) = self.platform.get() {
            let events = c.drain_pad_events();
            apply(&mut lock(&self.gamepads), events, now);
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
        // The records of the first pump reach the model before the answer.
        let (state, client, time, ticks) = (self.gamepads.clone(), c.clone(), self.time(), self.ticks());
        c.set_pad_waker(Arc::new(move || pad_waker(&state, &client, ticks.now(&time))));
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
    fn gamepad_logs(&self) {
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

/// After every pump, on the main thread: the pad records into the model,
/// and the vibrations to send (again) posted. Never waits for the main
/// thread, which is the caller.
fn pad_waker(state: &Mutex<GamepadState>, client: &platform::service::Client, now: u64) {
    let events = client.drain_pad_events();
    let rumbles = {
        let mut g = lock(state);
        apply(&mut g, events, now);
        g.model.rumble(now)
    };
    for r in rumbles {
        if let Err(e) = client.post(client.generation(), rumble_command(r)) {
            lock(state).logs.push(format!("gamepad: rumble of pad {}: {e:?}", r.key));
        }
    }
}
