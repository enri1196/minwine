//! The configuration manager's functions, over the same devices and numbers as
//! the sets' (D907, D909, D1230). cfgmgr32's own device nodes (its root, D770)
//! are not these (`limit devinst-namespaces`).

use crate::device::{self, Device, Devices, Kind};
use crate::error::ConfigRet;
use crate::node::DevInst;
use crate::ptr::GuestPtr;
use crate::text::{Chars, Text, same};

/// `CONFIGRET CM_Get_Device_IDW(DEVINST dnDevInst, PWSTR Buffer, ULONG
/// BufferLen, ULONG ulFlags)` (D907): the instance id of a device this
/// DLL's sets name (`SP_DEVINFO_DATA.DevInst`: a monitor or, D942, a HID
/// collection), as `SetupDiGetDeviceInstanceIdW` gives it, also once it is
/// unplugged (inferred, D1359). The length is in characters; an
/// id exactly `BufferLen` long is written without its NUL (Learn), a
/// longer one is `CR_BUFFER_SMALL` with nothing written (inferred). A
/// `DEVINST` that is no device is `CR_INVALID_DEVNODE`, a NULL buffer
/// `CR_INVALID_POINTER`, flags `CR_INVALID_FLAG` (Learn's codes, the
/// order inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_IDW(inst: DevInst, buffer: GuestPtr<u16>, len: u32, flags: u32) -> ConfigRet {
    device_id(inst, Chars::Wide(buffer), len, flags).into()
}

/// `CONFIGRET CM_Get_Device_IDA(...)` (D1230): the W form, in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_IDA(inst: DevInst, buffer: GuestPtr<u8>, len: u32, flags: u32) -> ConfigRet {
    device_id(inst, Chars::Ansi(buffer), len, flags).into()
}

/// `CM_Get_Device_IDA/W`'s body.
fn device_id(inst: DevInst, buffer: Chars, len: u32, flags: u32) -> Result<(), ConfigRet> {
    if buffer.is_null() {
        return Err(ConfigRet::InvalidPointer);
    }
    if flags != 0 {
        return Err(ConfigRet::InvalidFlag);
    }
    let id = inst.id().ok_or(ConfigRet::InvalidDevnode)?;
    let len = len as usize;
    if len < id.len() {
        return Err(ConfigRet::BufferSmall);
    }
    // Without the NUL if there is no room for it.
    buffer.write(id.terminated().take(len));
    Ok(())
}

/// `CM_GETIDLIST_FILTER_*`.
const FILTER_ENUMERATOR: u32 = 0x01;
const FILTER_SERVICE: u32 = 0x02;
const FILTER_RELATIONS: u32 = 0x04 | 0x08 | 0x10 | 0x20 | 0x80;
const FILTER_PRESENT: u32 = 0x100;
const FILTER_CLASS: u32 = 0x200;
const FILTER_DONOTGENERATE: u32 = 0x1000_0040;
const FILTER_BITS: u32 = 0x1000_03FF;

/// Does a monitor pass the list filter (D909)? `ENUMERATOR` compares
/// the instance id's first part, or the first two when the filter has
/// two (Learn: "an enumerator, or an enumerator and a device id");
/// `SERVICE` the monitor's service, `monitor` (inferred from published
/// device listings); `CLASS` its setup class GUID. `PRESENT` holds for
/// every listed monitor.
fn passes(monitor: &Device, filter: &Text, flags: u32) -> bool {
    let is = |s: &str| same(Text::from(s).units(), filter.units());
    if flags & FILTER_ENUMERATOR != 0 {
        monitor.instance_id().is_of(filter)
    } else if flags & FILTER_SERVICE != 0 {
        is("monitor")
    } else if flags & FILTER_CLASS != 0 {
        is(Kind::Monitor.class_text())
    } else {
        true
    }
}

/// The devices whose instance ids `CM_Get_Device_ID_List(_Size)W` gives for
/// `filter` and `flags` (D909): the monitors (D825) that pass. A relations
/// filter names a device: a monitor has no
/// relations (an empty list); another id is `CR_INVALID_DEVICE_ID`
/// (inferred). Checks, in an inferred order: unknown flags
/// `CR_INVALID_FLAG`, a filter flag without a filter `CR_INVALID_POINTER`.
fn listed(filter: GuestPtr<u16>, flags: u32) -> Result<Devices, ConfigRet> {
    if flags & !FILTER_BITS != 0 {
        return Err(ConfigRet::InvalidFlag);
    }
    let kind = flags & !FILTER_PRESENT & !FILTER_DONOTGENERATE;
    if kind == 0 {
        // No filter: the filter string is ignored (Learn).
        return Ok(device::list(Kind::Monitor)?);
    }
    if filter.is_null() {
        return Err(ConfigRet::InvalidPointer);
    }
    let filter = Text::read(Chars::Wide(filter)).ok_or(ConfigRet::InvalidDeviceId)?;
    let mut monitors = device::list(Kind::Monitor)?;
    if kind & FILTER_RELATIONS != 0 {
        node(&monitors, &filter).ok_or(ConfigRet::InvalidDeviceId)?;
        monitors.clear();
    }
    monitors.retain(|m| passes(m, &filter, kind));
    Ok(monitors)
}

/// The node of a monitor, or of the root, by its instance id.
fn node(monitors: &Devices, id: &Text) -> Option<DevInst> {
    if same(id.units(), Text::from(DevInst::ROOT_ID).units()) {
        return Some(DevInst::ROOT);
    }
    monitors.iter().find(|m| same(m.instance_id().units(), id.units())).map(Device::inst)
}

/// A list's size in characters: each id's NUL and the list's final NUL counted
/// (an empty list is 1, inferred).
fn size(devices: &Devices) -> u32 {
    devices.iter().map(|d| d.instance_id().len() as u32 + 1).sum::<u32>() + 1
}

/// `CONFIGRET CM_Get_Device_ID_List_SizeW(PULONG pulLen, PCWSTR pszFilter,
/// ULONG ulFlags)` (D909). NULL `pulLen` is `CR_INVALID_POINTER` (Learn's
/// parameter rules).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_List_SizeW(len: GuestPtr<u32>, filter: GuestPtr<u16>, flags: u32) -> ConfigRet {
    let get = || {
        if len.is_null() {
            return Err(ConfigRet::InvalidPointer);
        }
        len.write(size(&listed(filter, flags)?));
        Ok(())
    };
    get().into()
}

/// `CONFIGRET CM_Get_Device_ID_ListW(PCWSTR pszFilter, PZZWSTR Buffer,
/// ULONG BufferLen, ULONG ulFlags)` (D909): the list, NUL-separated and
/// ended by a second NUL. NULL `Buffer` or a zero length is
/// `CR_INVALID_POINTER`; a list longer than `BufferLen` characters is
/// `CR_BUFFER_SMALL` (Learn), the buffer then holding no list (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_ListW(
    filter: GuestPtr<u16>,
    buffer: GuestPtr<u16>,
    len: u32,
    flags: u32,
) -> ConfigRet {
    let get = || {
        if buffer.is_null() || len == 0 {
            return Err(ConfigRet::InvalidPointer);
        }
        // One list for the size and the ids: a monitor that is plugged in
        // between the two would be written past the buffer's end (D1359).
        let devices = listed(filter, flags)?;
        if size(&devices) > len {
            buffer.write(0);
            return Err(ConfigRet::BufferSmall);
        }
        let mut at = buffer;
        for d in &devices {
            let id = d.instance_id();
            Chars::Wide(at).write(id.terminated());
            at = at.add(id.len() + 1);
        }
        at.write(0);
        Ok(())
    };
    get().into()
}

/// `CM_LOCATE_DEVNODE_*`.
const LOCATE_BITS: u32 = 0x07;

/// `CONFIGRET CM_Locate_DevNodeW(PDEVINST pdnDevInst, DEVINSTID_W
/// pDeviceID, ULONG ulFlags)` (D909): the device node of a monitor's
/// instance id (case not significant, inferred), or the root for NULL or
/// an empty id (Learn). Another id is `CR_NO_SUCH_DEVNODE`; an id longer
/// than a device instance id can be (200 characters, `MAX_DEVICE_ID_LEN`)
/// `CR_INVALID_DEVICE_ID`; NULL `pdnDevInst` `CR_INVALID_POINTER`;
/// unknown flags `CR_INVALID_FLAG` (Learn, order inferred). `*pdnDevInst`
/// is 0 on failure (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Locate_DevNodeW(inst: GuestPtr<DevInst>, id: GuestPtr<u16>, flags: u32) -> ConfigRet {
    let locate = || {
        if inst.is_null() {
            return Err(ConfigRet::InvalidPointer);
        }
        inst.write(DevInst::NONE);
        if flags & !LOCATE_BITS != 0 {
            return Err(ConfigRet::InvalidFlag);
        }
        let id = match id.is_null() {
            true => Text::new(),
            false => Text::read(Chars::Wide(id)).ok_or(ConfigRet::InvalidDeviceId)?,
        };
        let found = if id.is_empty() { Some(DevInst::ROOT) } else { node(&device::list(Kind::Monitor)?, &id) };
        inst.write(found.ok_or(ConfigRet::NoSuchDevnode)?);
        Ok(())
    };
    locate().into()
}

/// `CONFIGRET CM_Get_Parent(PDEVINST pdnDevInst, DEVINST dnDevInst, ULONG
/// ulFlags)` (D1230): the root for each device (Windows has the display
/// adapter or the USB device there, which this tree lacks; `limit
/// device-parents`), and `CR_NO_SUCH_DEVNODE` for the root, which has no
/// parent (Learn). The arguments' checks are `CM_Locate_DevNodeW`'s
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Parent(parent: GuestPtr<DevInst>, inst: DevInst, flags: u32) -> ConfigRet {
    let get = || {
        if parent.is_null() {
            return Err(ConfigRet::InvalidPointer);
        }
        if flags != 0 {
            return Err(ConfigRet::InvalidFlag);
        }
        if inst == DevInst::ROOT {
            return Err(ConfigRet::NoSuchDevnode);
        }
        let kind = inst.kind().ok_or(ConfigRet::InvalidDevnode)?;
        if device::list(kind)?.iter().all(|d| d.inst() != inst) {
            return Err(ConfigRet::InvalidDevnode);
        }
        parent.write(DevInst::ROOT);
        Ok(())
    };
    get().into()
}
