//! XInput's view of the process's pads (M9 Task 29, D453, D454): the user
//! slots, the conversion of a pad's state to XINPUT_GAMEPAD, packet
//! numbers, XInputEnable, the VK_PAD_* keystrokes, the capability, battery
//! and audio answers, and the vibration the host must be given. Pure: the
//! runtime feeds it the platform's pad records and asks it what each
//! XInput call answers; nothing here knows SDL.
//!
//! A pad is known by the platform's key (SDL's instance id), which is never
//! a slot: an added pad takes the lowest free slot 0 to 3, a fifth one waits
//! in arrival order, and a removed pad frees its slot at once, its record,
//! keystrokes and vibration going with it. A pad that comes back is a new
//! connection.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::abi::{
    Plain, XInputBatteryInformation, XInputCapabilities, XInputCapabilitiesEx, XInputGamepad, XInputKeystroke,
    XInputState, XInputVibration,
};
use std::collections::VecDeque;

pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_BAD_ARGUMENTS: u32 = 160;
pub const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
pub const ERROR_EMPTY: u32 = 4306;

/// XUSER_MAX_COUNT.
pub const SLOTS: usize = 4;
/// XUSER_INDEX_ANY: XInputGetKeystroke's "any slot".
pub const INDEX_ANY: u32 = 255;
/// XINPUT_FLAG_GAMEPAD, the only flag XInputGetCapabilities takes.
pub const FLAG_GAMEPAD: u32 = 1;

// XINPUT_GAMEPAD's wButtons.
pub const DPAD_UP: u16 = 0x0001;
pub const DPAD_DOWN: u16 = 0x0002;
pub const DPAD_LEFT: u16 = 0x0004;
pub const DPAD_RIGHT: u16 = 0x0008;
pub const START: u16 = 0x0010;
pub const BACK: u16 = 0x0020;
pub const LEFT_THUMB: u16 = 0x0040;
pub const RIGHT_THUMB: u16 = 0x0080;
pub const LEFT_SHOULDER: u16 = 0x0100;
pub const RIGHT_SHOULDER: u16 = 0x0200;
/// Only ordinal 100 (XInputGetStateEx) reports it (D453).
pub const GUIDE: u16 = 0x0400;
pub const A: u16 = 0x1000;
pub const B: u16 = 0x2000;
pub const X: u16 = 0x4000;
pub const Y: u16 = 0x8000;

/// The XInput button of SDL's positional gamepad buttons 0 to 14, in
/// `SDL_GamepadButton` order: south, east, west, north, back, guide,
/// start, left stick, right stick, left shoulder, right shoulder, D-pad
/// up, down, left, right (D453). SDL's other buttons are not reported.
pub const SDL_BUTTONS: [u16; 15] = [
    A,
    B,
    X,
    Y,
    BACK,
    GUIDE,
    START,
    LEFT_THUMB,
    RIGHT_THUMB,
    LEFT_SHOULDER,
    RIGHT_SHOULDER,
    DPAD_UP,
    DPAD_DOWN,
    DPAD_LEFT,
    DPAD_RIGHT,
];

/// The documented dead zones and trigger threshold (D453).
pub const LEFT_THUMB_DEADZONE: i16 = 7849;
pub const RIGHT_THUMB_DEADZONE: i16 = 8689;
pub const TRIGGER_THRESHOLD: u8 = 30;

// XINPUT_KEYSTROKE's flags.
pub const KEYSTROKE_KEYDOWN: u16 = 0x1;
pub const KEYSTROKE_KEYUP: u16 = 0x2;
pub const KEYSTROKE_REPEAT: u16 = 0x4;

// The VK_PAD_* keys of the documented table.
pub const VK_PAD_A: u16 = 0x5800;
pub const VK_PAD_B: u16 = 0x5801;
pub const VK_PAD_X: u16 = 0x5802;
pub const VK_PAD_Y: u16 = 0x5803;
pub const VK_PAD_RSHOULDER: u16 = 0x5804;
pub const VK_PAD_LSHOULDER: u16 = 0x5805;
pub const VK_PAD_LTRIGGER: u16 = 0x5806;
pub const VK_PAD_RTRIGGER: u16 = 0x5807;
pub const VK_PAD_DPAD_UP: u16 = 0x5810;
pub const VK_PAD_DPAD_DOWN: u16 = 0x5811;
pub const VK_PAD_DPAD_LEFT: u16 = 0x5812;
pub const VK_PAD_DPAD_RIGHT: u16 = 0x5813;
pub const VK_PAD_START: u16 = 0x5814;
pub const VK_PAD_BACK: u16 = 0x5815;
pub const VK_PAD_LTHUMB_PRESS: u16 = 0x5816;
pub const VK_PAD_RTHUMB_PRESS: u16 = 0x5817;
/// The left stick's eight directions: up, down, right, left, up-left,
/// up-right, down-right, down-left (0x5820 to 0x5827).
pub const VK_PAD_LTHUMB_UP: u16 = 0x5820;
/// The right stick's (0x5830 to 0x5837).
pub const VK_PAD_RTHUMB_UP: u16 = 0x5830;

/// The buttons that are keys, in the table's order (the Guide button has
/// no VK_PAD_* key).
const BUTTON_KEYS: [(u16, u16); 14] = [
    (A, VK_PAD_A),
    (B, VK_PAD_B),
    (X, VK_PAD_X),
    (Y, VK_PAD_Y),
    (RIGHT_SHOULDER, VK_PAD_RSHOULDER),
    (LEFT_SHOULDER, VK_PAD_LSHOULDER),
    (DPAD_UP, VK_PAD_DPAD_UP),
    (DPAD_DOWN, VK_PAD_DPAD_DOWN),
    (DPAD_LEFT, VK_PAD_DPAD_LEFT),
    (DPAD_RIGHT, VK_PAD_DPAD_RIGHT),
    (START, VK_PAD_START),
    (BACK, VK_PAD_BACK),
    (LEFT_THUMB, VK_PAD_LTHUMB_PRESS),
    (RIGHT_THUMB, VK_PAD_RTHUMB_PRESS),
];

/// A held key repeats first after this long, then every [`REPEAT_MS`]
/// (minwine's choice, D453).
pub const FIRST_REPEAT_MS: u64 = 400;
pub const REPEAT_MS: u64 = 100;
/// Each slot's keystroke queue holds this many events; one more is dropped.
pub const QUEUE: usize = 32;
/// A nonzero vibration is sent to the host again this long after it was
/// last sent: well inside SDL's longest rumble, 65,535 ms (D454).
pub const REARM_MS: u64 = 30_000;

// XINPUT_CAPABILITIES.
pub const DEVTYPE_GAMEPAD: u8 = 1;
pub const DEVSUBTYPE_GAMEPAD: u8 = 1;
pub const CAPS_FFB_SUPPORTED: u16 = 0x1;
pub const CAPS_WIRELESS: u16 = 0x2;

// XINPUT_BATTERY_INFORMATION.
pub const BATTERY_DEVTYPE_HEADSET: u8 = 1;
pub const BATTERY_TYPE_DISCONNECTED: u8 = 0;
pub const BATTERY_TYPE_WIRED: u8 = 1;
pub const BATTERY_TYPE_UNKNOWN: u8 = 0xFF;
pub const BATTERY_LEVEL_EMPTY: u8 = 0;
pub const BATTERY_LEVEL_LOW: u8 = 1;
pub const BATTERY_LEVEL_MEDIUM: u8 = 2;
pub const BATTERY_LEVEL_FULL: u8 = 3;

/// A pad's power, as SDL reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    /// SDL cannot tell (or failed to).
    Unknown,
    /// No battery: powered through its cable.
    Wired,
    /// On its battery, with SDL's percentage when known.
    Battery(Option<u8>),
    /// Charging, with the percentage when known.
    Charging(Option<u8>),
    /// Charged and plugged in.
    Charged,
}

/// What the host reports when a pad connects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pad {
    /// The platform's key for the pad (SDL's instance id), never a slot.
    pub key: u32,
    pub name: String,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    pub wireless: bool,
    /// SDL reports rumble for it.
    pub rumble: bool,
    pub power: Power,
}

/// A pad's whole state as the host reads it: bit i of `buttons` is SDL's
/// gamepad button i (0 to 14, [`SDL_BUTTONS`]); `axes` are SDL's left X,
/// left Y, right X, right Y, left trigger and right trigger.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub buttons: u32,
    pub axes: [i16; 6],
}

/// A stick's Y as XInput reports it: SDL's value with its bits inverted,
/// up positive, both endpoints kept; 0 stays 0 (D453).
pub fn thumb_y(sdl: i16) -> i16 {
    if sdl == 0 { 0 } else { !sdl }
}

/// A trigger as XInput reports it: SDL's 0 to 32767 to 0 to 255 (D453).
pub fn trigger(sdl: i16) -> u8 {
    let v = i32::from(sdl).clamp(0, 32767);
    ((v * 255 + 16383) / 32767) as u8
}

/// D453's conversion of the host's state to XINPUT_GAMEPAD, with the
/// Guide button.
pub fn gamepad_of(i: &Input) -> XInputGamepad {
    let buttons = SDL_BUTTONS.iter().enumerate().filter(|(n, _)| i.buttons & (1 << n) != 0).fold(0, |b, (_, x)| b | x);
    XInputGamepad {
        buttons,
        left_trigger: trigger(i.axes[4]),
        right_trigger: trigger(i.axes[5]),
        thumb_lx: i.axes[0],
        thumb_ly: thumb_y(i.axes[1]),
        thumb_rx: i.axes[2],
        thumb_ry: thumb_y(i.axes[3]),
    }
}

/// The VK_PAD_* keys `g` holds down, in the table's order.
fn keys(g: &XInputGamepad) -> Vec<u16> {
    let mut k: Vec<u16> = BUTTON_KEYS.iter().filter(|(b, _)| g.buttons & b != 0).map(|(_, v)| *v).collect();
    if g.left_trigger > TRIGGER_THRESHOLD {
        k.push(VK_PAD_LTRIGGER);
    }
    if g.right_trigger > TRIGGER_THRESHOLD {
        k.push(VK_PAD_RTRIGGER);
    }
    k.extend(stick_key(g.thumb_lx, g.thumb_ly, LEFT_THUMB_DEADZONE, VK_PAD_LTHUMB_UP));
    k.extend(stick_key(g.thumb_rx, g.thumb_ry, RIGHT_THUMB_DEADZONE, VK_PAD_RTHUMB_UP));
    k
}

/// A stick's direction key: each axis counts past its dead zone, and two
/// that count make a diagonal.
fn stick_key(x: i16, y: i16, dead: i16, up: u16) -> Option<u16> {
    let (u, d, r, l) = (y > dead, y < -dead, x > dead, x < -dead);
    let offset = match (u, d, l, r) {
        (true, _, true, _) => 4,
        (true, _, _, true) => 5,
        (_, true, _, true) => 6,
        (_, true, true, _) => 7,
        (true, ..) => 0,
        (_, true, ..) => 1,
        (_, _, _, true) => 2,
        (_, _, true, _) => 3,
        _ => return None,
    };
    Some(up + offset)
}

/// A vibration the host must be given: pad `key`'s motors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rumble {
    pub key: u32,
    pub low: u16,
    pub high: u16,
}

/// An XInput call's answer: the DWORD it returns, and whether the caller
/// sets the last error to 0 (D453: a 1167 or 4306 answer that queried a
/// slot). Otherwise the last error is left alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    pub code: u32,
    pub clear_last_error: bool,
}

impl Reply {
    fn code(code: u32) -> Self {
        Reply { code, clear_last_error: false }
    }
    const SUCCESS: Reply = Reply { code: ERROR_SUCCESS, clear_last_error: false };
    const BAD: Reply = Reply { code: ERROR_BAD_ARGUMENTS, clear_last_error: false };
}

/// A guest buffer the answer needed could not be read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault;

/// A key held down: its VK_PAD_* code and when it repeats next (`None`
/// for a key held when the pad connected, which never went down).
#[derive(Clone, Copy, Debug)]
struct Held {
    key: u16,
    next: Option<u64>,
}

#[derive(Debug)]
struct Slot {
    pad: Pad,
    /// The pad's state now.
    live: XInputGamepad,
    /// The packet number and the data it numbers.
    packet: u32,
    packet_data: XInputGamepad,
    /// The keys down in the state the keystrokes were last derived from.
    held: Vec<Held>,
    /// Keystrokes (Unicode and HidCode 0) with their process-wide sequence
    /// numbers.
    queue: VecDeque<(u64, XInputKeystroke)>,
    /// XInputSetState's last value, and what the host was last sent.
    vibration: (u16, u16),
    sent: (u16, u16),
    sent_at: u64,
}

/// The process's pads (D454): slots, the pads waiting for one, and the
/// XInputEnable flag.
#[derive(Debug)]
pub struct Gamepads {
    slots: [Option<Slot>; SLOTS],
    waiting: VecDeque<(Pad, XInputGamepad)>,
    enabled: bool,
    sequence: u64,
    /// The process is ending: no vibration is sent any more.
    ended: bool,
    /// The XInput twin rule (D943): a pad whose HID collection the process
    /// reads is out of XInput.
    twins: Option<std::sync::Arc<crate::hid::Twins>>,
}

impl Default for Gamepads {
    fn default() -> Self {
        Gamepads {
            slots: Default::default(),
            waiting: VecDeque::new(),
            enabled: true,
            sequence: 0,
            ended: false,
            twins: None,
        }
    }
}

fn valid(index: u32) -> bool {
    (index as usize) < SLOTS
}

fn write(mem: &dyn GuestMemory, at: u64, b: &[u8]) -> Result<(), Fault> {
    mem.write(at, b).map_err(|_| Fault)
}

/// Write the structure `v` to `at`.
fn put<T: Plain>(mem: &dyn GuestMemory, at: u64, v: &T) -> Result<(), Fault> {
    mem.write_pod(GuestPtr::new(at), v).map_err(|_| Fault)
}

impl Gamepads {
    /// The XInput twin rule's state (D943), shared with the NT layer's HID
    /// collections.
    pub fn set_twins(&mut self, twins: std::sync::Arc<crate::hid::Twins>) {
        self.twins = Some(twins);
    }

    pub fn twins(&self) -> Option<&std::sync::Arc<crate::hid::Twins>> {
        self.twins.as_ref()
    }

    /// Is slot `s`'s pad out of XInput while its HID collection is read?
    fn hidden(&self, s: &Slot) -> bool {
        self.twins.as_ref().is_some_and(|t| t.hidden(s.pad.key))
    }

    /// XInputEnable's process-wide flag.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The slot of pad `key`, if it has one.
    pub fn slot_of(&self, key: u32) -> Option<usize> {
        self.slots.iter().position(|s| s.as_ref().is_some_and(|s| s.pad.key == key))
    }

    /// How many pads wait for a slot.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// A pad connected with state `input`: it takes the lowest free slot,
    /// or waits for one. A key already known changes nothing.
    pub fn added(&mut self, pad: Pad, input: &Input) -> Option<usize> {
        if let Some(i) = self.slot_of(pad.key) {
            return Some(i);
        }
        if self.waiting.iter().any(|(p, _)| p.key == pad.key) {
            return None;
        }
        let g = gamepad_of(input);
        match self.slots.iter().position(Option::is_none) {
            Some(i) => {
                self.connect(i, pad, g);
                Some(i)
            }
            None => {
                self.waiting.push_back((pad, g));
                None
            }
        }
    }

    /// Slot `i` gets a new connection: packet 1, and the keys it holds are
    /// held without a KEYDOWN.
    fn connect(&mut self, i: usize, pad: Pad, g: XInputGamepad) {
        let shown = if self.enabled { g } else { XInputGamepad::default() };
        let held = keys(&shown).into_iter().map(|key| Held { key, next: None }).collect();
        self.slots[i] = Some(Slot {
            pad,
            live: g,
            packet: 1,
            packet_data: g,
            held,
            queue: VecDeque::new(),
            vibration: (0, 0),
            sent: (0, 0),
            sent_at: 0,
        });
    }

    /// A pad went: its slot is free at once (the first waiting pad takes
    /// it) and its keystrokes and vibration go. The freed slot, if any.
    pub fn removed(&mut self, key: u32) -> Option<usize> {
        self.waiting.retain(|(p, _)| p.key != key);
        let i = self.slot_of(key)?;
        self.slots[i] = None;
        if let Some((pad, g)) = self.waiting.pop_front() {
            self.connect(i, pad, g);
        }
        Some(i)
    }

    /// Pad `key`'s whole state now (pumped at `now`, milliseconds): the
    /// packet number moves when the data change (the Guide bit included),
    /// and the keys that went down or up are queued.
    pub fn state(&mut self, key: u32, input: &Input, now: u64) {
        let g = gamepad_of(input);
        if let Some((_, w)) = self.waiting.iter_mut().find(|(p, _)| p.key == key) {
            *w = g;
            return;
        }
        let Some(i) = self.slot_of(key) else { return };
        let enabled = self.enabled;
        let s = self.slots[i].as_mut().expect("slot");
        s.live = g;
        if enabled {
            Self::number(s);
            self.derive(i, g, now);
        }
    }

    /// The packet number moves if the data changed since it last did.
    fn number(s: &mut Slot) {
        if s.live != s.packet_data {
            s.packet = s.packet.wrapping_add(1);
            s.packet_data = s.live;
        }
    }

    /// Pad `key`'s power changed.
    pub fn power(&mut self, key: u32, power: Power) {
        if let Some((p, _)) = self.waiting.iter_mut().find(|(p, _)| p.key == key) {
            p.power = power;
        }
        if let Some(i) = self.slot_of(key) {
            self.slots[i].as_mut().expect("slot").pad.power = power;
        }
    }

    /// XInputEnable: off, the pads read as at rest (their held keys go up)
    /// with the packet number kept, and the vibration stops on the host but
    /// is kept; on, the live state is back (the packet number moves if it
    /// changed meanwhile) and so is the vibration.
    pub fn enable(&mut self, on: bool, now: u64) {
        if on == self.enabled {
            return;
        }
        self.enabled = on;
        for i in 0..SLOTS {
            let Some(s) = self.slots[i].as_mut() else { continue };
            let to = if on {
                Self::number(s);
                s.live
            } else {
                XInputGamepad::default()
            };
            self.derive(i, to, now);
        }
    }

    /// Queue slot `i`'s key changes from its held keys to `to`'s: the keys
    /// that went up, then those that went down, in the table's order.
    fn derive(&mut self, i: usize, to: XInputGamepad, now: u64) {
        let keys = keys(&to);
        let s = self.slots[i].as_mut().expect("slot");
        let mut events = Vec::new();
        s.held.retain(|h| {
            let kept = keys.contains(&h.key);
            if !kept {
                events.push((h.key, KEYSTROKE_KEYUP));
            }
            kept
        });
        for k in keys {
            if !s.held.iter().any(|h| h.key == k) {
                s.held.push(Held { key: k, next: Some(now + FIRST_REPEAT_MS) });
                events.push((k, KEYSTROKE_KEYDOWN));
            }
        }
        for (key, flags) in events {
            self.push(i, key, flags);
        }
    }

    fn push(&mut self, i: usize, key: u16, flags: u16) {
        let n = self.sequence;
        let s = self.slots[i].as_mut().expect("slot");
        if s.queue.len() < QUEUE {
            let k = XInputKeystroke { virtual_key: key, flags, user_index: i as u8, ..Default::default() };
            s.queue.push_back((n, k));
            self.sequence += 1;
        }
    }

    /// The repeats due at `now`: one per held key, at most, per read.
    fn repeats(&mut self, now: u64) {
        for i in 0..SLOTS {
            let mut due = Vec::new();
            let Some(s) = self.slots[i].as_mut() else { continue };
            for h in &mut s.held {
                if let Some(next) = h.next
                    && now >= next
                {
                    let mut n = next + REPEAT_MS;
                    while n <= now {
                        n += REPEAT_MS;
                    }
                    h.next = Some(n);
                    due.push(h.key);
                }
            }
            for key in due {
                self.push(i, key, KEYSTROKE_KEYDOWN | KEYSTROKE_REPEAT);
            }
        }
    }

    /// A valid slot with no pad: 1167, the last error set to 0 when the
    /// slot was queried (enabled, D453).
    fn absent(&self) -> Reply {
        Reply { code: ERROR_DEVICE_NOT_CONNECTED, clear_last_error: self.enabled }
    }

    fn slot(&self, index: u32) -> Option<&Slot> {
        self.slots.get(index as usize).and_then(Option::as_ref).filter(|s| !self.hidden(s))
    }

    /// XInputGetState (`ex` false) and ordinal 100 (`ex` true) into `out`.
    pub fn get_state(&self, mem: &dyn GuestMemory, index: u32, out: u64, ex: bool) -> Result<Reply, Fault> {
        if !valid(index) || out == 0 {
            return Ok(Reply::BAD);
        }
        let Some(s) = self.slot(index) else { return Ok(self.absent()) };
        let mut gamepad = if self.enabled { s.live } else { XInputGamepad::default() };
        if !ex {
            gamepad.buttons &= !GUIDE;
        }
        put(mem, out, &XInputState { packet_number: s.packet, gamepad })?;
        Ok(Reply::SUCCESS)
    }

    /// XInputSetState: the XINPUT_VIBRATION at `vibration` is read only
    /// for a connected slot, and kept; [`Gamepads::rumble`] says what the
    /// host needs.
    pub fn set_state(&mut self, mem: &dyn GuestMemory, index: u32, vibration: u64) -> Result<Reply, Fault> {
        if !valid(index) || vibration == 0 {
            return Ok(Reply::BAD);
        }
        if self.slot(index).is_none() {
            return Ok(self.absent());
        }
        let v: XInputVibration = mem.read_pod(GuestPtr::new(vibration)).map_err(|_| Fault)?;
        self.slots[index as usize].as_mut().expect("slot").vibration = (v.left_motor_speed, v.right_motor_speed);
        Ok(Reply::SUCCESS)
    }

    /// XInputGetCapabilities (`ex` false, 20 bytes) and ordinal 108 after
    /// its first argument (`ex` true, 32 bytes) into `out`.
    pub fn capabilities(
        &self,
        mem: &dyn GuestMemory,
        index: u32,
        flags: u32,
        out: u64,
        ex: bool,
    ) -> Result<Reply, Fault> {
        if !valid(index) || flags > FLAG_GAMEPAD || out == 0 {
            return Ok(Reply::BAD);
        }
        let Some(s) = self.slot(index) else { return Ok(self.absent()) };
        let p = &s.pad;
        let reach = XInputGamepad {
            // Every reported button bit but Guide (0x0400) and 0x0800: 0xF3FF.
            buttons: !GUIDE & !0x0800,
            left_trigger: 0xFF,
            right_trigger: 0xFF,
            thumb_lx: 0xFFC0u16 as i16,
            thumb_ly: 0xFFC0u16 as i16,
            thumb_rx: 0xFFC0u16 as i16,
            thumb_ry: 0xFFC0u16 as i16,
        };
        let motor: u16 = if p.rumble { 0xFFFF } else { 0 };
        let capabilities = XInputCapabilities {
            ty: DEVTYPE_GAMEPAD,
            sub_type: DEVSUBTYPE_GAMEPAD,
            flags: if p.rumble { CAPS_FFB_SUPPORTED } else { 0 } | if p.wireless { CAPS_WIRELESS } else { 0 },
            gamepad: reach,
            vibration: XInputVibration { left_motor_speed: motor, right_motor_speed: motor },
        };
        if ex {
            let caps = XInputCapabilitiesEx {
                capabilities,
                vendor_id: p.vendor,
                product_id: p.product,
                version_number: p.version,
                ..Default::default()
            };
            put(mem, out, &caps)?;
        } else {
            put(mem, out, &capabilities)?;
        }
        Ok(Reply::SUCCESS)
    }

    /// XInputGetBatteryInformation into `out`. A disconnected slot is
    /// still written: BATTERY_TYPE_DISCONNECTED, BATTERY_LEVEL_EMPTY.
    pub fn battery(&self, mem: &dyn GuestMemory, index: u32, device: u8, out: u64) -> Result<Reply, Fault> {
        if !valid(index) || out == 0 {
            return Ok(Reply::BAD);
        }
        const NONE: XInputBatteryInformation =
            XInputBatteryInformation { battery_type: BATTERY_TYPE_DISCONNECTED, battery_level: BATTERY_LEVEL_EMPTY };
        let Some(s) = self.slot(index) else {
            put(mem, out, &NONE)?;
            return Ok(self.absent());
        };
        let b = if device == BATTERY_DEVTYPE_HEADSET { NONE } else { battery_of(&s.pad) };
        put(mem, out, &b)?;
        Ok(Reply::SUCCESS)
    }

    /// XInputGetKeystroke into `out` at `now` (milliseconds): slot
    /// `index`'s oldest keystroke, or with [`INDEX_ANY`] the oldest of any
    /// slot. While disabled nothing is read.
    pub fn keystroke(&mut self, mem: &dyn GuestMemory, index: u32, out: u64, now: u64) -> Result<Reply, Fault> {
        if (!valid(index) && index != INDEX_ANY) || out == 0 {
            return Ok(Reply::BAD);
        }
        if !self.enabled {
            let absent = index != INDEX_ANY && self.slot(index).is_none();
            return Ok(Reply::code(if absent { ERROR_DEVICE_NOT_CONNECTED } else { ERROR_EMPTY }));
        }
        if index != INDEX_ANY && self.slot(index).is_none() {
            return Ok(self.absent());
        }
        self.repeats(now);
        let from = if index == INDEX_ANY {
            (0..SLOTS)
                .filter_map(|i| self.slot(i as u32).and_then(|s| s.queue.front()).map(|(n, _)| (*n, i)))
                .min()
                .map(|(_, i)| i)
        } else {
            Some(index as usize).filter(|&i| self.slots[i].as_ref().is_some_and(|s| !s.queue.is_empty()))
        };
        let Some(i) = from else { return Ok(Reply { code: ERROR_EMPTY, clear_last_error: true }) };
        let s = self.slots[i].as_mut().expect("slot");
        let (_, k) = *s.queue.front().expect("an event");
        put(mem, out, &k)?;
        s.queue.pop_front();
        Ok(Reply::SUCCESS)
    }

    /// XInputGetAudioDeviceIds: no pad headset is exposed, so a connected
    /// pad has none (both counts 0, an empty string in a buffer of at least
    /// one unit). Not gated by XInputEnable.
    pub fn audio(
        &self,
        mem: &dyn GuestMemory,
        index: u32,
        render: (u64, u64),
        capture: (u64, u64),
    ) -> Result<Reply, Fault> {
        // A buffer without its count, or no count at all (r1 `audio-null-*`,
        // `audio-render-only`, `audio-capture-only`, `audio-bad-render`).
        let ((rb, rc), (cb, cc)) = (render, capture);
        if !valid(index) || (rc == 0 && cc == 0) || (rb != 0 && rc == 0) || (cb != 0 && cc == 0) {
            return Ok(Reply::BAD);
        }
        if self.slot(index).is_none() {
            return Ok(Reply { code: ERROR_DEVICE_NOT_CONNECTED, clear_last_error: true });
        }
        for (buffer, count) in [render, capture] {
            if count == 0 {
                continue;
            }
            let n = mem.read_u32(count).map_err(|_| Fault)?;
            if buffer != 0 && n >= 1 {
                write(mem, buffer, &[0, 0])?;
            }
            write(mem, count, &0u32.to_le_bytes())?;
        }
        Ok(Reply::SUCCESS)
    }

    /// What the host must be given now: each pad's vibration (stopped while
    /// disabled, never sent to a pad without rumble) when it differs from
    /// what was sent, and a nonzero one again every [`REARM_MS`].
    pub fn rumble(&mut self, now: u64) -> Vec<Rumble> {
        let enabled = self.enabled;
        let mut out = Vec::new();
        if self.ended {
            return out;
        }
        let twins = self.twins.clone();
        for s in self.slots.iter_mut().flatten() {
            // A hidden pad's vibration stops: its HID reports drive it (D943).
            let hidden = twins.as_ref().is_some_and(|t| t.hidden(s.pad.key));
            let target = if enabled && s.pad.rumble && !hidden { s.vibration } else { (0, 0) };
            let rearm = target != (0, 0) && now.saturating_sub(s.sent_at) >= REARM_MS;
            if target != s.sent || rearm {
                out.push(Rumble { key: s.pad.key, low: target.0, high: target.1 });
                s.sent = target;
                s.sent_at = now;
            }
        }
        out
    }

    /// At the process's end: every vibration still running stops, and no
    /// other is sent.
    pub fn stop_all(&mut self) -> Vec<Rumble> {
        self.ended = true;
        let mut out = Vec::new();
        for s in self.slots.iter_mut().flatten() {
            if s.sent != (0, 0) {
                out.push(Rumble { key: s.pad.key, low: 0, high: 0 });
                s.sent = (0, 0);
            }
        }
        out
    }
}

/// A battery level from SDL's percentage (D453); FULL when SDL does not
/// know it.
pub fn level(percent: Option<u8>) -> u8 {
    match percent {
        Some(0..=5) => BATTERY_LEVEL_EMPTY,
        Some(6..=40) => BATTERY_LEVEL_LOW,
        Some(41..=70) => BATTERY_LEVEL_MEDIUM,
        _ => BATTERY_LEVEL_FULL,
    }
}

/// A connected pad's XINPUT_BATTERY_INFORMATION (D453): a pad on its cable
/// is WIRED and FULL; one on its battery (wireless, or SDL says so) is
/// BATTERY_TYPE_UNKNOWN, no chemistry being claimed, with SDL's level.
pub fn battery_of(pad: &Pad) -> XInputBatteryInformation {
    let on_battery = match pad.power {
        Power::Battery(_) => true,
        Power::Wired => false,
        _ => pad.wireless,
    };
    if !on_battery {
        return XInputBatteryInformation { battery_type: BATTERY_TYPE_WIRED, battery_level: BATTERY_LEVEL_FULL };
    }
    let battery_level = match pad.power {
        Power::Charged => BATTERY_LEVEL_FULL,
        Power::Battery(p) | Power::Charging(p) => level(p),
        _ => level(None),
    };
    XInputBatteryInformation { battery_type: BATTERY_TYPE_UNKNOWN, battery_level }
}

#[cfg(test)]
mod tests;
