//! The devices: the monitors (D825) and the HID collections (D942), as they were
//! when they were listed, and their properties.

use alloc::vec::Vec;

use nt_types::abi::Guid;
use nt_types::hid::{self as hidt, record as hr};
use nt_types::window::{self as op, monitor_device as md};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::error::Error;
use crate::imports::ProcessHeap;
use crate::node::DevInst;
use crate::ptr;
use crate::text::{BACKSLASH, Text};

/// The devices of a set, or of a kind.
pub type Devices = Vec<Device, ProcessHeap>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Monitor,
    Hid,
}

impl Kind {
    /// In the order of a list of all classes.
    pub const ALL: [Kind; 2] = [Kind::Monitor, Kind::Hid];

    /// Its interface class: `GUID_DEVINTERFACE_MONITOR`, `GUID_DEVINTERFACE_HID`.
    pub const fn interface(self) -> Guid {
        match self {
            Kind::Monitor => guid(0xe6f0_7b5f, 0xee97, 0x4a90, [0xb0, 0x76, 0x33, 0xf5, 0x7b, 0xf4, 0xea, 0xa7]),
            Kind::Hid => Guid::from_bytes(hidt::INTERFACE),
        }
    }

    /// Its setup class: `GUID_DEVCLASS_MONITOR`, `GUID_DEVCLASS_HIDCLASS`.
    pub const fn class(self) -> Guid {
        match self {
            Kind::Monitor => guid(0x4d36_e96e, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18]),
            Kind::Hid => Guid::from_bytes(hidt::CLASS),
        }
    }

    /// Its setup class' GUID as text.
    pub const fn class_text(self) -> &'static str {
        match self {
            Kind::Monitor => "{4d36e96e-e325-11ce-bfc1-08002be10318}",
            Kind::Hid => hidt::CLASS_GUID,
        }
    }

    /// The record of its device number `index` now.
    fn record(self, index: u32) -> Option<Record> {
        match self {
            Kind::Monitor => monitor(index).map(Record::Monitor),
            Kind::Hid => hid(index).map(Record::Hid),
        }
    }
}

pub const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
    Guid { data1, data2, data3, data4 }
}

/// The monitor device record at `index` (D825), from user32's operation.
fn monitor(index: u32) -> Option<[u8; md::SIZE]> {
    let mut record = [0u8; md::SIZE];
    let mut request = op::WindowCall::default();
    request.args[0] = index.into();
    request.args[1] = ptr::addr_of(&mut record);
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[op::MONITOR_DEVICE.into(), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    (status == NtStatus::SUCCESS && result.error == 0 && result.value == 1).then_some(record)
}

/// HID collection `index`'s record (D942), from the NT layer; index 0 lists the
/// host's collections again.
fn hid(index: u32) -> Option<[u8; hr::SIZE]> {
    let mut record = [0u8; hr::SIZE];
    let args = [index.into(), ptr::addr_of(&mut record), hr::SIZE as u64];
    (ptr::gate_call(&RawCall::new(Sysno::MinwineHidDevice, &args)) == NtStatus::SUCCESS).then_some(record)
}

/// What minwine says of a device.
#[derive(Clone, Copy)]
#[allow(clippy::large_enum_variant)]
enum Record {
    Monitor([u8; md::SIZE]),
    Hid([u8; hr::SIZE]),
}

/// A device as it was when it was listed.
#[derive(Clone, Copy)]
pub struct Device {
    inst: DevInst,
    record: Record,
}

/// The devices of `kind` there are now. If one is plugged in or out just then,
/// another can be missing; none is there twice.
pub fn list(kind: Kind) -> Result<Devices, Error> {
    let mut devices = Vec::new_in(ProcessHeap::new());
    for record in (0..).map_while(|index| kind.record(index)) {
        let inst = DevInst::of(kind, &record.instance_id())?;
        add(&mut devices, Device { inst, record })?;
    }
    Ok(devices)
}

/// Add `device` unless it is there.
pub fn add(devices: &mut Devices, device: Device) -> Result<(), Error> {
    if devices.iter().all(|d| d.inst != device.inst) {
        devices.try_reserve(1).map_err(|_| Error::NotEnoughMemory)?;
        devices.push(device);
    }
    Ok(())
}

/// A record's number at `at`.
fn u16_at(record: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([record[at], record[at + 1]])
}

/// A record's string at `at`, of at most `units`.
fn string(record: &[u8], at: usize, units: usize) -> impl Iterator<Item = u16> {
    (0..units).map(move |i| u16_at(record, at + 2 * i)).take_while(|&u| u != 0)
}

/// A record's `MULTI_SZ` at `at`, of at most `units`: its strings with a NUL
/// between two.
fn strings(record: &[u8], at: usize, units: usize) -> Text {
    let mut list = Text::new();
    let mut from = 0;
    while from < units {
        let len = string(record, at + 2 * from, units - from).count();
        if len == 0 {
            break;
        }
        if from != 0 {
            list.push(0);
        }
        list = list.and(string(record, at + 2 * from, len));
        from += len + 1;
    }
    list
}

impl Record {
    fn instance_id(&self) -> Text {
        Text::new().and(match self {
            Record::Monitor(r) => string(r, md::INSTANCE, 128),
            Record::Hid(r) => string(r, hr::INSTANCE, hr::INSTANCE_UNITS),
        })
    }
}

impl Device {
    pub fn inst(&self) -> DevInst {
        self.inst
    }

    pub fn kind(&self) -> Kind {
        match self.record {
            Record::Monitor(_) => Kind::Monitor,
            Record::Hid(_) => Kind::Hid,
        }
    }

    pub fn instance_id(&self) -> Text {
        self.record.instance_id()
    }

    /// Its interface's device path.
    pub fn path(&self) -> Text {
        match &self.record {
            Record::Monitor(r) => {
                let id = string(r, md::INSTANCE, 128).map(|u| if u == BACKSLASH { u16::from(b'#') } else { u });
                Text::from("\\\\?\\").and(id).and("#".encode_utf16()).and(md::INTERFACE_GUID.encode_utf16())
            }
            Record::Hid(r) => Text::new().and(string(r, hr::PATH, hr::PATH_UNITS)),
        }
    }

    /// A property; `None` for one that the device does not have.
    pub fn property(&self, property: Property) -> Option<Value> {
        match &self.record {
            Record::Monitor(r) => Some(monitor_property(r, property)),
            Record::Hid(r) => hid_property(r, property),
        }
    }
}

/// The properties this DLL answers for, with their `SPDRP_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Property {
    DeviceDesc = 0,
    HardwareId = 1,
    CompatibleIds = 2,
    Class = 7,
    ClassGuid = 8,
    Mfg = 0xB,
}

impl Property {
    pub fn from_spdrp(spdrp: u32) -> Option<Property> {
        use Property::*;
        [DeviceDesc, HardwareId, CompatibleIds, Class, ClassGuid, Mfg].into_iter().find(|p| *p as u32 == spdrp)
    }
}

/// A property's value: a string (`REG_SZ`), or a list of them (`REG_MULTI_SZ`)
/// with a NUL between two.
pub struct Value {
    text: Text,
    pub is_list: bool,
}

impl Value {
    fn string(s: &str) -> Value {
        Value { text: s.into(), is_list: false }
    }

    fn list(text: Text) -> Value {
        Value { text, is_list: true }
    }

    /// How many characters it has, the NULs at its end counted.
    pub fn len(&self) -> usize {
        self.text.len() + if self.is_list { 2 } else { 1 }
    }

    /// Its characters, the NULs at its end too.
    pub fn units(&self) -> impl Iterator<Item = u16> {
        self.text.terminated().chain([0]).take(self.len())
    }
}

/// A monitor's property (D825): what Windows' `monitor.inf` gives it (inferred
/// from published device listings).
fn monitor_property(r: &[u8; md::SIZE], property: Property) -> Value {
    match property {
        // The flags' low half has them all.
        Property::DeviceDesc if u32::from(u16_at(r, md::FLAGS)) & md::EDID_IDS_VALID != 0 => {
            Value::string("Generic PnP Monitor")
        }
        Property::DeviceDesc => Value::string("Generic Non-PnP Monitor"),
        Property::HardwareId => {
            // The model part of the instance id (`ABC1234`).
            let id = string(r, md::INSTANCE, 128);
            let model = id.skip_while(|&u| u != BACKSLASH).skip(1).take_while(|&u| u != BACKSLASH);
            Value::list(Text::from("MONITOR\\").and(model))
        }
        Property::CompatibleIds => Value::list("*PNP09FF".into()),
        Property::Class => Value::string("Monitor"),
        Property::ClassGuid => Value::string(Kind::Monitor.class_text()),
        Property::Mfg => Value::string("(Standard monitor types)"),
    }
}

/// A HID collection's property (D942): the record's ids; the rest inferred from
/// published device listings.
fn hid_property(r: &[u8; hr::SIZE], property: Property) -> Option<Value> {
    Some(match property {
        Property::DeviceDesc => Value::string(hid_description(u16_at(r, hr::USAGE_PAGE), u16_at(r, hr::USAGE))),
        Property::HardwareId => Value::list(strings(r, hr::HARDWARE_IDS, hr::HARDWARE_IDS_UNITS)),
        Property::CompatibleIds => {
            let ids = strings(r, hr::COMPATIBLE_IDS, hr::COMPATIBLE_IDS_UNITS);
            if ids.is_empty() {
                return None;
            }
            Value::list(ids)
        }
        Property::Class => Value::string("HIDClass"),
        Property::ClassGuid => Value::string(Kind::Hid.class_text()),
        Property::Mfg => Value::string("(Standard system devices)"),
    })
}

/// The description Windows' `input.inf` gives a HID collection of this
/// usage (inferred from published device listings, D942).
fn hid_description(page: u16, usage: u16) -> &'static str {
    match (page, usage) {
        (0x01, 0x02) => "HID-compliant mouse",
        (0x01, 0x04) | (0x01, 0x05) => "HID-compliant game controller",
        (0x01, 0x06) | (0x01, 0x07) => "HID Keyboard Device",
        (0x01, 0x80) => "HID-compliant system controller",
        (0x0C, 0x01) => "HID-compliant consumer control device",
        (0xFF00..=0xFFFF, _) => "HID-compliant vendor-defined device",
        _ => "HID-compliant device",
    }
}
