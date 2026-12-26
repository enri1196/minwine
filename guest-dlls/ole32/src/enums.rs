//! What ole32's `IEnumFORMATETC`, `IEnumOLEVERB` and `IEnumSTATDATA` give.

use com::guid::{IID_IENUMFORMATETC, IID_IENUMOLEVERB};
use com::hr;
use guest_common::object::Item;
use nt_types::Ptr;
use nt_types::abi::{FormatEtc, OleVerb};

use crate::base::{Vector, copied, task_text};
use crate::imports::{CoTaskBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr};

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

impl Clone for Format {
    fn clone(&self) -> Format {
        // Only `Item` asks for this trait; ole32 uses `try_clone`.
        self.try_clone().unwrap_or(Format { etc: self.etc, device: None })
    }
}

impl Item for Format {
    const IID: [u8; 16] = IID_IENUMFORMATETC;
    const SIZE: usize = size_of::<FormatEtc>();
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        GuestPtr::<FormatEtc>::new(at).write(self.for_program()?);
        Ok(())
    }
    fn undo(at: u64) {
        drop(CoTaskBlock::from_raw(nt_types::wide(GuestPtr::<FormatEtc>::new(at).read().ptd)));
    }
}

/// An `OLEVERB`.
#[derive(Clone, Debug)]
pub struct Verb {
    pub verb: i32,
    pub name: Vector<u16>,
    pub menu_flags: u32,
    pub attribs: u32,
}

impl Item for Verb {
    const IID: [u8; 16] = IID_IENUMOLEVERB;
    const SIZE: usize = size_of::<OleVerb>();
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        let name: Ptr = nt_types::narrow(task_text(&self.name)?);
        let v =
            OleVerb { verb: self.verb, name, menu_flags: self.menu_flags, attribs: self.attribs, ..Default::default() };
        GuestPtr::<OleVerb>::new(at).write(v);
        Ok(())
    }
    fn undo(at: u64) {
        drop(CoTaskBlock::from_raw(nt_types::wide(GuestPtr::<OleVerb>::new(at).read().name)));
    }
}
