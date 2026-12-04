//! GetProperty and SetProperty on the keyboard and the mouse (D461; digest
//! section 8, rebuilt from r3's names, and 13.1) and on game controllers
//! (D462). The header is checked first, then the object it names, then the
//! property's own answer; a set checks read-only properties, those never
//! settable, and the lock while acquired, in that order.

use super::*;
use nt_types::abi::{DiPropDword, DiPropGuidAndPath, DiPropHeader, DiPropPointer, DiPropRange, DiPropString};

pub const DIPROP_BUFFERSIZE: u32 = 1;
pub const DIPROP_AXISMODE: u32 = 2;
pub const DIPROP_GRANULARITY: u32 = 3;
pub const DIPROP_RANGE: u32 = 4;
pub const DIPROP_DEADZONE: u32 = 5;
pub const DIPROP_SATURATION: u32 = 6;
pub const DIPROP_FFGAIN: u32 = 7;
pub const DIPROP_FFLOAD: u32 = 8;
pub const DIPROP_AUTOCENTER: u32 = 9;
pub const DIPROP_CALIBRATIONMODE: u32 = 10;
pub const DIPROP_CALIBRATION: u32 = 11;
pub const DIPROP_GUIDANDPATH: u32 = 12;
pub const DIPROP_INSTANCENAME: u32 = 13;
pub const DIPROP_PRODUCTNAME: u32 = 14;
pub const DIPROP_JOYSTICKID: u32 = 15;
pub const DIPROP_GETPORTDISPLAYNAME: u32 = 16;
pub const DIPROP_PHYSICALRANGE: u32 = 18;
pub const DIPROP_LOGICALRANGE: u32 = 19;
pub const DIPROP_KEYNAME: u32 = 20;
pub const DIPROP_CPOINTS: u32 = 21;
pub const DIPROP_APPDATA: u32 = 22;
pub const DIPROP_SCANCODE: u32 = 23;
pub const DIPROP_VIDPID: u32 = 24;
pub const DIPROP_USERNAME: u32 = 25;
pub const DIPROP_TYPENAME: u32 = 26;

/// The structure a property takes (x64), `None` for a number DirectInput
/// does not define.
pub fn prop_size(p: u32) -> Option<u32> {
    Some(match p {
        DIPROP_BUFFERSIZE
        | DIPROP_AXISMODE
        | DIPROP_GRANULARITY
        | DIPROP_DEADZONE
        | DIPROP_SATURATION
        | DIPROP_FFGAIN
        | DIPROP_FFLOAD
        | DIPROP_AUTOCENTER
        | DIPROP_CALIBRATIONMODE
        | DIPROP_JOYSTICKID
        | DIPROP_SCANCODE
        | DIPROP_VIDPID => dw_size::<DiPropDword>(),
        DIPROP_RANGE | DIPROP_PHYSICALRANGE | DIPROP_LOGICALRANGE => dw_size::<DiPropRange>(),
        // DIPROPCAL, which no device serves.
        DIPROP_CALIBRATION => 28,
        DIPROP_GUIDANDPATH => dw_size::<DiPropGuidAndPath>(),
        DIPROP_INSTANCENAME
        | DIPROP_PRODUCTNAME
        | DIPROP_GETPORTDISPLAYNAME
        | DIPROP_KEYNAME
        | DIPROP_USERNAME
        | DIPROP_TYPENAME => dw_size::<DiPropString>(),
        // DIPROPCPOINTS, which no device serves.
        DIPROP_CPOINTS => 84,
        DIPROP_APPDATA => dw_size::<DiPropPointer>(),
        _ => return None,
    })
}

/// A property's value.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Dword(u32),
    Range(i32, i32),
    Pointer(u64),
    Text(String),
    /// DIPROPGUIDANDPATH: the class GUID and the path.
    GuidPath(Guid, String),
}

/// What a header names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Device,
    Object(usize),
}

/// The header checks (digest 8): dwHeaderSize 16, dwSize the property's
/// structure, a known dwHow, DIPH_DEVICE with dwObj 0, and no DIPH_DEVICE
/// for a property only objects have. Then the object it names.
fn target(d: &Device, prop: Option<u32>, h: &DiPropHeader) -> Result<Target, u32> {
    let (obj, how) = (h.obj, h.how);
    if h.header_size != dw_size::<DiPropHeader>() || how > DIPH_BYUSAGE || (how == DIPH_DEVICE && obj != 0) {
        return Err(E_INVALIDARG);
    }
    if let Some(p) = prop
        && prop_size(p).is_some_and(|s| s != h.size)
    {
        return Err(E_INVALIDARG);
    }
    if how == DIPH_DEVICE {
        if matches!(prop, Some(DIPROP_KEYNAME | DIPROP_SCANCODE)) {
            return Err(E_INVALIDARG);
        }
        return Ok(Target::Device);
    }
    DirectInput::resolve(d, obj, how).map(Target::Object)
}

/// The property number `property` names: a MAKEDIPROP value, `None` for a
/// GUID's address (none is served).
fn number(property: u64) -> Option<u32> {
    (property <= 0xFFFF).then_some(property as u32)
}

/// A set property's structure `raw` (its header included), read as a
/// DIPROPDWORD: every served property's is at least that long.
fn dword(raw: &[u8]) -> u32 {
    DiPropDword::read_from(raw).expect("a property structure").data
}

impl Device {
    fn mouse_axis(&self, t: Target) -> Option<usize> {
        match t {
            Target::Object(o) if self.kind == Kind::Mouse && self.objects[o].is_axis() => Some(o),
            _ => None,
        }
    }

    /// A game controller's answer (D462): `c` its controller and its
    /// DIPROP_JOYSTICKID. Range, dead zone, saturation, granularity and
    /// the logical and physical ranges are an axis's.
    fn get_controller(&self, p: u32, t: Target, c: &Ctrl, joystick_id: u32) -> Result<(u32, Value), u32> {
        let axis = match t {
            Target::Object(o) if self.objects[o].is_axis() => Some(o),
            _ => None,
        };
        let axis_props = || self.props[axis.expect("an axis")];
        Ok(match (p, t) {
            (DIPROP_BUFFERSIZE, Target::Device) => (S_OK, Value::Dword(self.dev.buffer_size)),
            // Absolute, whatever a format said.
            (DIPROP_AXISMODE, Target::Device) => (S_OK, Value::Dword(0)),
            (DIPROP_GRANULARITY, _) if axis.is_some() => (S_OK, Value::Dword(1)),
            (DIPROP_RANGE, _) if axis.is_some() => {
                let (lo, hi) = axis_props().range;
                (S_OK, Value::Range(lo, hi))
            }
            (DIPROP_DEADZONE, _) if axis.is_some() => (S_OK, Value::Dword(axis_props().dead_zone)),
            (DIPROP_SATURATION, _) if axis.is_some() => (S_OK, Value::Dword(axis_props().saturation)),
            (DIPROP_LOGICALRANGE | DIPROP_PHYSICALRANGE, _) if axis.is_some() => (S_OK, Value::Range(-32768, 32767)),
            (DIPROP_FFGAIN, Target::Device) => (S_OK, Value::Dword(self.dev.ff_gain)),
            (DIPROP_GUIDANDPATH, Target::Device) => (S_OK, Value::GuidPath(GUID_DEVCLASS_HIDCLASS, c.path())),
            (DIPROP_VIDPID, Target::Device) => (S_OK, Value::Dword(u32::from(c.vendor) | u32::from(c.product) << 16)),
            (DIPROP_PRODUCTNAME | DIPROP_INSTANCENAME, Target::Device) => (S_OK, Value::Text(c.name.clone())),
            (DIPROP_JOYSTICKID, Target::Device) => (S_OK, Value::Dword(joystick_id)),
            (DIPROP_APPDATA, Target::Object(o)) => {
                if self.format.is_none() {
                    return Err(NOTINITIALIZED);
                }
                (S_OK, Value::Pointer(self.props[o].app_data))
            }
            (DIPROP_USERNAME, Target::Device) => (S_FALSE, Value::Text(String::new())),
            _ => return Err(UNSUPPORTED),
        })
    }

    /// A game controller's settable axis properties (D462): RANGE (a
    /// minimum not below the maximum is E_INVALIDARG), DEADZONE and
    /// SATURATION (0 to 10000), per axis or for every axis on the device;
    /// AXISMODE, which cannot become relative. `None` for the other
    /// properties.
    fn set_controller(&mut self, p: u32, t: Target, raw: &[u8]) -> Option<u32> {
        let axes: Vec<usize> = match t {
            Target::Device => (0..self.objects.len()).filter(|&o| self.objects[o].is_axis()).collect(),
            Target::Object(o) if self.objects[o].is_axis() => vec![o],
            Target::Object(_) => Vec::new(),
        };
        let dword = dword(raw);
        Some(match p {
            DIPROP_AXISMODE if t == Target::Device => match dword {
                // DI_PROPNOEFFECT, as the keyboard answers (D462).
                1 => S_FALSE,
                0 => S_OK,
                _ => E_INVALIDARG,
            },
            DIPROP_RANGE if !axes.is_empty() => {
                let r = DiPropRange::read_from(raw).expect("a DIPROPRANGE");
                let (lo, hi) = (r.min, r.max);
                if lo >= hi {
                    return Some(E_INVALIDARG);
                }
                axes.iter().for_each(|&o| self.props[o].range = (lo, hi));
                S_OK
            }
            DIPROP_DEADZONE | DIPROP_SATURATION if !axes.is_empty() => {
                if dword > 10000 {
                    return Some(E_INVALIDARG);
                }
                for &o in &axes {
                    if p == DIPROP_DEADZONE {
                        self.props[o].dead_zone = dword;
                    } else {
                        self.props[o].saturation = dword;
                    }
                }
                if t == Target::Device {
                    if p == DIPROP_DEADZONE {
                        self.dev.dead_zone = dword;
                    } else {
                        self.dev.saturation = dword;
                    }
                }
                S_OK
            }
            _ => return None,
        })
    }

    /// GetProperty's answer (digest 8's "get" columns).
    fn get(&self, p: u32, t: Target) -> Result<(u32, Value), u32> {
        let keyboard_object = match t {
            Target::Object(o) if self.kind == Kind::Keyboard => Some(o),
            _ => None,
        };
        Ok(match (p, t) {
            (DIPROP_BUFFERSIZE, Target::Device) => (S_OK, Value::Dword(self.dev.buffer_size)),
            (DIPROP_AXISMODE, Target::Device) => (S_OK, Value::Dword(u32::from(self.dev.axis_mode == Some(true)))),
            (DIPROP_GRANULARITY, _) => match self.mouse_axis(t) {
                // The wheel moves by WHEEL_DELTA (r3 `pr-mouse-z-granularity-ofs`).
                Some(2) => (S_OK, Value::Dword(120)),
                Some(_) => (S_OK, Value::Dword(1)),
                None => return Err(UNSUPPORTED),
            },
            (DIPROP_RANGE, _) if self.mouse_axis(t).is_some() => (S_OK, Value::Range(i32::MIN, i32::MAX)),
            (DIPROP_FFGAIN, Target::Device) => (S_OK, Value::Dword(self.dev.ff_gain)),
            (DIPROP_KEYNAME, _) if keyboard_object.is_some() => {
                (S_OK, Value::Text(self.objects[keyboard_object.expect("checked")].name.clone()))
            }
            (DIPROP_SCANCODE, _) if keyboard_object.is_some() => {
                // The DIK code: the set-1 code, with 0x80 for an E0 key (D461).
                (S_OK, Value::Dword(self.objects[keyboard_object.expect("checked")].ofs))
            }
            (DIPROP_APPDATA, Target::Object(o)) => {
                if self.format.is_none() {
                    // r3 `pr-*-appdata-id-pre`.
                    return Err(NOTINITIALIZED);
                }
                (S_OK, Value::Pointer(self.props[o].app_data))
            }
            (DIPROP_USERNAME, Target::Device) => (S_FALSE, Value::Text(String::new())),
            _ => return Err(UNSUPPORTED),
        })
    }

    /// SetProperty's answer after the header and the object (digest 8's
    /// "set" columns and its derived order); `raw` is the property's whole
    /// structure, its header included.
    fn set(&mut self, p: Option<u32>, t: Target, raw: &[u8]) -> u32 {
        const READ_ONLY: [u32; 7] = [
            DIPROP_GRANULARITY,
            DIPROP_FFLOAD,
            DIPROP_GUIDANDPATH,
            DIPROP_GETPORTDISPLAYNAME,
            DIPROP_VIDPID,
            DIPROP_USERNAME,
            DIPROP_TYPENAME,
        ];
        let Some(p) = p else { return UNSUPPORTED };
        if READ_ONLY.contains(&p) {
            return ACCESSDENIED;
        }
        let never = matches!(p, DIPROP_INSTANCENAME | DIPROP_PRODUCTNAME)
            || prop_size(p).is_none()
            || (p == DIPROP_FFGAIN && t != Target::Device);
        if never {
            return UNSUPPORTED;
        }
        // FFGAIN on the device is settable while acquired (`pr-*-ffgain-dev-acq`).
        if self.acquired() && p != DIPROP_FFGAIN {
            return ACQUIRED;
        }
        if self.kind.is_controller()
            && let Some(code) = self.set_controller(p, t, raw)
        {
            return code;
        }
        let dword = || dword(raw);
        match (p, t) {
            (DIPROP_BUFFERSIZE, Target::Device) => {
                self.dev.buffer_size = dword();
                S_OK
            }
            (DIPROP_AXISMODE, Target::Device) => match dword() {
                // The keyboard has no axis to make relative (r3 `pr-kbd-axismode-dev-set`).
                1 if self.kind == Kind::Keyboard => S_FALSE,
                v @ (0 | 1) => {
                    self.dev.axis_mode = Some(v == 1);
                    S_OK
                }
                _ => E_INVALIDARG,
            },
            (DIPROP_DEADZONE | DIPROP_SATURATION | DIPROP_FFGAIN, Target::Device) => {
                let v = dword();
                if v > 10000 {
                    return E_INVALIDARG;
                }
                match p {
                    DIPROP_DEADZONE => self.dev.dead_zone = v,
                    DIPROP_SATURATION => self.dev.saturation = v,
                    _ => self.dev.ff_gain = v,
                }
                S_OK
            }
            (DIPROP_CALIBRATIONMODE, Target::Device) => match dword() {
                v @ (0 | 1) => {
                    self.dev.calibration_mode = v;
                    S_OK
                }
                _ => E_INVALIDARG,
            },
            (DIPROP_APPDATA, Target::Object(o)) => {
                self.props[o].app_data = DiPropPointer::read_from(raw).expect("a DIPROPPOINTER").data;
                S_OK
            }
            _ => UNSUPPORTED,
        }
    }
}

impl DirectInput {
    /// GetProperty: writes the header's dwSize bytes to `out` (the header,
    /// then the value) when the answer has a value.
    pub fn get_prop(&self, mem: &dyn GuestMemory, id: u64, property: u64, header: u64, out: u64) -> Answer {
        let d = self.dev(id)?;
        if header == 0 {
            return hr(E_INVALIDARG);
        }
        let h: DiPropHeader = read_pod(mem, header)?;
        let p = number(property);
        let t = match target(d, p, &h) {
            Ok(t) => t,
            Err(code) => return hr(code),
        };
        let Some(p) = p else { return hr(UNSUPPORTED) };
        let answer = match d.ctrl {
            Some(i) => d.get_controller(p, t, &self.controllers[i], self.joystick_id(i)),
            None => d.get(p, t),
        };
        let (code, value) = match answer {
            Ok(v) => v,
            Err(code) => return hr(code),
        };
        // The header as the caller wrote it, then the value: each served
        // property's structure is exactly its size.
        let b = match value {
            Value::Dword(data) => to_bytes(&DiPropDword { header: h, data }),
            Value::Range(min, max) => to_bytes(&DiPropRange { header: h, min, max }),
            Value::Pointer(data) => to_bytes(&DiPropPointer { header: h, data }),
            Value::Text(s) => to_bytes(&DiPropString { header: h, text: wide_chars(&s) }),
            Value::GuidPath(class, path) => to_bytes(&DiPropGuidAndPath { header: h, class, path: wide_chars(&path) }),
        };
        debug_assert_eq!(Some(b.len() as u32), prop_size(p), "the property's structure");
        write(mem, out, &b)?;
        hr(code)
    }

    /// SetProperty: the value follows the header at `header`.
    pub fn set_prop(&mut self, mem: &dyn GuestMemory, id: u64, property: u64, header: u64) -> Answer {
        let d = self.dev(id)?;
        if header == 0 {
            return hr(E_INVALIDARG);
        }
        let h: DiPropHeader = read_pod(mem, header)?;
        let p = number(property);
        let t = match target(d, p, &h) {
            Ok(t) => t,
            Err(code) => return hr(code),
        };
        // The property's whole structure, in one read.
        let size = p.and_then(prop_size).unwrap_or(dw_size::<DiPropHeader>());
        let raw = read(mem, header, size as usize)?;
        let d = self.dev_mut(id)?;
        hr(d.set(p, t, &raw))
    }
}
