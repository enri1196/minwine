//! DirectInput's devices (M9 Task 30, D461 to D463): the process's device
//! table, each device's data format, cooperative level, properties,
//! acquisition, immediate state and buffered records, the one sequence
//! counter, and the focus rules; the game controllers of D462 in
//! `controllers.rs`. Windows' rules are native runs r2 and r3
//! of `m9_dinput_probe`, digested in
//! `docs/m9-evidence/task30-dinput-probe-digest.md` (cited "digest N").
//!
//! Pure, like the raw-input state beside it in `Desktop`: no SDL, no clock.
//! The runtime feeds it the events that also make window messages and raw
//! input ([`DirectInput::feed`]), tells it the focus, and asks it what each
//! method of window-bridge operation 113 answers. Guest structures are
//! read and written through [`GuestMemory`]; a bad address is
//! [`Error::Fault`], never a host fault.
//!
//! A device is known by an id that packs its slot and the slot's
//! generation: a released device's id is stale and refused
//! ([`Error::BadId`]).

mod controllers;
mod objects;
mod props;

pub use controllers::*;
pub use objects::*;

use crate::sync::{Engine, SyncBackend, SyncObject};
use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, to_bytes};
use nt_types::abi::{
    DiDataFormat, DiDevCaps, DiDeviceInstanceA, DiDeviceInstanceW, DiDeviceObjectData, DiDeviceObjectInstanceA,
    DiDeviceObjectInstanceW, DiObjectDataFormat, Plain,
};
pub use nt_types::window::dinput::MAX_RECORDS;
use std::collections::VecDeque;
use std::mem::size_of;

// HRESULTs (digest 0).
pub const S_OK: u32 = 0;
/// S_FALSE, DI_NOEFFECT, DI_BUFFEROVERFLOW, DI_NOTATTACHED, DI_PROPNOEFFECT.
pub const S_FALSE: u32 = 1;
pub const E_NOTIMPL: u32 = 0x8000_4001;
/// DIERR_UNSUPPORTED.
pub const UNSUPPORTED: u32 = E_NOTIMPL;
pub const E_POINTER: u32 = 0x8000_4003;
pub const DEVICENOTREG: u32 = 0x8004_0154;
pub const NOTBUFFERED: u32 = 0x8004_0207;
pub const OBJECTNOTFOUND: u32 = 0x8007_0002;
/// DIERR_OTHERAPPHASPRIO, DIERR_READONLY and DIERR_HANDLEEXISTS.
pub const ACCESSDENIED: u32 = 0x8007_0005;
pub const E_HANDLE: u32 = 0x8007_0006;
pub const NOTACQUIRED: u32 = 0x8007_000C;
pub const E_OUTOFMEMORY: u32 = 0x8007_000E;
pub const NOTINITIALIZED: u32 = 0x8007_0015;
pub const INPUTLOST: u32 = 0x8007_001E;
pub const E_INVALIDARG: u32 = 0x8007_0057;
pub const ACQUIRED: u32 = 0x8007_00AA;

// EnumDevices' flags (DIEDFL_*).
pub const DIEDFL_ATTACHEDONLY: u32 = 0x1;
pub const DIEDFL_FORCEFEEDBACK: u32 = 0x100;
pub const DIEDFL_INCLUDEALIASES: u32 = 0x1_0000;
pub const DIEDFL_INCLUDEPHANTOMS: u32 = 0x2_0000;
pub const DIEDFL_INCLUDEHIDDEN: u32 = 0x4_0000;
const DIEDFL_VALID: u32 =
    DIEDFL_ATTACHEDONLY | DIEDFL_FORCEFEEDBACK | DIEDFL_INCLUDEALIASES | DIEDFL_INCLUDEPHANTOMS | DIEDFL_INCLUDEHIDDEN;
/// DIDEVTYPE_HID, the legacy filter's HID bit.
pub const DIDEVTYPE_HID: u32 = 0x1_0000;

// SetCooperativeLevel's flags (DISCL_*).
pub const DISCL_EXCLUSIVE: u32 = 0x1;
pub const DISCL_NONEXCLUSIVE: u32 = 0x2;
pub const DISCL_FOREGROUND: u32 = 0x4;
pub const DISCL_BACKGROUND: u32 = 0x8;
pub const DISCL_NOWINKEY: u32 = 0x10;

// SetDataFormat (DIDATAFORMAT, DIOBJECTDATAFORMAT on x64).
pub const DIDF_ABSAXIS: u32 = 1;
pub const DIDF_RELAXIS: u32 = 2;
/// The most format objects and data bytes minwine takes (its own bounds;
/// the standard formats use 256 objects and 272 bytes): beyond them,
/// E_INVALIDARG.
pub const MAX_FORMAT_OBJECTS: u32 = 0x1_0000;
pub const MAX_DATA_SIZE: u32 = 0x10_0000;

// GetDeviceData.
pub const DIGDD_PEEK: u32 = 1;

// GetCapabilities.
pub const DIDC_ATTACHED: u32 = 0x1;
pub const DIDC_EMULATED: u32 = 0x4;

// The DIPH_* ways of naming an object.
pub const DIPH_DEVICE: u32 = 0;
pub const DIPH_BYOFFSET: u32 = 1;
pub const DIPH_BYID: u32 = 2;
pub const DIPH_BYUSAGE: u32 = 3;

/// The most devices alive at once (minwine's bound): beyond it CreateDevice
/// answers E_OUTOFMEMORY.
pub const MAX_DEVICES: usize = 4096;

/// Why an answer could not be given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Guest memory could not be read or written.
    Fault,
    /// No device has this id (never one, or released).
    BadId,
}

/// The answer: the HRESULT in the low 32 bits, a count or an id in the
/// high 32 bits.
pub type Answer = Result<u64, Error>;

fn hr(code: u32) -> Answer {
    Ok(u64::from(code))
}

fn with(code: u32, high: u32) -> Answer {
    Ok(u64::from(code) | (u64::from(high) << 32))
}

fn read(mem: &dyn GuestMemory, at: u64, n: usize) -> Result<Vec<u8>, Error> {
    mem.read_vec(at, n).map_err(|_| Error::Fault)
}

fn write(mem: &dyn GuestMemory, at: u64, b: &[u8]) -> Result<(), Error> {
    mem.write(at, b).map_err(|_| Error::Fault)
}

fn read_pod<T: Plain>(mem: &dyn GuestMemory, at: u64) -> Result<T, Error> {
    mem.read_pod(GuestPtr::new(at)).map_err(|_| Error::Fault)
}

fn read_guid(mem: &dyn GuestMemory, at: u64) -> Result<Guid, Error> {
    read_pod(mem, at)
}

/// The size of structure `T`, as its `dwSize` holds it.
const fn dw_size<T>() -> u32 {
    size_of::<T>() as u32
}

/// What the process's windows say when the runtime asks (the model knows
/// no windows).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Focus {
    /// The foreground window, 0 for none of the process's.
    pub foreground: u64,
    /// The process holds the compositor's keyboard focus.
    pub keyboard: bool,
    /// The pointer is over one of the process's surfaces.
    pub pointer: bool,
}

/// SetCooperativeLevel's window, as the runtime classified it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoopWindow {
    Null,
    /// A live top-level window of the process (any thread), or the
    /// desktop window.
    Valid(u64),
    /// A child or a destroyed window, or no window at all.
    Invalid,
}

/// SetEventNotification's handle, as the runtime resolved it.
#[derive(Clone, Debug)]
pub enum NotifyArg {
    Clear,
    Event(Notify),
    Invalid,
}

/// The event a device sets: a reference to the object, not the handle
/// (D463), and the engine it belongs to.
#[derive(Clone, Debug)]
pub struct Notify {
    pub engine: Engine,
    pub event: SyncObject,
}

/// One event the runtime feeds (D463): its kind's input, decoded once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// A key with a scan code: its DIK code (the set-1 code, 0x80 for an
    /// `E0` key, Pause 0xC5).
    Key { dik: u8, down: bool },
    /// A mouse button in Windows' order (left, right, middle, X1, X2).
    Button { index: u8, down: bool },
    /// Pointer motion: SDL relative mode's deltas when the pointer is
    /// locked, and the pointer's place (physical pixels) after it.
    Motion { relative: Option<(i32, i32)>, at: (i32, i32) },
    /// The vertical wheel, in WHEEL_DELTA units (120 a notch).
    Wheel(i32),
    /// Any other keyboard or mouse event (a horizontal wheel): it takes a
    /// sequence number and nothing else.
    Other,
}

/// What a successful Acquire asks the runtime to log once (D463).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcquireNote {
    /// A non-exclusive mouse: its motion is the compositor's accelerated
    /// pointer deltas (`directinput-mouse-motion accelerated`).
    pub accelerated_motion: bool,
    /// A background keyboard or mouse: input only while the process has
    /// the focus or the pointer (`directinput-background absent`).
    pub background: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Acq {
    No,
    Yes,
    /// Lost to a focus change or the window's destruction (D463): reads
    /// answer DIERR_INPUTLOST until the next Acquire.
    Lost,
}

/// A buffered record (DIDEVICEOBJECTDATA).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    /// The object's data-format offset.
    pub ofs: u32,
    pub data: u32,
    pub time: u32,
    pub sequence: u32,
    pub app_data: u64,
}

impl Record {
    /// The DIDEVICEOBJECTDATA, or its DirectX 3 form's first `size` bytes.
    fn bytes(&self, size: u32) -> Vec<u8> {
        let mut b = to_bytes(&DiDeviceObjectData {
            ofs: self.ofs,
            data: self.data,
            time_stamp: self.time,
            sequence: self.sequence,
            app_data: self.app_data,
        });
        b.truncate(size as usize);
        b
    }
}

/// An object's own properties (D463: kept for every kind; the keyboard and
/// the mouse use only APPDATA).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectProps {
    pub app_data: u64,
    pub range: (i32, i32),
    pub dead_zone: u32,
    pub saturation: u32,
}

impl Default for ObjectProps {
    fn default() -> Self {
        ObjectProps { app_data: u64::MAX, range: (0, 65535), dead_zone: 0, saturation: 10000 }
    }
}

/// The device's own properties.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DeviceProps {
    buffer_size: u32,
    /// DIPROP_AXISMODE: `Some(true)` relative, `Some(false)` absolute;
    /// `None` until a format or the property sets it (reads 0, data is
    /// relative).
    axis_mode: Option<bool>,
    ff_gain: u32,
    dead_zone: u32,
    saturation: u32,
    calibration_mode: u32,
}

impl Default for DeviceProps {
    fn default() -> Self {
        DeviceProps {
            buffer_size: 0,
            axis_mode: None,
            ff_gain: 10000,
            dead_zone: 0,
            saturation: 10000,
            calibration_mode: 0,
        }
    }
}

/// A format object: its offset and dwType, and the device object it took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FormatObject {
    ofs: u32,
    ty: u32,
    object: Option<usize>,
}

/// The data format, as matched to the device's objects (D461).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Format {
    size: u32,
    objects: Vec<FormatObject>,
    /// Each device object's format offset, `None` if the format leaves it out.
    offset_of: Vec<Option<u32>>,
}

impl Format {
    /// DIPH_BYOFFSET: the device object the format puts at `ofs`.
    fn object_at(&self, ofs: u32) -> Option<usize> {
        self.objects.iter().find(|f| f.ofs == ofs && f.object.is_some()).and_then(|f| f.object)
    }
}

#[derive(Debug)]
struct Device {
    kind: Kind,
    legacy: bool,
    instance: Instance,
    /// A game controller's index in [`DirectInput`]'s list (D462).
    ctrl: Option<usize>,
    objects: Vec<Object>,
    props: Vec<ObjectProps>,
    dev: DeviceProps,
    format: Option<Format>,
    coop_flags: u32,
    coop_window: u64,
    acq: Acq,
    buffer: VecDeque<Record>,
    overflow: bool,
    notify: Option<Notify>,
    /// Each object's value: a button 1 or 0, an axis's running sum.
    value: Vec<i32>,
    /// Each axis's motion since the last GetDeviceState.
    pending: Vec<i32>,
}

impl Device {
    fn new(instance: Instance, legacy: bool, ctrl: Option<usize>) -> Device {
        let objects = instance.objects(legacy);
        let n = objects.len();
        Device {
            kind: instance.kind,
            legacy,
            instance,
            ctrl,
            objects,
            props: vec![ObjectProps::default(); n],
            dev: DeviceProps::default(),
            format: None,
            coop_flags: DISCL_BACKGROUND | DISCL_NONEXCLUSIVE,
            coop_window: 0,
            acq: Acq::No,
            buffer: VecDeque::new(),
            overflow: false,
            notify: None,
            value: vec![0; n],
            pending: vec![0; n],
        }
    }

    fn acquired(&self) -> bool {
        self.acq == Acq::Yes
    }

    fn foreground(&self) -> bool {
        self.coop_flags & DISCL_FOREGROUND != 0
    }

    fn exclusive(&self) -> bool {
        self.coop_flags & DISCL_EXCLUSIVE != 0
    }

    /// Axis data is relative (the mouse's natural mode until a format or
    /// DIPROP_AXISMODE says absolute); a game controller's is always
    /// absolute (D462).
    fn relative(&self) -> bool {
        self.dev.axis_mode != Some(false) && !self.kind.is_controller()
    }

    /// Does an event reach this acquired device now (D463)? A background
    /// game controller gets input whatever the focus (D452 item 5).
    fn delivers(&self, f: &Focus) -> bool {
        if !self.acquired() {
            return false;
        }
        if self.foreground() {
            f.foreground != 0 && self.coop_window == f.foreground
        } else {
            self.kind.is_controller() || f.keyboard || f.pointer
        }
    }

    /// The object of a DIK code.
    fn key_object(&self, dik: u8) -> Option<usize> {
        self.objects.iter().position(|o| o.ofs == u32::from(dik) && o.guid == GUID_KEY)
    }

    /// Object `obj` changed by `change` at `time` with number `sequence`:
    /// its state and its record, when the format has it. True when the
    /// device changed.
    fn apply(&mut self, obj: usize, change: Change, time: u32, sequence: u32) -> bool {
        let Some(ofs) = self.format.as_ref().and_then(|f| f.offset_of[obj]) else { return false };
        let data = match change {
            Change::Button(down) => {
                self.value[obj] = i32::from(down);
                if down { 0x80 } else { 0 }
            }
            Change::Axis(d) => {
                self.value[obj] = self.value[obj].wrapping_add(d);
                self.pending[obj] = self.pending[obj].wrapping_add(d);
                if self.relative() { d as u32 } else { self.value[obj] as u32 }
            }
            Change::Abs(v) => {
                self.value[obj] = v;
                v as u32
            }
        };
        if self.dev.buffer_size > 0 {
            let cap = (self.dev.buffer_size - 1).min(MAX_RECORDS) as usize;
            let r = Record { ofs, data, time, sequence, app_data: self.props[obj].app_data };
            if cap == 0 {
                self.overflow = true;
            } else {
                if self.buffer.len() >= cap {
                    self.buffer.pop_front();
                    self.overflow = true;
                }
                self.buffer.push_back(r);
            }
        }
        true
    }

    fn signal(&self) {
        if let Some(n) = &self.notify {
            let _ = n.engine.set_event(&n.event);
        }
    }

    /// GetDeviceState's bytes in the format's layout.
    fn render(&self, f: &Format) -> Vec<u8> {
        let mut b = vec![0u8; f.size as usize];
        for fo in &f.objects {
            let at = fo.ofs as usize;
            match fo.object {
                Some(o) if self.objects[o].width() == 1 => b[at] = if self.value[o] != 0 { 0x80 } else { 0 },
                Some(o) => {
                    let v = if self.objects[o].is_axis() && self.relative() { self.pending[o] } else { self.value[o] };
                    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
                }
                // A POV the device lacks reads centred (digest 10).
                None if fo.ty & DIDFT_POV != 0 && fo.ty & DIDFT_AXIS == 0 => {
                    b[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
                }
                None => {}
            }
        }
        b
    }
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Button(bool),
    Axis(i32),
    /// A game controller's axis or POV took this value.
    Abs(i32),
}

#[derive(Debug, Default)]
struct Slot {
    generation: u16,
    device: Option<Box<Device>>,
}

/// The process's DirectInput devices.
#[derive(Debug, Default)]
pub struct DirectInput {
    slots: Vec<Slot>,
    live: usize,
    /// The last sequence number given (D463: one counter for the process).
    sequence: u32,
    /// The keys down now, by DIK code: a press of a key already down is an
    /// auto-repeat, which DirectInput does not report.
    keys: [u64; 4],
    /// The mouse buttons down now.
    buttons: u8,
    /// The pointer's last place, for a non-exclusive mouse's motion.
    last_at: Option<(i32, i32)>,
    /// Where the cursor was before an exclusive mouse took it (D463); the
    /// runtime puts it back when the exclusive mouse ends.
    pub saved_cursor: Option<(i32, i32)>,
    /// Every game controller the process has seen (D462), connected or
    /// gone, in first-connection order; never shrinks.
    controllers: Vec<Ctrl>,
    /// Connections so far: the joysticks' order.
    connections: u64,
    /// A joystick with more objects than DIJOYSTATE2 holds connected.
    truncated: bool,
}

const ID_SLOT_MASK: u32 = 0xFFFF;

impl DirectInput {
    fn index(id: u64) -> Option<(usize, u16)> {
        let id = u32::try_from(id).ok()?;
        let slot = (id & ID_SLOT_MASK) as usize;
        let generation = (id >> 16) as u16;
        (slot != 0 && generation != 0).then(|| (slot - 1, generation))
    }

    fn dev(&self, id: u64) -> Result<&Device, Error> {
        let (i, g) = Self::index(id).ok_or(Error::BadId)?;
        match self.slots.get(i) {
            Some(Slot { generation, device: Some(d) }) if *generation == g => Ok(d),
            _ => Err(Error::BadId),
        }
    }

    fn dev_mut(&mut self, id: u64) -> Result<&mut Device, Error> {
        let (i, g) = Self::index(id).ok_or(Error::BadId)?;
        match self.slots.get_mut(i) {
            Some(Slot { generation, device: Some(d) }) if *generation == g => Ok(d),
            _ => Err(Error::BadId),
        }
    }

    fn devices_mut(&mut self) -> impl Iterator<Item = &mut Device> {
        self.slots.iter_mut().filter_map(|s| s.device.as_deref_mut())
    }

    fn devices(&self) -> impl Iterator<Item = &Device> {
        self.slots.iter().filter_map(|s| s.device.as_deref())
    }

    /// The number of devices alive.
    pub fn live(&self) -> usize {
        self.live
    }

    // ------------------------------------------------------------ the list

    /// EnumDevices' list (digest 4): `ty` the class or type filter,
    /// `flags` DIEDFL_*; the devices from `first` written to `out`, at most
    /// `capacity`; the high half the number listed.
    #[allow(clippy::too_many_arguments)]
    pub fn enumerate(
        &self,
        mem: &dyn GuestMemory,
        ty: u32,
        flags: u32,
        legacy: bool,
        wide: bool,
        out: u64,
        first: u32,
        capacity: u32,
    ) -> Answer {
        if flags & !DIEDFL_VALID != 0 {
            return hr(E_INVALIDARG);
        }
        let Some(filter) = filter(ty, legacy) else { return hr(E_INVALIDARG) };
        // The mouse and the keyboard, then the connected game controllers
        // (D461, D462); a gone controller is left out, with or without
        // DIEDFL_ATTACHEDONLY.
        let mut all: Vec<Instance> = SYSTEM.to_vec();
        all.extend(self.controller_instances());
        let list: Vec<&Instance> = all
            .iter()
            .filter(|i| !i.alias || flags & DIEDFL_INCLUDEALIASES != 0)
            // No device has force feedback (D459 item 4).
            .filter(|_| flags & DIEDFL_FORCEFEEDBACK == 0)
            .filter(|i| filter(i.kind))
            .collect();
        let size = if wide { dw_size::<DiDeviceInstanceW>() } else { dw_size::<DiDeviceInstanceA>() };
        let take: Vec<u8> = list
            .iter()
            .skip(first as usize)
            .take(capacity as usize)
            .flat_map(|i| instance_bytes(i, legacy, wide, size))
            .collect();
        if !take.is_empty() {
            debug_assert_eq!(take.len() % size as usize, 0);
            write(mem, out, &take)?;
        }
        with(S_OK, list.len() as u32)
    }

    /// GetDeviceStatus (digest 4, D462): a game controller is S_OK while
    /// connected, DI_NOTATTACHED once gone.
    pub fn status(&self, mem: &dyn GuestMemory, at: u64) -> Answer {
        if at == 0 {
            return hr(E_POINTER);
        }
        let g = read_guid(mem, at)?;
        match system_instance(&g) {
            Some(i) if i.alias => hr(S_FALSE),
            Some(_) => hr(S_OK),
            None => match self.ctrl_by_guid(&g) {
                Some(i) if self.controllers[i].connected() => hr(S_OK),
                Some(_) => hr(S_FALSE),
                None => hr(DEVICENOTREG),
            },
        }
    }

    /// FindDevice (digest 4, D462): no HID path names the keyboard or the
    /// mouse; a connected game controller's path, with the HID class or
    /// interface GUID, gives its instance GUID at `out`.
    pub fn find(&self, mem: &dyn GuestMemory, class: u64, name: u64, out: u64) -> Answer {
        if class == 0 || out == 0 {
            return hr(E_POINTER);
        }
        if name == 0 {
            return hr(E_INVALIDARG);
        }
        match self.find_path(mem, &read_guid(mem, class)?, name)? {
            Some(g) => {
                mem.write_pod(GuestPtr::new(out), &g).map_err(|_| Error::Fault)?;
                hr(S_OK)
            }
            None => hr(DEVICENOTREG),
        }
    }

    // ------------------------------------------------------------ devices

    /// CreateDevice (`id` 0) or a device's Initialize (D460, D461): the
    /// high half is the device's id.
    pub fn create(&mut self, mem: &dyn GuestMemory, at: u64, legacy: bool, id: u64) -> Answer {
        if id != 0 {
            self.dev(id)?;
        }
        if at == 0 {
            return hr(E_POINTER);
        }
        let g = read_guid(mem, at)?;
        // The two system devices, or a connected game controller (D462).
        let (instance, ctrl) = match system_instance(&g) {
            Some(i) => (i, None),
            None => match self.connected_instance(&g) {
                Some((i, c)) => (i, Some(c)),
                None => return hr(DEVICENOTREG),
            },
        };
        if id != 0 {
            let d = self.dev_mut(id)?;
            // Another device: it becomes that one, with nothing set (D460,
            // minwine's rule); the same one stays as it is.
            if d.instance.instance != instance.instance || d.legacy != legacy {
                *d = Device::new(instance, legacy, ctrl);
            }
            return with(S_OK, id as u32);
        }
        if self.live >= MAX_DEVICES {
            return hr(E_OUTOFMEMORY);
        }
        let i = match self.slots.iter().position(|s| s.device.is_none()) {
            Some(i) => i,
            None => {
                self.slots.push(Slot { generation: 0, device: None });
                self.slots.len() - 1
            }
        };
        let s = &mut self.slots[i];
        s.generation = match s.generation.wrapping_add(1) & 0x7FFF {
            0 => 1,
            g => g,
        };
        s.device = Some(Box::new(Device::new(instance, legacy, ctrl)));
        self.live += 1;
        with(S_OK, (u32::from(s.generation) << 16) | (i as u32 + 1))
    }

    /// The device's last Release: unacquired and freed.
    pub fn close(&mut self, id: u64) -> Answer {
        self.dev(id)?;
        let (i, _) = Self::index(id).expect("checked");
        self.slots[i].device = None;
        self.live -= 1;
        hr(S_OK)
    }

    /// GetDeviceInfo: the current and DirectX 3 sizes of the character
    /// set (digest 5).
    pub fn info(&self, mem: &dyn GuestMemory, id: u64, wide: bool, size: u32, out: u64) -> Answer {
        let d = self.dev(id)?;
        let ok = if wide {
            [dw_size::<DiDeviceInstanceW>(), DiDeviceInstanceW::DX3_SIZE as u32]
        } else {
            [dw_size::<DiDeviceInstanceA>(), DiDeviceInstanceA::DX3_SIZE as u32]
        };
        if !ok.contains(&size) {
            return hr(E_INVALIDARG);
        }
        write(mem, out, &instance_bytes(&d.instance, d.legacy, wide, size))?;
        hr(S_OK)
    }

    /// GetCapabilities: dwSize 24 or 44, exactly that many bytes (digest 5).
    /// A game controller is only DIDC_ATTACHED, and not that once gone
    /// (D462).
    pub fn caps(&self, mem: &dyn GuestMemory, id: u64, size: u32, out: u64) -> Answer {
        let d = self.dev(id)?;
        if size != DiDevCaps::DX3_SIZE as u32 && size != dw_size::<DiDevCaps>() {
            return hr(E_INVALIDARG);
        }
        let (axes, buttons, povs) = d.instance.counts();
        let flags = match d.ctrl {
            Some(i) if self.controllers[i].connected() => DIDC_ATTACHED,
            Some(_) => 0,
            None => DIDC_ATTACHED | DIDC_EMULATED,
        };
        let caps =
            DiDevCaps { size, flags, dev_type: d.kind.dev_type(d.legacy), axes, buttons, povs, ..Default::default() };
        let mut b = to_bytes(&caps);
        b.truncate(size as usize);
        write(mem, out, &b)?;
        hr(S_OK)
    }

    /// EnumObjects' list (digest 5): every object the filter takes, with
    /// its native offset whatever the format; as [`Self::enumerate`].
    #[allow(clippy::too_many_arguments)]
    pub fn objects(
        &self,
        mem: &dyn GuestMemory,
        id: u64,
        filter: u32,
        wide: bool,
        out: u64,
        first: u32,
        capacity: u32,
    ) -> Answer {
        let d = self.dev(id)?;
        if filter & (0x20 | 0x4000_0000) != 0 {
            return hr(E_INVALIDARG);
        }
        let list: Vec<&Object> = d.objects.iter().filter(|o| object_filter(filter, o)).collect();
        let size = if wide { dw_size::<DiDeviceObjectInstanceW>() } else { dw_size::<DiDeviceObjectInstanceA>() };
        let b: Vec<u8> = list
            .iter()
            .skip(first as usize)
            .take(capacity as usize)
            .flat_map(|o| object_bytes(o, wide, size))
            .collect();
        if !b.is_empty() {
            write(mem, out, &b)?;
        }
        with(S_OK, list.len() as u32)
    }

    /// The object `obj` names with `how` (D461): by format offset, by
    /// dwType, or by usage (`DIMAKEUSAGEDWORD`, the usage in the low word
    /// and the page in the high one: a game controller's first object with
    /// them, D462; none on the keyboard and the mouse).
    fn resolve(d: &Device, obj: u32, how: u32) -> Result<usize, u32> {
        match how {
            DIPH_BYOFFSET => d.format.as_ref().and_then(|f| f.object_at(obj)).ok_or(OBJECTNOTFOUND),
            DIPH_BYID => d.objects.iter().position(|o| o.ty == obj).ok_or(OBJECTNOTFOUND),
            DIPH_BYUSAGE if d.kind.is_controller() => {
                let (usage, page) = (obj as u16, (obj >> 16) as u16);
                d.objects.iter().position(|o| o.usage_page == page && o.usage == usage).ok_or(OBJECTNOTFOUND)
            }
            DIPH_BYUSAGE => Err(UNSUPPORTED),
            _ => Err(E_INVALIDARG),
        }
    }

    /// GetObjectInfo (digest 5, 13.1).
    #[allow(clippy::too_many_arguments)]
    pub fn object_info(
        &self,
        mem: &dyn GuestMemory,
        id: u64,
        obj: u32,
        how: u32,
        wide: bool,
        size: u32,
        out: u64,
    ) -> Answer {
        let d = self.dev(id)?;
        let ok = if wide {
            [dw_size::<DiDeviceObjectInstanceW>(), DiDeviceObjectInstanceW::DX3_SIZE as u32]
        } else {
            [dw_size::<DiDeviceObjectInstanceA>(), DiDeviceObjectInstanceA::DX3_SIZE as u32]
        };
        if !ok.contains(&size) {
            return hr(E_INVALIDARG);
        }
        let o = match Self::resolve(d, obj, how) {
            Ok(o) => o,
            Err(code) => return hr(code),
        };
        write(mem, out, &object_bytes(&d.objects[o], wide, size))?;
        hr(S_OK)
    }

    // ------------------------------------------------------------ format and level

    /// SetDataFormat (digest 6, D461).
    pub fn set_format(&mut self, mem: &dyn GuestMemory, id: u64, at: u64) -> Answer {
        let d = self.dev(id)?;
        if d.acquired() {
            return hr(ACQUIRED);
        }
        if at == 0 {
            return hr(E_POINTER);
        }
        let h: DiDataFormat = read_pod(mem, at)?;
        let (flags, data_size, count, array) = (h.flags, h.data_size, h.num_objs, h.objects);
        if count > 0 && array == 0 {
            return hr(E_POINTER);
        }
        if h.size != dw_size::<DiDataFormat>()
            || h.obj_size != dw_size::<DiObjectDataFormat>()
            || data_size % 4 != 0
            || !matches!(flags, 0 | DIDF_ABSAXIS | DIDF_RELAXIS)
            || count > MAX_FORMAT_OBJECTS
            || data_size > MAX_DATA_SIZE
        {
            return hr(E_INVALIDARG);
        }
        // The object array in one read, then each object's GUID.
        let raw =
            if count > 0 { read(mem, array, (count * dw_size::<DiObjectDataFormat>()) as usize)? } else { Vec::new() };
        let mut wanted = Vec::with_capacity(count as usize);
        for e in raw.as_chunks::<{ size_of::<DiObjectDataFormat>() }>().0 {
            let o = DiObjectDataFormat::read_from(e).expect("a whole DIOBJECTDATAFORMAT");
            let g = match o.guid {
                0 => None,
                p => Some(read_guid(mem, p)?),
            };
            wanted.push((g, o.ofs, o.ty, o.flags));
        }
        let Some(format) = match_format(&d.objects, data_size, &wanted) else { return hr(E_INVALIDARG) };
        let d = self.dev_mut(id)?;
        d.format = Some(format);
        match flags {
            DIDF_RELAXIS => d.dev.axis_mode = Some(true),
            DIDF_ABSAXIS => d.dev.axis_mode = Some(false),
            _ => {}
        }
        hr(S_OK)
    }

    /// SetCooperativeLevel (digest 7, D461).
    pub fn set_coop(&mut self, id: u64, window: CoopWindow, flags: u32) -> Answer {
        let d = self.dev_mut(id)?;
        if d.acquired() {
            return hr(ACQUIRED);
        }
        let fg = flags & DISCL_FOREGROUND != 0;
        let bg = flags & DISCL_BACKGROUND != 0;
        let ex = flags & DISCL_EXCLUSIVE != 0;
        let ne = flags & DISCL_NONEXCLUSIVE != 0;
        if fg == bg || ex == ne || flags & !0x1F != 0 {
            return hr(E_INVALIDARG);
        }
        let hwnd = match window {
            CoopWindow::Null if bg && ne => 0,
            CoopWindow::Valid(h) => h,
            CoopWindow::Null | CoopWindow::Invalid => return hr(E_HANDLE),
        };
        // The keyboard and the mouse refuse background exclusive, and the
        // keyboard background with NOWINKEY (digest 7); a game controller
        // takes background exclusive (D462).
        if bg && ((ex && !d.kind.is_controller()) || (d.kind == Kind::Keyboard && flags & DISCL_NOWINKEY != 0)) {
            return hr(UNSUPPORTED);
        }
        d.coop_flags = flags;
        d.coop_window = hwnd;
        hr(S_OK)
    }

    // ------------------------------------------------------------ acquisition

    /// Foreground devices whose window is no longer the foreground window,
    /// or is gone, are lost (D463). `alive` says whether a window exists.
    /// True when a device was lost.
    pub fn sync_focus(&mut self, f: &Focus, alive: &dyn Fn(u64) -> bool) -> bool {
        let mut lost = false;
        for d in self.devices_mut() {
            if d.acquired() && d.foreground() && (d.coop_window != f.foreground || !alive(d.coop_window)) {
                d.acq = Acq::Lost;
                lost = true;
            }
        }
        lost
    }

    /// Acquire (digest 9, 13.5, D463; a game controller that is gone is
    /// DIERR_UNPLUGGED, D462).
    pub fn acquire(&mut self, id: u64, f: &Focus) -> Result<(u32, AcquireNote), Error> {
        let (keys, buttons) = (self.keys, self.buttons);
        let ctrl = self.dev(id)?.ctrl.map(|i| (self.controllers[i].connected(), self.controllers[i].input.clone()));
        let d = self.dev_mut(id)?;
        if d.format.is_none() {
            return Ok((E_INVALIDARG, AcquireNote::default()));
        }
        if d.acquired() {
            return Ok((S_FALSE, AcquireNote::default()));
        }
        if let Some((false, _)) = ctrl {
            d.acq = Acq::No;
            return Ok((UNPLUGGED, AcquireNote::default()));
        }
        if d.foreground() && (f.foreground == 0 || d.coop_window != f.foreground) {
            // A lost device that fails to come back is just unacquired.
            d.acq = Acq::No;
            return Ok((ACCESSDENIED, AcquireNote::default()));
        }
        d.acq = Acq::Yes;
        // The keys and buttons held now; axes start from no motion; a game
        // controller's objects read its state now.
        for i in 0..d.objects.len() {
            d.pending[i] = 0;
            let o = &d.objects[i];
            match (&ctrl, d.kind) {
                (Some((_, input)), _) => d.value[i] = d.ctrl_value(i, input),
                (None, Kind::Keyboard) if o.width() == 1 => {
                    d.value[i] = i32::from(keys[(o.ofs / 64) as usize] >> (o.ofs % 64) & 1 != 0)
                }
                (None, Kind::Mouse) if o.width() == 1 => {
                    d.value[i] = i32::from(o.ofs >= 12 && buttons >> (o.ofs - 12) & 1 != 0)
                }
                _ => {}
            }
        }
        let note = AcquireNote {
            accelerated_motion: d.kind == Kind::Mouse && !d.exclusive(),
            background: !d.foreground() && !d.kind.is_controller(),
        };
        Ok((S_OK, note))
    }

    /// Unacquire: S_FALSE when not acquired, a lost device included.
    pub fn unacquire(&mut self, id: u64) -> Answer {
        let d = self.dev_mut(id)?;
        let was = d.acquired();
        d.acq = Acq::No;
        hr(if was { S_OK } else { S_FALSE })
    }

    /// Poll: no device is a polled one (a game controller's state refreshes
    /// at every pump, D462).
    pub fn poll(&self, id: u64) -> Answer {
        hr(match self.dev(id)?.acq {
            Acq::Yes => S_FALSE,
            Acq::Lost => INPUTLOST,
            Acq::No => NOTACQUIRED,
        })
    }

    /// SendDeviceData's answer (digest 13.6): no output reports exist.
    pub fn send(&self, id: u64) -> Answer {
        hr(match self.dev(id)?.acq {
            Acq::Yes => E_NOTIMPL,
            Acq::Lost => INPUTLOST,
            Acq::No => NOTACQUIRED,
        })
    }

    /// Every device unacquired: the process ends (D463).
    pub fn end(&mut self) {
        for d in self.devices_mut() {
            d.acq = Acq::No;
        }
    }

    // ------------------------------------------------------------ data

    /// GetDeviceState (digest 6, 9, 13.5).
    pub fn state(&mut self, mem: &dyn GuestMemory, id: u64, size: u32, out: u64) -> Answer {
        let d = self.dev_mut(id)?;
        match d.acq {
            Acq::Lost => return hr(INPUTLOST),
            Acq::No => return hr(NOTACQUIRED),
            Acq::Yes => {}
        }
        let f = d.format.as_ref().expect("an acquired device has a format");
        if size != f.size {
            return hr(E_INVALIDARG);
        }
        let b = d.render(f);
        write(mem, out, &b)?;
        if d.relative() {
            d.pending.iter_mut().for_each(|p| *p = 0);
        }
        hr(S_OK)
    }

    /// GetDeviceData (digest 9, 13.3, 13.6, 13.7): `count` the caller's
    /// `*pdwInOut`, `out` 0 for a NULL buffer; the high half is the count
    /// to store back.
    pub fn data(&mut self, mem: &dyn GuestMemory, id: u64, size: u32, out: u64, count: u32, flags: u32) -> Answer {
        let d = self.dev_mut(id)?;
        if d.legacy && size != DiDeviceObjectData::DX3_SIZE as u32 {
            // A legacy device answers S_OK, writes nothing and leaves the
            // count (r3 `ld3-cb24-*`).
            return with(S_OK, count);
        }
        if !d.legacy && size != dw_size::<DiDeviceObjectData>() {
            return hr(E_INVALIDARG);
        }
        if d.dev.buffer_size == 0 {
            return hr(NOTBUFFERED);
        }
        match d.acq {
            Acq::Lost => return hr(INPUTLOST),
            Acq::No => return hr(NOTACQUIRED),
            Acq::Yes => {}
        }
        if flags & !DIGDD_PEEK != 0 {
            return hr(E_INVALIDARG);
        }
        if count == 0 {
            return with(S_OK, 0);
        }
        let n = (count as usize).min(d.buffer.len());
        if out != 0 && n > 0 {
            let b: Vec<u8> = d.buffer.iter().take(n).flat_map(|r| r.bytes(size)).collect();
            write(mem, out, &b)?;
        }
        if flags & DIGDD_PEEK == 0 {
            d.buffer.drain(..n);
        }
        let code = if std::mem::take(&mut d.overflow) { S_FALSE } else { S_OK };
        with(code, n as u32)
    }

    /// SetEventNotification (digest 9 `data-notify`).
    pub fn notify(&mut self, id: u64, arg: NotifyArg) -> Answer {
        let d = self.dev_mut(id)?;
        if d.acquired() {
            return hr(ACQUIRED);
        }
        match arg {
            NotifyArg::Clear => d.notify = None,
            NotifyArg::Invalid => return hr(E_HANDLE),
            NotifyArg::Event(n) => {
                if d.notify.is_some() {
                    return hr(ACCESSDENIED);
                }
                d.notify = Some(n);
            }
        }
        hr(S_OK)
    }

    // ------------------------------------------------------------ input

    /// One keyboard or mouse event (D463), at `time` (the message time).
    /// Every event but an auto-repeat takes the next sequence number,
    /// whether a device records it or not.
    pub fn feed(&mut self, input: Input, f: &Focus, time: u32, alive: &dyn Fn(u64) -> bool) {
        self.sync_focus(f, alive);
        let mut changes: Vec<(Kind, usize, Change)> = Vec::new();
        let mut motion = None;
        match input {
            Input::Key { dik, down } => {
                let (w, bit) = (usize::from(dik / 64), dik % 64);
                let was = self.keys[w] >> bit & 1 != 0;
                if down && was {
                    return;
                }
                if down {
                    self.keys[w] |= 1 << bit;
                } else {
                    self.keys[w] &= !(1 << bit);
                }
                changes.push((Kind::Keyboard, usize::from(dik), Change::Button(down)));
            }
            Input::Button { index, down } => {
                let index = index.min(4);
                if down {
                    self.buttons |= 1 << index;
                } else {
                    self.buttons &= !(1 << index);
                }
                changes.push((Kind::Mouse, 3 + usize::from(index), Change::Button(down)));
            }
            Input::Motion { relative, at } => {
                let d = self.last_at.map_or((0, 0), |l| (at.0.wrapping_sub(l.0), at.1.wrapping_sub(l.1)));
                self.last_at = Some(at);
                motion = Some((relative, d));
            }
            Input::Wheel(units) => changes.push((Kind::Mouse, 2, Change::Axis(units))),
            Input::Other => {}
        }
        self.sequence = self.sequence.wrapping_add(1);
        let seq = self.sequence;
        for d in self.devices_mut() {
            if !d.delivers(f) {
                continue;
            }
            let mut changed = false;
            if let Some((relative, at_delta)) = motion {
                if d.kind != Kind::Mouse {
                    continue;
                }
                // SDL's unaccelerated deltas for an exclusive mouse under
                // the pointer lock, else the pointer's (D463).
                let (dx, dy) = match relative {
                    Some(r) if d.exclusive() => r,
                    _ => at_delta,
                };
                // X and Y of one event share its number (r2 `dm-*`).
                if dx != 0 {
                    changed |= d.apply(0, Change::Axis(dx), time, seq);
                }
                if dy != 0 {
                    changed |= d.apply(1, Change::Axis(dy), time, seq);
                }
            }
            for &(kind, obj, change) in &changes {
                if d.kind != kind {
                    continue;
                }
                let obj = match kind {
                    Kind::Keyboard => match d.key_object(obj as u8) {
                        Some(o) => o,
                        None => continue,
                    },
                    _ => obj,
                };
                changed |= d.apply(obj, change, time, seq);
            }
            if changed {
                d.signal();
            }
        }
    }

    /// The process lost the keyboard: no key is down any more (SDL's own
    /// releases are not delivered, D406).
    pub fn keyboard_reset(&mut self) {
        self.keys = [0; 4];
        for d in self.devices_mut().filter(|d| d.kind == Kind::Keyboard) {
            d.value.iter_mut().for_each(|v| *v = 0);
        }
    }

    /// The pointer was placed (SetCursorPos): no motion to report for it.
    pub fn pointer_at(&mut self, at: (i32, i32)) {
        self.last_at = Some(at);
    }

    /// A foreground exclusive device of `kind` is acquired with its window
    /// in the foreground: the process's legacy messages of that kind stop
    /// (D463).
    pub fn suppresses(&self, kind: Kind, f: &Focus) -> bool {
        self.devices().any(|d| d.kind == kind && d.exclusive() && d.foreground() && d.delivers(f))
    }

    /// The window of the foreground exclusive mouse acquired now, which
    /// takes SDL relative mode (D463).
    pub fn exclusive_mouse(&self, f: &Focus) -> Option<u64> {
        self.devices()
            .find(|d| d.kind == Kind::Mouse && d.exclusive() && d.foreground() && d.delivers(f))
            .map(|d| d.coop_window)
    }

    /// Is a foreground or exclusive device acquired (the runtime then
    /// watches the focus after each window call)?
    pub fn watching(&self) -> bool {
        self.devices().any(|d| d.acquired() && d.foreground())
    }
}

/// EnumDevices' filter (digest 4, D462): DirectInput 8's classes and
/// types, or the legacy types with their HID bit.
fn filter(ty: u32, legacy: bool) -> Option<Box<dyn Fn(Kind) -> bool>> {
    if legacy {
        if ty & !(DIDEVTYPE_HID | 0xFF) != 0 {
            return None;
        }
        // No keyboard or mouse is a HID device; every game controller is,
        // and is a DIDEVTYPE_JOYSTICK.
        let hid = ty & DIDEVTYPE_HID != 0;
        return match ty & 0xFF {
            0 => Some(Box::new(move |k| !hid || k.is_controller())),
            1 => Some(Box::new(|_| false)),
            2 => Some(Box::new(move |k| !hid && k == Kind::Mouse)),
            3 => Some(Box::new(move |k| !hid && k == Kind::Keyboard)),
            4 => Some(Box::new(|k| k.is_controller())),
            _ => None,
        };
    }
    match ty {
        0 => Some(Box::new(|_| true)),
        // DI8DEVCLASS_DEVICE matches nothing.
        1 => Some(Box::new(|_| false)),
        // DI8DEVCLASS_GAMECTRL: the pads and joysticks (D462).
        4 => Some(Box::new(|k| k.is_controller())),
        2 => Some(Box::new(|k| k == Kind::Mouse)),
        3 => Some(Box::new(|k| k == Kind::Keyboard)),
        0x11..=0x1C => Some(Box::new(move |k| k.dev_type(false) & 0xFF == ty)),
        _ => None,
    }
}

/// EnumObjects' filter (digest 5): kinds, and the attributes no keyboard
/// or mouse object has; DIDFT_ALIAS and DIDFT_VENDORDEFINED do not filter.
fn object_filter(filter: u32, o: &Object) -> bool {
    let kinds = filter & DIDFT_KINDS;
    if kinds != 0 && o.ty & kinds & 0x1F == 0 {
        return false;
    }
    let attributes = DIDFT_FFACTUATOR | DIDFT_FFEFFECTTRIGGER | DIDFT_OUTPUT;
    filter & attributes & !o.ty == 0
}

/// Format object `(guid, dwOfs, dwType, dwFlags)` fits device object `o`.
fn fits(w: &(Option<Guid>, u32, u32, u32), o: &Object) -> bool {
    let (g, _, ty, flags) = *w;
    if g.is_some_and(|g| g != o.guid) {
        return false;
    }
    if ty & 0x1F != 0 && ty & o.ty & 0x1F == 0 {
        return false;
    }
    if ty & DIDFT_ANYINSTANCE != DIDFT_ANYINSTANCE && instance(ty) != instance(o.ty) {
        return false;
    }
    flags & DIDOI_ASPECTMASK == 0 || flags & DIDOI_ASPECTMASK == o.flags & DIDOI_ASPECTMASK
}

/// Match a data format's objects to the device's (D461): each, in order,
/// to the first unmatched object it fits; `None` for a format SetDataFormat
/// refuses.
fn match_format(objects: &[Object], size: u32, wanted: &[(Option<Guid>, u32, u32, u32)]) -> Option<Format> {
    let mut taken = vec![false; objects.len()];
    let mut out = Vec::with_capacity(wanted.len());
    let mut offset_of = vec![None; objects.len()];
    for w in wanted {
        let (_, ofs, ty, _) = *w;
        let hit = objects.iter().enumerate().position(|(i, o)| !taken[i] && fits(w, o));
        let optional = ty & DIDFT_OPTIONAL != 0;
        if hit.is_none() && !optional {
            return None;
        }
        let width = match hit {
            Some(i) => objects[i].width(),
            None if ty & (DIDFT_AXIS | DIDFT_POV) != 0 => 4,
            None => 1,
        };
        if u64::from(ofs) + u64::from(width) > u64::from(size) {
            return None;
        }
        // An axis or POV a required object takes must be aligned (r2
        // `fmt-*-axis-unaligned`).
        if width == 4 && !optional && ofs % 4 != 0 {
            return None;
        }
        if let Some(i) = hit {
            taken[i] = true;
            offset_of[i] = Some(ofs);
        }
        out.push(FormatObject { ofs, ty, object: hit });
    }
    Some(Format { size, objects: out, offset_of })
}

#[cfg(test)]
mod tests;
