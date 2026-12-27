//! What ole32's `IEnumFORMATETC`, `IEnumOLEVERB` and `IEnumSTATDATA` give.

use com::hr;
use guest_common::com::{IEnumFORMATETC, IEnumOLEVERB};
use guest_common::object::Item;
use nt_types::Ptr;
use nt_types::abi::{FormatEtc, OleVerb};

use crate::base::{Vector, copied, task_text};
use crate::imports::{CoTaskBlock, ProcessHeap};
use crate::ptr;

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
        let device = match nt_types::wide(etc.ptd) {
            0 => None,
            p => match ptr::read_u32(p) {
                n @ 4..=MAX_DEVICE => Some(copied(ptr::bytes(p, n as usize))?),
                _ => return Err(hr::DV_E_DVTARGETDEVICE),
            },
        };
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
        FormatEtc { ptd: self.device.as_ref().map_or(0, |d| nt_types::narrow(d.as_ptr() as u64)), ..self.etc }
    }

    /// The `FORMATETC`, its device in memory the program frees.
    pub fn for_program(&self) -> Result<FormatEtc, u32> {
        let ptd = match &self.device {
            None => 0,
            Some(d) => {
                let b = CoTaskBlock::new(d.len() as u64).ok_or(hr::E_OUTOFMEMORY)?;
                ptr::copy(b.addr(), d.as_ptr() as u64, d.len() as u64);
                nt_types::narrow(b.into_raw())
            }
        };
        Ok(FormatEtc { ptd, ..self.etc })
    }
}

impl Item for Format {
    type Enumerates = IEnumFORMATETC;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<FormatEtc, u32> {
        self.for_program()
    }
    fn undo(etc: FormatEtc) {
        drop(CoTaskBlock::from_raw(nt_types::wide(etc.ptd)));
    }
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
        let name: Ptr = nt_types::narrow(task_text(&self.name)?);
        Ok(OleVerb { verb: self.verb, name, menu_flags: self.menu_flags, attribs: self.attribs, ..Default::default() })
    }
    fn undo(v: OleVerb) {
        drop(CoTaskBlock::from_raw(nt_types::wide(v.name)));
    }
}
