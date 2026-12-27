//! Device node numbers (`DEVINST`). A number names one device for as long as the
//! process runs, whatever is plugged in or out meanwhile (D1359): it is the
//! place of the device's instance id in a list that only grows.

use alloc::vec::Vec;

use crate::device::{self, Kind};
use crate::error::Error;
use crate::imports::{ProcessHeap, RwLock};
use crate::text::{Text, same};

/// A device node's number, as the program gives it or gets it. This DLL's own
/// numbering (inferred: such numbers are opaque): the monitors' begin at 1
/// (D907), the HID collections' at `0x20000` (D942).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct DevInst(u32);

/// How many numbers a kind has.
const NUMBERS: usize = 0xFFFF;

/// The instance ids that have a number, in the numbers' order: nothing before
/// the first.
type Ids = Option<Vec<Vec<u16, ProcessHeap>, ProcessHeap>>;

static MONITORS: RwLock<Ids> = RwLock::new(None);
static HIDS: RwLock<Ids> = RwLock::new(None);

fn ids_of(kind: Kind) -> &'static RwLock<Ids> {
    match kind {
        Kind::Monitor => &MONITORS,
        Kind::Hid => &HIDS,
    }
}

impl DevInst {
    pub const NONE: DevInst = DevInst(0);
    /// The root, which `CM_Locate_DevNodeW` gives for no id (D909).
    pub const ROOT: DevInst = DevInst(0x0001_0000);
    pub const ROOT_ID: &str = "HTREE\\ROOT\\0";

    pub const fn new(number: u32) -> DevInst {
        DevInst(number)
    }

    pub const fn number(self) -> u32 {
        self.0
    }

    const fn first(kind: Kind) -> u32 {
        match kind {
            Kind::Monitor => 1,
            Kind::Hid => 0x0002_0000,
        }
    }

    /// The number of the device of `kind` whose instance id is `id`: the one it
    /// has, or the next.
    pub fn of(kind: Kind, id: &Text) -> Result<DevInst, Error> {
        let mut ids = ids_of(kind).write();
        let ids = ids.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
        let place = match ids.iter().position(|known| same(known, id.units())) {
            Some(place) => place,
            None if ids.len() == NUMBERS => return Err(Error::NotEnoughMemory),
            None => {
                let mut new = Vec::new_in(ProcessHeap::new());
                new.try_reserve_exact(id.len()).map_err(|_| Error::NotEnoughMemory)?;
                new.extend_from_slice(id.units());
                ids.try_reserve(1).map_err(|_| Error::NotEnoughMemory)?;
                ids.push(new);
                ids.len() - 1
            }
        };
        Ok(DevInst(DevInst::first(kind) + place as u32))
    }

    /// The kind of device whose numbers it is among, and its place there.
    fn place(self) -> Option<(Kind, usize)> {
        Kind::ALL.into_iter().find_map(|kind| {
            let place = self.0.checked_sub(DevInst::first(kind))? as usize;
            (place < NUMBERS).then_some((kind, place))
        })
    }

    /// The kind of device whose numbers it is among.
    pub fn kind(self) -> Option<Kind> {
        self.place().map(|(kind, _)| kind)
    }

    /// The instance id of the device with this number, which may be unplugged by
    /// now.
    pub fn id(self) -> Option<Text> {
        if self == DevInst::ROOT {
            return Some(DevInst::ROOT_ID.into());
        }
        let (kind, place) = self.place()?;
        let known = || {
            let ids = ids_of(kind).read();
            ids.as_ref()?.get(place).map(|id| Text::new().and(id.iter().copied()))
        };
        known().or_else(|| {
            // One that the program has from elsewhere, before any list was made.
            device::list(kind).ok()?;
            known()
        })
    }
}
