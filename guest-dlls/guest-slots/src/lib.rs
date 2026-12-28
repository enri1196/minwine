//! What a DLL keeps for the program between calls: a search, a backup, a resource
//! update, a compressed file (D1443; shared by kernelbase and kernel32 since D1444).
//!
//! The program's handle is a number made of a place in the table and of how many
//! objects the place has had, and not the object's address. So a handle that is
//! closed names nothing, whatever took its place, and a call may look its handle
//! up a second time. The number comes back only when 16,383 objects have had the
//! place. It is odd, and so no address either, and positive as an `int` too, which
//! some programs keep a search in.
//!
//! The table is locked for a few instructions only. A call that works longer with
//! an object, or passes it to other functions, takes it out ([`Slots::lend`]) and
//! holds no lock meanwhile; closing it then leaves its end to that call. Nothing
//! of the program's memory is touched while an object is out or the table locked:
//! a bad pointer faults there (D14), and the object would never come back.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use core::marker::PhantomData;
use core::mem::{replace, take};
use core::ops::{Deref, DerefMut};

use guest_common::handles::Key;
use guest_common::heap::{Imports, ProcessHeap};
use guest_common::sync::SpinLock;

use guest_common::win32::Win32;

/// An object on the process heap, through the DLL's imports `I`.
type Object<T, I> = Box<T, ProcessHeap<I>>;

fn empty<T, I: Imports>() -> Vec<T, ProcessHeap<I>> {
    Vec::new_in(ProcessHeap::new())
}

/// A place of the table.
struct Slot<T, I: Imports> {
    /// How many objects it has had; 0 for none yet.
    generation: u32,
    place: Place<T, I>,
}

#[derive(Default)]
enum Place<T, I: Imports> {
    #[default]
    Free,
    Here(Object<T, I>),
    /// A call has it out.
    Lent,
    /// As `Lent`, and the program has closed it.
    Closing,
}

/// Why there is no object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// It is closed, or never was.
    Closed,
    /// Another call has it out.
    Lent,
}

impl From<Gone> for Win32 {
    fn from(_: Gone) -> Win32 {
        Win32::INVALID_HANDLE
    }
}

type Table<T, I> = Vec<Slot<T, I>, ProcessHeap<I>>;

/// Objects of type `T` that the program reaches by handles of type `H`, on the
/// process heap through the DLL's imports `I`.
pub struct Slots<T, H, I: Imports> {
    /// None before the first object.
    slots: SpinLock<Option<Table<T, I>>>,
    /// The most objects at a time.
    most: usize,
    handle: PhantomData<fn(H) -> H>,
}

impl<T, H, I: Imports> fmt::Debug for Slots<T, H, I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Slots")
    }
}

/// The bits of a handle, 31 of them: 1, the place, how many objects the place has
/// had.
const PLACE_BITS: u32 = 16;
const GENERATIONS: u32 = 1 << (31 - 1 - PLACE_BITS);

impl<T, H: Key, I: Imports> Slots<T, H, I> {
    /// As many as a handle can tell.
    pub const MANY: usize = 1 << PLACE_BITS;

    pub const fn new(most: usize) -> Slots<T, H, I> {
        Slots { slots: SpinLock::new(None), most, handle: PhantomData }
    }

    fn handle_of(place: usize, generation: u32) -> H {
        H::from_wide(u64::from(generation << (1 + PLACE_BITS) | (place as u32) << 1 | 1))
    }

    /// The place of the live object that `h` names.
    fn find(slots: &mut [Slot<T, I>], h: H) -> Option<&mut Place<T, I>> {
        let n = u32::try_from(h.wide()).ok().filter(|n| n & 1 != 0)?;
        let slot = slots.get_mut((n >> 1) as usize % Self::MANY)?;
        let live = slot.generation == n >> (1 + PLACE_BITS) && !matches!(slot.place, Place::Free | Place::Closing);
        live.then_some(&mut slot.place)
    }

    /// Keep `object`; the object itself when there are too many, or no memory.
    pub fn insert(&self, object: T) -> Result<H, T> {
        let object = guest_common::try_box!(object, ProcessHeap::<I>::new())?;
        loop {
            let room = {
                let mut slots = self.slots.lock();
                let slots = slots.get_or_insert_with(empty);
                let free = slots.iter().position(|slot| matches!(slot.place, Place::Free));
                let place = free.unwrap_or(slots.len());
                if place >= self.most {
                    break;
                }
                if place == slots.len() && place < slots.capacity() {
                    slots.push(Slot { generation: 0, place: Place::Free });
                }
                if let Some(slot) = slots.get_mut(place) {
                    slot.generation = (slot.generation + 1) % GENERATIONS;
                    slot.generation += u32::from(slot.generation == 0);
                    slot.place = Place::Here(object);
                    return Ok(Self::handle_of(place, slot.generation));
                }
                slots.capacity()
            };
            // Made while the table is not locked.
            let mut larger = Vec::new_in(ProcessHeap::new());
            if larger.try_reserve_exact((2 * room).max(16)).is_err() {
                break;
            }
            let mut slots = self.slots.lock();
            let table = slots.get_or_insert_with(empty);
            if table.capacity() < larger.capacity() {
                larger.append(table);
                larger = replace(table, larger);
            }
            drop(slots);
            drop(larger);
        }
        Err(*object)
    }

    /// The place that a handle of this table names.
    pub fn place_of(h: H) -> usize {
        (h.wide() >> 1) as usize % Self::MANY
    }

    /// The handle of the object in the place `place`, live or closed since; `None`
    /// when it has had none.
    pub fn in_place(&self, place: usize) -> Option<H> {
        let slots = self.slots.lock();
        let slot = slots.as_ref()?.get(place)?;
        Some(Self::handle_of(place, slot.generation))
    }

    /// Look at the object, or change it: `f` is short and calls nothing that
    /// waits.
    pub fn with<R>(&self, h: H, f: impl FnOnce(&mut T) -> R) -> Result<R, Gone> {
        match Self::find(self.slots.lock().get_or_insert_with(empty), h) {
            Some(Place::Here(object)) => Ok(f(object)),
            Some(_) => Err(Gone::Lent),
            None => Err(Gone::Closed),
        }
    }

    /// Take the object out until the answer drops.
    pub fn lend(&self, h: H) -> Result<Lent<'_, T, H, I>, Gone> {
        let mut slots = self.slots.lock();
        let place = Self::find(slots.get_or_insert_with(empty), h).ok_or(Gone::Closed)?;
        match replace(place, Place::Lent) {
            Place::Here(object) => Ok(Lent { slots: self, h, object: Some(object) }),
            _ => Err(Gone::Lent),
        }
    }

    /// The handle names nothing any more. The object is the answer; `None` when a
    /// call has it out, which drops it when it is done.
    pub fn close(&self, h: H) -> Result<Option<Object<T, I>>, Gone> {
        let mut slots = self.slots.lock();
        let place = Self::find(slots.get_or_insert_with(empty), h).ok_or(Gone::Closed)?;
        match take(place) {
            Place::Here(object) => Ok(Some(object)),
            _ => {
                *place = Place::Closing;
                Ok(None)
            }
        }
    }
}

/// An object that is out of its place, until this drops.
#[must_use = "the object goes back when this drops"]
pub struct Lent<'a, T, H: Key, I: Imports> {
    slots: &'a Slots<T, H, I>,
    h: H,
    /// There until the drop.
    object: Option<Object<T, I>>,
}

impl<T, H: Key, I: Imports> Lent<'_, T, H, I> {
    /// Has the program closed the handle meanwhile?
    pub fn is_closed(&self) -> bool {
        let slots = self.slots.slots.lock();
        let slot = slots.as_ref().and_then(|slots| slots.get(Slots::<T, H, I>::place_of(self.h)));
        slot.is_some_and(|slot| matches!(slot.place, Place::Closing))
    }
}

impl<T, H: Key, I: Imports> Deref for Lent<'_, T, H, I> {
    type Target = T;
    fn deref(&self) -> &T {
        self.object.as_ref().expect("the object is out")
    }
}

impl<T, H: Key, I: Imports> DerefMut for Lent<'_, T, H, I> {
    fn deref_mut(&mut self) -> &mut T {
        self.object.as_mut().expect("the object is out")
    }
}

impl<T, H: Key, I: Imports> Drop for Lent<'_, T, H, I> {
    fn drop(&mut self) {
        // The place is this call's until now, closed or not. An object that is
        // closed drops with `self`, the table no longer locked.
        let mut slots = self.slots.slots.lock();
        let Some(slot) = slots.as_mut().and_then(|slots| slots.get_mut(Slots::<T, H, I>::place_of(self.h))) else {
            return;
        };
        let place = &mut slot.place;
        *place = match take(place) {
            Place::Closing => Place::Free,
            _ => self.object.take().map_or(Place::Free, Place::Here),
        };
    }
}
