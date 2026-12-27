//! The device information sets, and the handles that name them.

use alloc::vec::Vec;

use crate::device::{self, Device, Devices, Kind};
use crate::error::Error;
use crate::imports::{ProcessHeap, RwLock};
use crate::node::DevInst;

guest_common::handle_types! {
    /// An `HDEVINFO`: a set's place and how many sets were there before it, so
    /// that a stale handle does not name a newer set.
    HDevInfo;
    /// An `HKEY`.
    HKey;
}

impl HDevInfo {
    /// `INVALID_HANDLE_VALUE`.
    pub const INVALID: HDevInfo = HDevInfo::new(nt_types::Ptr::MAX);

    /// A 32-bit program's handle holds both numbers.
    fn numbered(place: usize, turn: u16) -> HDevInfo {
        HDevInfo::from_wide(u64::from(turn) << 16 | (place as u64 + 1))
    }

    /// Where the set it names would be.
    fn place(self) -> usize {
        (self.wide() as usize & 0xFFFF).wrapping_sub(1)
    }
}

impl HKey {
    /// `INVALID_HANDLE_VALUE`.
    pub const INVALID: HKey = HKey::new(nt_types::Ptr::MAX);
}

/// How many sets there can be at once, and how many turns a place has. A place's
/// first turn is 1: a handle is no small number.
const PLACES: usize = 0xFFFF;
const TURNS: u16 = 0x7FFF;

/// Where a set is, or can be.
struct Place {
    turn: u16,
    /// What the set has: the devices there were when it was made (D1359).
    set: Option<Devices>,
}

/// The places there have been; `None` before the first set.
struct Sets(Option<Vec<Place, ProcessHeap>>);

static SETS: RwLock<Sets> = RwLock::new(Sets(None));

impl Sets {
    fn insert(&mut self, devices: Devices) -> Result<HDevInfo, Error> {
        let places = self.0.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
        let place = match places.iter().position(|p| p.set.is_none()) {
            Some(place) => place,
            None if places.len() == PLACES => return Err(Error::NotEnoughMemory),
            None => {
                places.try_reserve(1).map_err(|_| Error::NotEnoughMemory)?;
                places.push(Place { turn: 1, set: None });
                places.len() - 1
            }
        };
        places[place].set = Some(devices);
        Ok(HDevInfo::numbered(place, places[place].turn))
    }

    /// The devices of `set`, if there is that set.
    fn devices(&self, set: HDevInfo) -> Result<&Devices, Error> {
        let place = set.place();
        let found = self.0.as_ref().and_then(|places| places.get(place));
        let found = found.filter(|p| HDevInfo::numbered(place, p.turn) == set);
        found.and_then(|p| p.set.as_ref()).ok_or(Error::InvalidHandle)
    }

    /// To add to them.
    fn devices_mut(&mut self, set: HDevInfo) -> Result<&mut Devices, Error> {
        self.devices(set)?;
        let place = self.0.as_mut().and_then(|places| places.get_mut(set.place()));
        place.and_then(|p| p.set.as_mut()).ok_or(Error::InvalidHandle)
    }

    fn remove(&mut self, set: HDevInfo) -> Result<Devices, Error> {
        self.devices(set)?;
        let place = self.0.as_mut().and_then(|places| places.get_mut(set.place())).ok_or(Error::InvalidHandle)?;
        place.turn = place.turn % TURNS + 1;
        place.set.take().ok_or(Error::InvalidHandle)
    }
}

/// Each takes the lock once, and no call leaves the DLL under it: what is asked
/// of a set is copied out.
impl HDevInfo {
    /// A new set.
    pub fn with(devices: Devices) -> Result<HDevInfo, Error> {
        let mut sets = SETS.write();
        sets.insert(devices)
    }

    /// `Error::InvalidHandle` unless it names a set now.
    pub fn check(self) -> Result<(), Error> {
        let sets = SETS.read();
        sets.devices(self).map(|_| ())
    }

    /// The device with this number; `Error::InvalidParameter` if the set does
    /// not have it (inferred).
    pub fn device(self, inst: DevInst) -> Result<Device, Error> {
        let sets = SETS.read();
        let devices = sets.devices(self)?;
        devices.iter().find(|d| d.inst() == inst).copied().ok_or(Error::InvalidParameter)
    }

    /// The `n`th device, or the `n`th of `kind`.
    pub fn nth(self, kind: Option<Kind>, n: u32) -> Result<Device, Error> {
        let sets = SETS.read();
        let devices = sets.devices(self)?;
        let mut of_kind = devices.iter().filter(|d| kind.is_none_or(|k| d.kind() == k));
        of_kind.nth(n as usize).copied().ok_or(Error::NoMoreItems)
    }

    /// Put `devices` into the set as well.
    pub fn add(self, devices: &Devices) -> Result<(), Error> {
        let mut sets = SETS.write();
        let set = sets.devices_mut(self)?;
        devices.iter().try_for_each(|d| device::add(set, *d))
    }

    /// End the set. Of two threads that do, one succeeds.
    pub fn destroy(self) -> Result<(), Error> {
        let mut sets = SETS.write();
        let devices = sets.remove(self)?;
        drop(sets);
        drop(devices);
        Ok(())
    }
}
