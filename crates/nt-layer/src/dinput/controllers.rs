//! Game controllers as DirectInput devices (M9 Task 30, D462): every
//! SDL-mapped pad, shown as Windows shows an XInput pad, and every SDL
//! joystick without a gamepad mapping, as a generic HID joystick. Their
//! identity (GUIDs, device path, names), their objects in
//! `c_dfDIJoystick2`'s layout, the mapping of SDL's state onto those
//! objects and DIPROP_RANGE, and the hotplug rules. No native run showed
//! these values (D459 item 6): they are Microsoft's documentation or
//! minwine's rules, unobserved.
//!
//! The runtime reports each controller's connection, state and removal
//! ([`CtrlEvent`]) after each pump (D463); the model keeps every controller
//! the process has seen, connected or gone, so that a device object
//! outlives its device and a returning device gets its GUID back.

use super::*;
use std::borrow::Cow;

/// DIERR_UNPLUGGED: Acquire of a game controller that is gone (D462).
pub const UNPLUGGED: u32 = 0x8004_0209;

/// GUID_DEVCLASS_HIDCLASS, DIPROP_GUIDANDPATH's class (D462).
pub const GUID_DEVCLASS_HIDCLASS: Guid =
    guid(0x745A_17A0, 0x74D3, 0x11D0, [0xB6, 0xFE, 0x00, 0xA0, 0xC9, 0x0F, 0x57, 0xDA]);
/// GUID_DEVINTERFACE_HID, the device path's interface class (D462).
pub const GUID_DEVINTERFACE_HID: Guid =
    guid(0x4D1E_55B2, 0xF16F, 0x11CF, [0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30]);

/// The most axes, POVs and buttons a joystick presents: DIJOYSTATE2's six
/// axes and two sliders, four POVs and 128 buttons (D462).
pub const MAX_AXES: u32 = 8;
pub const MAX_POVS: u32 = 4;
pub const MAX_BUTTONS: u32 = 128;

impl Shape {
    /// A pad (D462): X, Y, Z, Rx and Ry, the D-pad's POV, ten buttons.
    pub const PAD: Shape = Shape { axes: 5, povs: 1, buttons: 10 };

    /// A joystick's objects from SDL's counts: the first eight axes, four
    /// hats and 128 buttons.
    pub fn joystick(axes: u32, buttons: u32, hats: u32) -> Shape {
        Shape {
            axes: axes.min(MAX_AXES) as u8,
            povs: hats.min(MAX_POVS) as u8,
            buttons: buttons.min(MAX_BUTTONS) as u8,
        }
    }
}

/// guidProduct (D462): DirectInput's documented HID form, Data1
/// `vendor | product << 16`, Data4 `00 00 'P' 'I' 'D' 'V' 'I' 'D'`.
pub fn product_guid(vendor: u16, product: u16) -> Guid {
    guid(u32::from(vendor) | u32::from(product) << 16, 0, 0, [0, 0, b'P', b'I', b'D', b'V', b'I', b'D'])
}

/// guidInstance (D462): Data1 as guidProduct's, Data2 the ordinal among
/// the connected devices with the same ids, Data4 `00 00 'M' 'I' 'N' 'W'
/// 'N' 'E'`.
pub fn instance_guid(vendor: u16, product: u16, ordinal: u16) -> Guid {
    guid(u32::from(vendor) | u32::from(product) << 16, ordinal, 0, [0, 0, b'M', b'I', b'N', b'W', b'N', b'E'])
}

/// DIPROP_GUIDANDPATH's path (D462, as written there): a pad has `&ig_`
/// and its XInput slot in hex, a joystick has none; the trailing GUID is
/// GUID_DEVINTERFACE_HID.
pub fn device_path(vendor: u16, product: u16, slot: Option<u8>, ordinal: u16) -> String {
    let ig = slot.map(|s| format!("&ig_{s:02x}")).unwrap_or_default();
    format!(
        "\\\\?\\hid#vid_{vendor:04x}&pid_{product:04x}{ig}#minwine&{ordinal:x}&0000#{{4d1e55b2-f16f-11cf-88cb-001111000030}}"
    )
}

/// The axes in DIJOYSTATE2's order: GUID, Windows' HID name, HID usage
/// (page 1).
const AXES: [(Guid, &str, u16); 8] = [
    (GUID_X_AXIS, "X Axis", 0x30),
    (GUID_Y_AXIS, "Y Axis", 0x31),
    (GUID_Z_AXIS, "Z Axis", 0x32),
    (GUID_RX_AXIS, "X Rotation", 0x33),
    (GUID_RY_AXIS, "Y Rotation", 0x34),
    (GUID_RZ_AXIS, "Z Rotation", 0x35),
    (GUID_SLIDER, "Slider", 0x36),
    (GUID_SLIDER, "Slider", 0x36),
];

/// A game controller's objects (D462): the axes at 0 to 28, the POVs at
/// 32 to 44 and the buttons from 48 (`c_dfDIJoystick2`'s native offsets),
/// each kind's instances from 0, in that order.
pub fn controller_objects(shape: Shape) -> Vec<Object> {
    let mut v = Vec::new();
    for (n, (guid, name, usage)) in AXES.iter().take(usize::from(shape.axes)).enumerate() {
        let n = n as u32;
        v.push(Object {
            guid: *guid,
            ofs: 4 * n,
            ty: (n << 8) | DIDFT_ABSAXIS,
            flags: DIDOI_ASPECTPOSITION,
            name: (*name).to_string(),
            usage_page: 1,
            usage: *usage,
        });
    }
    for n in 0..u32::from(shape.povs) {
        v.push(Object {
            guid: GUID_POV,
            ofs: 32 + 4 * n,
            ty: (n << 8) | DIDFT_POV,
            flags: 0,
            name: "Hat Switch".to_string(),
            usage_page: 1,
            usage: 0x39,
        });
    }
    for n in 0..u32::from(shape.buttons) {
        v.push(Object {
            guid: GUID_BUTTON,
            ofs: 48 + n,
            ty: (n << 8) | DIDFT_PSHBUTTON,
            flags: 0,
            name: format!("Button {n}"),
            usage_page: 9,
            usage: n as u16 + 1,
        });
    }
    v
}

/// A game controller's input in its objects' terms: each axis as an SDL
/// value (-32768 to 32767), each POV in hundredths of a degree (u32::MAX
/// centred), the buttons as bits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CtrlInput {
    pub axes: Vec<i32>,
    pub povs: Vec<u32>,
    pub buttons: u128,
}

/// A hat's SDL bits (`SDL_HAT_UP` 1, `RIGHT` 2, `DOWN` 4, `LEFT` 8) as a
/// POV: hundredths of a degree clockwise from up, 0xFFFFFFFF centred
/// (D462). Opposite directions cancel.
pub fn hat_angle(bits: u8) -> u32 {
    let x = i32::from(bits & 2 != 0) - i32::from(bits & 8 != 0);
    let y = i32::from(bits & 4 != 0) - i32::from(bits & 1 != 0);
    match (x, y) {
        (0, -1) => 0,
        (1, -1) => 4500,
        (1, 0) => 9000,
        (1, 1) => 13500,
        (0, 1) => 18000,
        (-1, 1) => 22500,
        (-1, 0) => 27000,
        (-1, -1) => 31500,
        _ => u32::MAX,
    }
}

/// SDL's positional gamepad buttons (Task 29's `PadState` bits) of the
/// pad's buttons 0 to 9: A, B, X, Y, left and right shoulder, Back,
/// Start, left and right stick (D462). The Guide button (bit 5) is none.
const PAD_BUTTONS: [u32; 10] = [0, 1, 2, 3, 9, 10, 4, 6, 7, 8];

/// A pad's input from Task 29's state (D462): X and Y the left stick (Y
/// down, as SDL reports it), Z the left trigger minus the right trigger,
/// Rx and Ry the right stick, the D-pad as POV 0, ten buttons.
pub fn pad_input(buttons: u32, axes: [i16; 6]) -> CtrlInput {
    let z = i32::from(axes[4].max(0)) - i32::from(axes[5].max(0));
    let dpad = (0..4).fold(0u8, |h, i| {
        // D-pad up, down, left, right (bits 11 to 14) as SDL_HAT_UP,
        // DOWN, LEFT, RIGHT.
        let hat = [1, 4, 8, 2][i];
        if buttons >> (11 + i) & 1 != 0 { h | hat } else { h }
    });
    let mut b = 0u128;
    for (i, sdl) in PAD_BUTTONS.iter().enumerate() {
        if buttons >> sdl & 1 != 0 {
            b |= 1 << i;
        }
    }
    CtrlInput {
        axes: vec![i32::from(axes[0]), i32::from(axes[1]), z, i32::from(axes[2]), i32::from(axes[3])],
        povs: vec![hat_angle(dpad)],
        buttons: b,
    }
}

/// A joystick's input from its SDL state (D462): its first eight axes,
/// its first four hats, its first 128 buttons.
pub fn joystick_input(axes: &[i16], buttons: u128, hats: &[u8]) -> CtrlInput {
    CtrlInput {
        axes: axes.iter().take(MAX_AXES as usize).map(|v| i32::from(*v)).collect(),
        povs: hats.iter().take(MAX_POVS as usize).map(|h| hat_angle(*h)).collect(),
        buttons,
    }
}

/// An SDL axis value onto an axis's properties (D462): the dead zone
/// around the centre reads the centre, beyond the saturation reads the
/// end, linear between; then linearly onto DIPROP_RANGE.
pub fn scale(v: i32, p: &ObjectProps) -> i32 {
    let v = v.clamp(-32768, 32767);
    let full = if v < 0 { 32768.0 } else { 32767.0 };
    let at = f64::from(v.unsigned_abs()) / full * 10000.0;
    let (dz, sat) = (f64::from(p.dead_zone), f64::from(p.saturation));
    let frac = if at <= dz {
        0.0
    } else if at >= sat {
        1.0
    } else {
        (at - dz) / (sat - dz)
    };
    let v = frac * full * f64::from(v.signum());
    let (lo, hi) = (f64::from(p.range.0), f64::from(p.range.1));
    let out = (lo + (v + 32768.0) * (hi - lo) / 65535.0).round();
    out.clamp(lo, hi) as i32
}

/// What the runtime reports of a game controller when it connects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Controller {
    /// SDL's instance id: a key, never part of an identity (D462).
    pub key: u32,
    /// [`Kind::Pad`] or [`Kind::Joystick`].
    pub kind: Kind,
    /// A pad's XInput slot; `None` for a joystick.
    pub slot: Option<u8>,
    pub name: String,
    pub vendor: u16,
    pub product: u16,
    /// SDL's counts of a joystick's axes, buttons and hats (a pad's
    /// objects are fixed).
    pub axes: u32,
    pub buttons: u32,
    pub hats: u32,
}

/// A game controller record, after a pump (D463).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CtrlEvent {
    Added(Controller, CtrlInput),
    Removed(u32),
    /// The controller's whole input after a pump that changed it.
    State(u32, CtrlInput),
}

/// A game controller the process has seen: connected (with its SDL key)
/// or gone. Its index in [`DirectInput`]'s list never changes, so devices
/// keep it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ctrl {
    pub(super) guid: Guid,
    pub(super) kind: Kind,
    pub(super) name: String,
    pub(super) vendor: u16,
    pub(super) product: u16,
    pub(super) ordinal: u16,
    /// A pad's XInput slot, the last one while it is gone.
    pub(super) slot: Option<u8>,
    /// SDL's instance id while connected.
    pub(super) key: Option<u32>,
    /// When it (last) connected: the joysticks' order.
    pub(super) order: u64,
    pub(super) shape: Shape,
    pub(super) input: CtrlInput,
    /// DIPROP_JOYSTICKID when it went.
    pub(super) joy_id: u32,
}

impl Ctrl {
    pub(super) fn connected(&self) -> bool {
        self.key.is_some()
    }

    pub(super) fn path(&self) -> String {
        let slot = if self.kind == Kind::Pad { self.slot } else { None };
        device_path(self.vendor, self.product, slot, self.ordinal)
    }

    fn instance(&self) -> Instance {
        Instance {
            instance: self.guid,
            product: product_guid(self.vendor, self.product),
            kind: self.kind,
            alias: false,
            name: Cow::Owned(self.name.clone()),
            shape: self.shape,
        }
    }
}

impl Device {
    /// Object `o`'s value from a controller's input: an axis scaled by its
    /// properties, a POV's angle, a button 1 or 0.
    pub(super) fn ctrl_value(&self, o: usize, input: &CtrlInput) -> i32 {
        let obj = &self.objects[o];
        let n = instance(obj.ty) as usize;
        if obj.is_axis() {
            scale(input.axes.get(n).copied().unwrap_or(0), &self.props[o])
        } else if obj.is_pov() {
            input.povs.get(n).copied().unwrap_or(u32::MAX) as i32
        } else {
            i32::from(n < 128 && input.buttons >> n & 1 != 0)
        }
    }
}

/// UTF-16 path `at` (NUL-terminated), at most `max` units.
fn read_path(mem: &dyn GuestMemory, at: u64, max: usize) -> Result<String, Error> {
    let mut units = Vec::new();
    for i in 0..max as u64 {
        let b = read(mem, at + 2 * i, 2)?;
        let u = u16::from_le_bytes([b[0], b[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    Ok(String::from_utf16_lossy(&units))
}

impl DirectInput {
    /// The connected game controllers in EnumDevices' order (D462): the
    /// pads in XInput slot order, then the joysticks in connection order.
    pub(super) fn listed(&self) -> Vec<usize> {
        let connected = |k: Kind| {
            let mut v: Vec<usize> = (0..self.controllers.len())
                .filter(|&i| self.controllers[i].connected() && self.controllers[i].kind == k)
                .collect();
            v.sort_by_key(|&i| (self.controllers[i].slot.unwrap_or(u8::MAX), self.controllers[i].order));
            v
        };
        let mut pads = connected(Kind::Pad);
        let mut joysticks = connected(Kind::Joystick);
        joysticks.sort_by_key(|&i| self.controllers[i].order);
        pads.append(&mut joysticks);
        pads
    }

    /// The listed controllers' instances.
    pub(super) fn controller_instances(&self) -> Vec<Instance> {
        self.listed().into_iter().map(|i| self.controllers[i].instance()).collect()
    }

    /// The controller with instance GUID `g`, connected or gone.
    pub(super) fn ctrl_by_guid(&self, g: &Guid) -> Option<usize> {
        self.controllers.iter().position(|c| &c.guid == g)
    }

    /// A connected controller's instance and index, for CreateDevice.
    pub(super) fn connected_instance(&self, g: &Guid) -> Option<(Instance, usize)> {
        let i = self.ctrl_by_guid(g).filter(|&i| self.controllers[i].connected())?;
        Some((self.controllers[i].instance(), i))
    }

    /// DIPROP_JOYSTICKID (D462): the index among the listed game
    /// controllers; a gone one keeps the index it had.
    pub(super) fn joystick_id(&self, i: usize) -> u32 {
        match self.listed().iter().position(|&j| j == i) {
            Some(n) => n as u32,
            None => self.controllers[i].joy_id,
        }
    }

    /// FindDevice for a HID path (D462): the connected controller whose
    /// path equals `name` ignoring case.
    pub(super) fn find_path(&self, mem: &dyn GuestMemory, class: &Guid, name: u64) -> Result<Option<Guid>, Error> {
        if class != &GUID_DEVCLASS_HIDCLASS && class != &GUID_DEVINTERFACE_HID {
            return Ok(None);
        }
        // MAX_PATH's worth, and a little more: no path of ours is longer.
        let path = read_path(mem, name, 1024)?;
        Ok(self
            .listed()
            .into_iter()
            .find(|&i| self.controllers[i].path().eq_ignore_ascii_case(&path))
            .map(|i| self.controllers[i].guid))
    }

    /// A joystick had more objects than DirectInput's layout holds since the
    /// last call: the runtime logs `directinput-joystick-objects truncated`
    /// (once, D462).
    pub fn take_truncated(&mut self) -> bool {
        std::mem::take(&mut self.truncated)
    }

    /// One game controller record (D463), at `time` (the pump's): a
    /// connection, a removal, or a whole state that takes one sequence
    /// number for the device's records of this pump.
    pub fn controller(&mut self, e: CtrlEvent, f: &Focus, time: u32, alive: &dyn Fn(u64) -> bool) {
        self.sync_focus(f, alive);
        match e {
            CtrlEvent::Added(c, input) => self.controller_added(c, input, f, time),
            CtrlEvent::Removed(key) => self.controller_removed(key),
            CtrlEvent::State(key, input) => self.controller_state(key, input, f, time),
        }
    }

    fn connected_key(&self, key: u32) -> Option<usize> {
        self.controllers.iter().position(|c| c.key == Some(key))
    }

    fn controller_added(&mut self, c: Controller, input: CtrlInput, f: &Focus, time: u32) {
        if self.connected_key(c.key).is_some() {
            return self.controller_state(c.key, input, f, time);
        }
        // The lowest ordinal no connected device with the same ids has: a
        // device plugged in the same order gets the same GUID, a replugged
        // one its own back (D462).
        let taken: Vec<u16> = self
            .controllers
            .iter()
            .filter(|x| x.connected() && (x.vendor, x.product) == (c.vendor, c.product))
            .map(|x| x.ordinal)
            .collect();
        let ordinal = (0..=u16::MAX).find(|o| !taken.contains(o)).unwrap_or(u16::MAX);
        let guid = instance_guid(c.vendor, c.product, ordinal);
        let shape = match c.kind {
            Kind::Pad => Shape::PAD,
            _ => {
                if c.axes > MAX_AXES || c.hats > MAX_POVS || c.buttons > MAX_BUTTONS {
                    self.truncated = true;
                }
                Shape::joystick(c.axes, c.buttons, c.hats)
            }
        };
        self.connections += 1;
        let ctrl = Ctrl {
            guid,
            kind: c.kind,
            name: c.name,
            vendor: c.vendor,
            product: c.product,
            ordinal,
            slot: c.slot,
            key: Some(c.key),
            order: self.connections,
            shape,
            input,
            joy_id: 0,
        };
        match self.ctrl_by_guid(&guid) {
            // The same device back: its devices take it again.
            Some(i) => self.controllers[i] = ctrl,
            None => self.controllers.push(ctrl),
        }
    }

    /// A controller went: its acquired devices are lost (DIERR_INPUTLOST),
    /// Acquire answers DIERR_UNPLUGGED until it returns, and its buffers
    /// start empty when it does (D462).
    fn controller_removed(&mut self, key: u32) {
        let Some(i) = self.connected_key(key) else { return };
        self.controllers[i].joy_id = self.joystick_id(i);
        self.controllers[i].key = None;
        for d in self.devices_mut().filter(|d| d.ctrl == Some(i)) {
            if d.acq == Acq::Yes {
                d.acq = Acq::Lost;
            }
            d.buffer.clear();
            d.overflow = false;
        }
    }

    /// A controller's whole state after a pump: one sequence number for
    /// the pump, a record for each object that changed on each device
    /// that gets it (D463), whatever the focus for a background device.
    fn controller_state(&mut self, key: u32, input: CtrlInput, f: &Focus, time: u32) {
        let Some(i) = self.connected_key(key) else { return };
        if self.controllers[i].input == input {
            return;
        }
        self.controllers[i].input = input.clone();
        self.sequence = self.sequence.wrapping_add(1);
        let seq = self.sequence;
        for d in self.devices_mut() {
            if d.ctrl != Some(i) || !d.delivers(f) {
                continue;
            }
            let mut changed = false;
            for o in 0..d.objects.len() {
                let v = d.ctrl_value(o, &input);
                if v == d.value[o] {
                    continue;
                }
                let change = if d.objects[o].width() == 1 { Change::Button(v != 0) } else { Change::Abs(v) };
                changed |= d.apply(o, change, time, seq);
            }
            if changed {
                d.signal();
            }
        }
    }
}
