//! What ole32's `IEnumFORMATETC`, `IEnumOLEVERB` and `IEnumSTATDATA` give (D1482).

use com::hr;
use guest_common::com::{IEnumFORMATETC, IEnumOLEVERB};
use guest_common::object::Item;
use nt_types::abi::{DvTargetDevice, FormatEtc, OleVerb};

use crate::base::{Vector, copied, handed, taken, task_bytes, task_text, zeroed};
use crate::imports::ProcessHeap;
use crate::ptr::{GuestPtr, read_bytes_into, start_of, start_of_mut};

/// A `FORMATETC` with its target device, which is a block that begins with
/// its size.
#[derive(Debug)]
pub struct Format {
    pub etc: FormatEtc,
    device: Option<Vector<u8>>,
}

/// The most a target device may say it has.
const MAX_DEVICE: u32 = 1 << 20;

impl Format {
    /// A copy of the program's `FORMATETC`.
    pub fn of(etc: FormatEtc) -> Result<Format, u32> {
        let device = device_of(&etc);
        let device = if device.is_null() { None } else { Some(copy_of_device(device)?) };
        // The holes are not the program's to fill.
        let FormatEtc { cf_format, aspect, lindex, tymed, .. } = etc;
        Ok(Format { etc: FormatEtc { cf_format, aspect, lindex, tymed, ..Default::default() }, device })
    }

    pub fn try_clone(&self) -> Result<Format, u32> {
        Ok(Format { etc: self.etc, device: self.device.as_deref().map(copied).transpose()? })
    }

    /// A `FORMATETC` with the device `device`, a whole `DVTARGETDEVICE`.
    pub fn with_device(etc: FormatEtc, device: Option<Vector<u8>>) -> Format {
        Format { etc: FormatEtc { ptd: 0, ..etc }, device }
    }

    pub fn device(&self) -> Option<&[u8]> {
        self.device.as_deref()
    }

    pub fn has_device(&self) -> bool {
        self.device.is_some()
    }

    /// The `FORMATETC` with the device's address here.
    pub fn in_place(&self) -> FormatEtc {
        FormatEtc { ptd: self.device.as_deref().map_or(0, |d| start_of(d).arg()), ..self.etc }
    }

    /// The `FORMATETC`, its device in memory the program frees.
    pub fn for_program(&self) -> Result<FormatEtc, u32> {
        let device = self.device.as_deref().map(task_bytes).transpose()?;
        Ok(FormatEtc { ptd: device.map_or(GuestPtr::null(), handed::<DvTargetDevice>).arg(), ..self.etc })
    }
}

impl Item for Format {
    type Enumerates = IEnumFORMATETC;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<FormatEtc, u32> {
        self.for_program()
    }
    fn undo(etc: FormatEtc) {
        drop(taken(device_of(&etc)));
    }
}

fn device_of(etc: &FormatEtc) -> GuestPtr<DvTargetDevice> {
    GuestPtr::new(nt_types::wide(etc.ptd))
}

/// A copy of the program's `DVTARGETDEVICE`. It says its size itself, which is
/// read once: the copy says the size that it has.
fn copy_of_device(device: GuestPtr<DvTargetDevice>) -> Result<Vector<u8>, u32> {
    let size = device.cast::<u32>().read();
    if !(4..=MAX_DEVICE).contains(&size) {
        return Err(hr::DV_E_DVTARGETDEVICE);
    }
    let mut copy = zeroed(size as usize)?;
    read_bytes_into(device.cast(), &mut copy);
    start_of_mut(&mut copy).cast::<u32>().write(size);
    Ok(copy)
}

/// An `OLEVERB`.
#[derive(Debug)]
pub struct Verb {
    pub verb: i32,
    pub name: Vector<u16>,
    pub menu_flags: u32,
    pub attribs: u32,
}

impl Item for Verb {
    type Enumerates = IEnumOLEVERB;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<OleVerb, u32> {
        let name = handed::<u16>(task_text(&self.name)?);
        Ok(OleVerb {
            verb: self.verb,
            name: name.arg(),
            menu_flags: self.menu_flags,
            attribs: self.attribs,
            ..Default::default()
        })
    }
    fn undo(v: OleVerb) {
        drop(taken::<u16>(GuestPtr::new(nt_types::wide(v.name))));
    }
}
