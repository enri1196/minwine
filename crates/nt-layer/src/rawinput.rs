//! Raw input (M9 Task 28, D431): the seat's devices, the process's
//! registrations, the records WM_INPUT carries and their lifetimes. Pure
//! state, like the queues: no guest memory, no clock, no window procedure.
//! Windows' rules are native runs r1 to r3 of `m9_mouse_probe`
//! (`docs/m9-evidence/task28-mouse-probe-r*-windows`, families `rawinfo`
//! and `rawsi`).

use guest_mem::to_bytes;
use nt_types::abi::{
    Plain, RawInputHeader, RawKeyboard, RawMouse, RidDeviceInfo, RidDeviceInfoKeyboard, RidDeviceInfoMouse,
};
use std::mem::size_of;

pub const WM_INPUT_DEVICE_CHANGE: u32 = 0xFE;
pub const WM_INPUT: u32 = 0xFF;
/// WM_INPUT's wParam: the input came while the process had the focus.
/// RIM_INPUTSINK (1) never occurs: nothing is delivered in the background.
pub const RIM_INPUT: u64 = 0;
/// WM_INPUT_DEVICE_CHANGE's wParam.
pub const GIDC_ARRIVAL: u64 = 1;
pub const GIDC_REMOVAL: u64 = 2;

pub const RIM_TYPEMOUSE: u32 = 0;
pub const RIM_TYPEKEYBOARD: u32 = 1;

/// RAWINPUTDEVICE.dwFlags.
pub const RIDEV_REMOVE: u32 = 0x1;
pub const RIDEV_EXCLUDE: u32 = 0x10;
pub const RIDEV_PAGEONLY: u32 = 0x20;
/// Not a bit of its own: the mode field `0x30` (EXCLUDE and PAGEONLY's
/// bits together).
pub const RIDEV_NOLEGACY: u32 = 0x30;
const MODE: u32 = 0x30;
pub const RIDEV_INPUTSINK: u32 = 0x100;
/// RIDEV_CAPTUREMOUSE on the mouse, RIDEV_NOHOTKEYS on the keyboard.
pub const RIDEV_CAPTUREMOUSE: u32 = 0x200;
pub const RIDEV_APPKEYS: u32 = 0x400;
pub const RIDEV_EXINPUTSINK: u32 = 0x1000;
pub const RIDEV_DEVNOTIFY: u32 = 0x2000;
const KNOWN: u32 =
    RIDEV_REMOVE | MODE | RIDEV_INPUTSINK | RIDEV_CAPTUREMOUSE | RIDEV_APPKEYS | RIDEV_EXINPUTSINK | RIDEV_DEVNOTIFY;

/// RAWMOUSE.usFlags: MOUSE_MOVE_ABSOLUTE | MOUSE_VIRTUAL_DESKTOP.
pub const MOUSE_ABSOLUTE_VIRTUAL: u16 = 0x3;
/// RAWMOUSE.usButtonFlags of the wheels.
pub const RI_MOUSE_WHEEL: u16 = 0x400;
pub const RI_MOUSE_HWHEEL: u16 = 0x800;
/// RAWKEYBOARD.Flags.
pub const RI_KEY_BREAK: u16 = 1;
pub const RI_KEY_E0: u16 = 2;
pub const RI_KEY_E1: u16 = 4;

/// The seat's devices: minwine's own handles, not HMONITORs (`0x1_0000 |
/// n`) and not pointers.
pub const MOUSE_DEVICE: u64 = 0x2_0001;
pub const KEYBOARD_DEVICE: u64 = 0x2_0002;

/// GetRawInputDeviceInfo's commands.
pub const RIDI_PREPARSEDDATA: u32 = 0x2000_0005;
pub const RIDI_DEVICENAME: u32 = 0x2000_0007;
pub const RIDI_DEVICEINFO: u32 = 0x2000_000B;
/// GetRawInputData's commands.
pub const RID_INPUT: u32 = 0x1000_0003;
pub const RID_HEADER: u32 = 0x1000_0005;

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_FLAGS: u32 = 1004;

/// A device kind minwine reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Keyboard,
}

impl Kind {
    pub fn handle(self) -> u64 {
        match self {
            Kind::Mouse => MOUSE_DEVICE,
            Kind::Keyboard => KEYBOARD_DEVICE,
        }
    }

    pub fn of_handle(h: u64) -> Option<Kind> {
        match h {
            MOUSE_DEVICE => Some(Kind::Mouse),
            KEYBOARD_DEVICE => Some(Kind::Keyboard),
            _ => None,
        }
    }

    /// RIM_TYPEMOUSE or RIM_TYPEKEYBOARD.
    pub fn rim(self) -> u32 {
        match self {
            Kind::Mouse => RIM_TYPEMOUSE,
            Kind::Keyboard => RIM_TYPEKEYBOARD,
        }
    }

    /// The generic desktop usage of the kind (page 1).
    fn usage(self) -> u16 {
        match self {
            Kind::Mouse => 2,
            Kind::Keyboard => 6,
        }
    }

    /// RIDI_DEVICENAME: an interface path under GUID_DEVINTERFACE_MOUSE
    /// or _KEYBOARD; no vendor or product id is invented (D431).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Mouse => r"\\?\minwine#mouse#seat0#{378de44c-56ef-11d1-bc8c-00a0c91405dd}",
            Kind::Keyboard => r"\\?\minwine#keyboard#seat0#{884b96c3-56ef-11d1-bc8c-00a0c91405dd}",
        }
    }

    /// RID_DEVICE_INFO: the mouse's dwId 256, 5 buttons, sample rate 0 and
    /// a horizontal wheel (D429); the keyboard's HID values of r1 (type 81,
    /// subtype 0, mode 1, 12 function keys, 3 indicators, 101 keys). The
    /// union's bytes past the mouse's arm are zero.
    pub fn info(self) -> RidDeviceInfo {
        let mut device = [0u8; 24];
        match self {
            Kind::Mouse => {
                RidDeviceInfoMouse { id: 256, number_of_buttons: 5, sample_rate: 0, has_horizontal_wheel: 1 }
                    .write_to(&mut device)
            }
            Kind::Keyboard => RidDeviceInfoKeyboard {
                ty: 81,
                sub_type: 0,
                keyboard_mode: 1,
                number_of_function_keys: 12,
                number_of_indicators: 3,
                number_of_keys_total: 101,
            }
            .write_to(&mut device),
        }
        RidDeviceInfo { size: size_of::<RidDeviceInfo>() as u32, ty: self.rim(), device }
    }
}

/// A raw record's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Data {
    /// RAWMOUSE: usFlags, usButtonFlags, usButtonData, lLastX, lLastY.
    Mouse { flags: u16, buttons: u16, data: u16, x: i32, y: i32 },
    /// RAWKEYBOARD: MakeCode, Flags, VKey, Message.
    Keyboard { make: u16, flags: u16, vk: u16, message: u32 },
}

/// A record WM_INPUT carries (RAWINPUT).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub device: u64,
    pub wparam: u64,
    pub data: Data,
    /// The event's extra information (an injected event's, D1208).
    pub extra: u32,
}

impl Record {
    /// dwSize: the header and RAWMOUSE (48) or RAWKEYBOARD (40) (r1
    /// `n48`, `n40`).
    pub fn size(&self) -> usize {
        size_of::<RawInputHeader>()
            + match self.data {
                Data::Mouse { .. } => size_of::<RawMouse>(),
                Data::Keyboard { .. } => size_of::<RawKeyboard>(),
            }
    }

    /// RAWINPUT in Windows' 64-bit layout: ulRawButtons and Reserved 0,
    /// ulExtraInformation and ExtraInformation the event's (r1
    /// `t-raw-move-rel`: e0x55).
    pub fn bytes(&self) -> Vec<u8> {
        let ty = match self.data {
            Data::Mouse { .. } => RIM_TYPEMOUSE,
            Data::Keyboard { .. } => RIM_TYPEKEYBOARD,
        };
        let header = RawInputHeader { ty, size: self.size() as u32, device: self.device, w_param: self.wparam };
        let mut b = to_bytes(&header);
        match self.data {
            Data::Mouse { flags, buttons, data, x, y } => b.extend(to_bytes(&RawMouse {
                flags,
                button_flags: buttons,
                button_data: data,
                last_x: x,
                last_y: y,
                extra_information: self.extra,
                ..Default::default()
            })),
            Data::Keyboard { make, flags, vk, message } => b.extend(to_bytes(&RawKeyboard {
                make_code: make,
                flags,
                vkey: vk,
                message,
                extra_information: self.extra,
                ..Default::default()
            })),
        }
        b
    }
}

/// The keyboard record of set-1 scan code `sc` (`keyboard::scan`'s form:
/// 0xE000 for an `e0` key, 0xE100 for Pause's `e1`), its virtual key and
/// its key message (D406's key path; r1 `t-raw-key-rctrl`).
pub fn key_data(sc: u16, down: bool, vk: u8, message: u32) -> Data {
    let mut flags = if down { 0 } else { RI_KEY_BREAK };
    match sc & 0xFF00 {
        0xE000 => flags |= RI_KEY_E0,
        0xE100 => flags |= RI_KEY_E1,
        _ => {}
    }
    Data::Keyboard { make: sc & 0xFF, flags, vk: u16::from(vk), message }
}

/// The button flags of button `button` (Windows' order) going down or up.
pub fn button_flags(button: u8, down: bool) -> u16 {
    1 << (2 * u16::from(button.min(4)) + u16::from(!down))
}

// ------------------------------------------------------------ records

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotState {
    /// Its WM_INPUT waits in the queue (or was only peeked).
    Queued,
    /// Its WM_INPUT was removed: it reads until the thread's next
    /// retrieval.
    Readable,
}

#[derive(Debug)]
struct Slot {
    generation: u16,
    owner: u32,
    state: SlotState,
    record: Option<Record>,
}

/// The most records alive at once.
const MAX_SLOTS: usize = 0xFFFF;
const GEN_MASK: u16 = 0x7FFF;

/// The records of every thread: generation-checked slots, each owned by
/// one thread (D431). A handle packs the slot and its generation, fits in
/// 31 bits and is never 0.
#[derive(Debug, Default)]
pub struct Records {
    slots: Vec<Slot>,
    free: Vec<usize>,
    /// Each thread's readable record.
    readable: std::collections::HashMap<u32, u64>,
}

fn handle(slot: usize, generation: u16) -> u64 {
    (u64::from(generation) << 16) | (slot as u64 + 1)
}

impl Records {
    fn slot_of(&self, h: u64) -> Option<usize> {
        if h == 0 || h >> 31 != 0 {
            return None;
        }
        let i = ((h & 0xFFFF) as usize).checked_sub(1)?;
        let s = self.slots.get(i)?;
        (s.record.is_some() && u64::from(s.generation) == h >> 16).then_some(i)
    }

    /// A new record of thread `owner`, queued: its handle, or `None` when
    /// every slot is taken.
    pub fn add(&mut self, owner: u32, record: Record) -> Option<u64> {
        let i = match self.free.pop() {
            Some(i) => i,
            None if self.slots.len() < MAX_SLOTS => {
                self.slots.push(Slot { generation: 1, owner, state: SlotState::Queued, record: None });
                self.slots.len() - 1
            }
            None => return None,
        };
        let s = &mut self.slots[i];
        s.owner = owner;
        s.state = SlotState::Queued;
        s.record = Some(record);
        Some(handle(i, s.generation))
    }

    fn release(&mut self, i: usize) {
        let s = &mut self.slots[i];
        s.record = None;
        s.generation = match (s.generation + 1) & GEN_MASK {
            0 => 1,
            g => g,
        };
        self.free.push(i);
    }

    /// GetRawInputData's record: thread `tid`'s, readable now.
    pub fn read(&self, tid: u32, h: u64) -> Option<Record> {
        let s = &self.slots[self.slot_of(h)?];
        (s.owner == tid && s.state == SlotState::Readable).then_some(s.record?)
    }

    /// A record still queued (its WM_INPUT not removed) of thread `tid`.
    pub fn queued(&self, tid: u32, h: u64) -> Option<Record> {
        let s = &self.slots[self.slot_of(h)?];
        (s.owner == tid && s.state == SlotState::Queued).then_some(s.record?)
    }

    /// The record's end: its WM_INPUT went without being retrieved, or
    /// GetRawInputBuffer took it.
    pub fn end(&mut self, h: u64) {
        if let Some(i) = self.slot_of(h) {
            if self.readable.get(&self.slots[i].owner) == Some(&h) {
                self.readable.remove(&self.slots[i].owner);
            }
            self.release(i);
        }
    }

    /// Thread `tid` retrieved a message: its readable record ends; a
    /// removed WM_INPUT's record (`input`) becomes readable (r1 `life-*`).
    pub fn retrieved(&mut self, tid: u32, input: Option<u64>) {
        if let Some(old) = self.readable.remove(&tid) {
            self.end(old);
        }
        if let Some(h) = input
            && let Some(i) = self.slot_of(h)
            && self.slots[i].owner == tid
        {
            self.slots[i].state = SlotState::Readable;
            self.readable.insert(tid, h);
        }
    }

    /// Thread `tid`'s queue ended: its records end.
    pub fn end_thread(&mut self, tid: u32) {
        self.readable.remove(&tid);
        let mine: Vec<usize> =
            (0..self.slots.len()).filter(|&i| self.slots[i].record.is_some() && self.slots[i].owner == tid).collect();
        for i in mine {
            self.release(i);
        }
    }

    /// Records alive (for tests and diagnostics).
    pub fn live(&self) -> usize {
        self.slots.iter().filter(|s| s.record.is_some()).count()
    }
}

// ------------------------------------------------------------ registrations

/// One RAWINPUTDEVICE as registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registration {
    pub page: u16,
    pub usage: u16,
    pub flags: u32,
    pub hwnd: u64,
    /// The target window's thread (0 without a window): the registration
    /// goes when that thread ends (r1 `reg-list-other-thread-gone`).
    pub tid: u32,
}

impl Registration {
    pub fn nolegacy(&self) -> bool {
        self.flags & MODE == RIDEV_NOLEGACY
    }

    pub fn devnotify(&self) -> bool {
        self.flags & RIDEV_DEVNOTIFY != 0
    }

    pub fn background(&self) -> bool {
        self.flags & (RIDEV_INPUTSINK | RIDEV_EXINPUTSINK) != 0
    }
}

/// RegisterRawInputDevices' entry: usage page, usage, flags, window.
pub type Entry = (u16, u16, u32, u64);

/// The process's raw input state (D431).
#[derive(Debug)]
pub struct RawInput {
    regs: Vec<Registration>,
    /// A keyboard is present (SDL's keyboard events; the mouse's presence
    /// is `Mouse::present`).
    pub keyboard: bool,
    /// The last motion came in SDL relative mode.
    pub relative: bool,
    /// Relative motion's fractions (fixed point), carried to the next
    /// record so the sum is exact.
    residual: (i32, i32),
    /// The raw wheel's fractions in thousandths of a WHEEL_DELTA unit:
    /// vertical, horizontal.
    wheel: [i64; 2],
}

impl Default for RawInput {
    fn default() -> Self {
        RawInput { regs: Vec::new(), keyboard: true, relative: false, residual: (0, 0), wheel: [0, 0] }
    }
}

/// Check one entry (r1 `reg-*`): the target window's thread when it names
/// one.
fn check(e: Entry, window_tid: &dyn Fn(u64) -> Option<u32>) -> Result<u32, u32> {
    let (page, usage, flags, hwnd) = e;
    if flags & !KNOWN != 0 {
        return Err(ERROR_INVALID_FLAGS);
    }
    let mode = flags & MODE;
    if page == 0 || (mode == RIDEV_PAGEONLY) != (usage == 0) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if flags & RIDEV_REMOVE != 0 {
        return if hwnd != 0 { Err(ERROR_INVALID_PARAMETER) } else { Ok(0) };
    }
    if (mode == RIDEV_EXCLUDE && hwnd != 0) || (flags & (RIDEV_INPUTSINK | RIDEV_EXINPUTSINK) != 0 && hwnd == 0) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let tid = if hwnd == 0 { 0 } else { window_tid(hwnd).ok_or(ERROR_INVALID_PARAMETER)? };
    let mouse = page == 1 && usage == Kind::Mouse.usage();
    let keyboard = page == 1 && usage == Kind::Keyboard.usage();
    // RIDEV_CAPTUREMOUSE needs RIDEV_NOLEGACY and a window; on the keyboard
    // the bit is RIDEV_NOHOTKEYS.
    if flags & RIDEV_CAPTUREMOUSE != 0 && !keyboard && !(mouse && mode == RIDEV_NOLEGACY && hwnd != 0) {
        return Err(ERROR_INVALID_FLAGS);
    }
    if flags & RIDEV_APPKEYS != 0 && !(keyboard && mode == RIDEV_NOLEGACY) {
        return Err(ERROR_INVALID_FLAGS);
    }
    Ok(tid)
}

impl RawInput {
    /// RegisterRawInputDevices: all or nothing (r1 `reg-two-one-bad`).
    /// `window_tid` answers a window's thread, `None` for no window. The
    /// registrations added, for their device notifications.
    pub fn register(
        &mut self,
        entries: &[Entry],
        window_tid: &dyn Fn(u64) -> Option<u32>,
    ) -> Result<Vec<Registration>, u32> {
        let tids = entries.iter().map(|&e| check(e, window_tid)).collect::<Result<Vec<_>, _>>()?;
        let mut added = Vec::new();
        for (&(page, usage, flags, hwnd), tid) in entries.iter().zip(tids) {
            self.regs.retain(|r| (r.page, r.usage) != (page, usage));
            if flags & RIDEV_REMOVE == 0 {
                let r = Registration { page, usage, flags, hwnd, tid };
                self.regs.push(r);
                added.push(r);
            }
        }
        Ok(added)
    }

    /// GetRegisteredRawInputDevices: by usage page and usage, without
    /// RIDEV_DEVNOTIFY (r1 `reg-list-many`: 1/4 registered with
    /// INPUTSINK | DEVNOTIFY lists 0x100).
    pub fn registered(&self) -> Vec<Entry> {
        let mut v: Vec<Entry> =
            self.regs.iter().map(|r| (r.page, r.usage, r.flags & !RIDEV_DEVNOTIFY, r.hwnd)).collect();
        v.sort_by_key(|e| (e.0, e.1));
        v
    }

    /// The registration that takes device `kind`'s input: its own usage
    /// (unless excluded), else a page-only one of page 1.
    pub fn for_kind(&self, kind: Kind) -> Option<Registration> {
        if let Some(r) = self.regs.iter().find(|r| r.page == 1 && r.usage == kind.usage()) {
            return (r.flags & MODE != RIDEV_EXCLUDE).then_some(*r);
        }
        self.regs.iter().find(|r| r.page == 1 && r.flags & MODE == RIDEV_PAGEONLY).copied()
    }

    /// A raw mouse (usage page 1, usage 2) is registered with
    /// RIDEV_NOLEGACY or RIDEV_CAPTUREMOUSE: relative mode's first case
    /// (D428, D432).
    pub fn captures_mouse(&self) -> bool {
        self.regs.iter().any(|r| {
            r.page == 1 && r.usage == Kind::Mouse.usage() && (r.nolegacy() || r.flags & RIDEV_CAPTUREMOUSE != 0)
        })
    }

    /// The kinds registration `r` notifies about.
    pub fn kinds_of(r: &Registration) -> Vec<Kind> {
        [Kind::Mouse, Kind::Keyboard]
            .into_iter()
            .filter(|k| r.page == 1 && (r.usage == k.usage() || r.flags & MODE == RIDEV_PAGEONLY))
            .collect()
    }

    /// Thread `tid` ended: the registrations of its windows go.
    pub fn end_thread(&mut self, tid: u32) {
        self.regs.retain(|r| r.tid != tid || r.tid == 0);
    }

    /// Relative motion of (`dx`, `dy`) fixed-point units with `one` per
    /// unit: whole units now, the fractions carried.
    pub fn relative_motion(&mut self, dx: i32, dy: i32, one: i32) -> (i32, i32) {
        let (rx, ry) = (self.residual.0 + dx, self.residual.1 + dy);
        self.residual = (rx % one, ry % one);
        (rx / one, ry / one)
    }

    /// A wheel turn of `milli` thousandths of a notch on one axis, in
    /// WHEEL_DELTA units, rounded to the nearest unit with the rest carried
    /// (D431: one record per SDL wheel event, never coalesced; a
    /// high-resolution step of 1/120 notch, which SDL gives as 8 or 9
    /// thousandths, is one unit). 0 only for a turn below half a unit.
    pub fn wheel_units(&mut self, horizontal: bool, milli: i32) -> i32 {
        let r = &mut self.wheel[usize::from(horizontal)];
        let total = *r + i64::from(milli) * 120;
        let units = (total + 500 * total.signum()) / 1000;
        *r = total - units * 1000;
        units.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i32
    }
}

/// The point (`x`, `y`) of a virtual screen (`left`, `top`, width `w`,
/// height `h`) normalized to 0..65535, as Windows gives an absolute device
/// (r1 `t-raw-abs`: f0x3, in range).
pub fn normalized(x: i32, y: i32, left: i32, top: i32, w: i32, h: i32) -> (i32, i32) {
    let n = |v: i32, o: i32, size: i32| -> i32 {
        let size = i64::from(size.max(1));
        ((i64::from(v - o) * 65536 + size / 2) / size).clamp(0, 65535) as i32
    };
    (n(x, left, w), n(y, top, h))
}

#[cfg(test)]
#[path = "rawinput_tests.rs"]
mod tests;
