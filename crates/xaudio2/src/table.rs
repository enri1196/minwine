//! The tables of the process's engines, voices and effects: slots with a
//! generation, so the id of something that is gone finds nothing.

use alloc::vec::Vec;
use core::alloc::Allocator;

/// The most entries a table has (a slot number fits 16 bits).
pub const MAX_SLOTS: usize = 4096;

/// A slot and generation table over the allocator `A`: ids are `index + 1` in
/// the low 16 bits and a non-zero generation in the high 16.
#[derive(Debug)]
pub struct Table<T, A: Allocator> {
    /// `None` until the first insert: an empty `Vec` cannot be made in a
    /// `static`.
    slots: Option<Vec<Slot<T>, A>>,
    alloc: A,
}

#[derive(Debug)]
struct Slot<T> {
    generation: u16,
    value: Option<T>,
}

fn split(id: u32) -> Option<(usize, u16)> {
    let index = (id & 0xFFFF) as usize;
    let generation = (id >> 16) as u16;
    (index != 0 && generation != 0).then(|| (index - 1, generation))
}

fn join(index: usize, generation: u16) -> u32 {
    (index as u32 + 1) | u32::from(generation) << 16
}

impl<T, A: Allocator + Clone> Table<T, A> {
    pub const fn new_in(alloc: A) -> Table<T, A> {
        Table { slots: None, alloc }
    }

    fn all(&self) -> &[Slot<T>] {
        self.slots.as_deref().unwrap_or(&[])
    }

    /// `v` in a free slot and its id; `v` back when the table is full or
    /// there is no memory.
    pub fn insert(&mut self, v: T) -> Result<u32, T> {
        let slots = self.slots.get_or_insert_with(|| Vec::new_in(self.alloc.clone()));
        if let Some((i, slot)) = slots.iter_mut().enumerate().find(|(_, s)| s.value.is_none()) {
            slot.generation = slot.generation.wrapping_add(1).max(1);
            slot.value = Some(v);
            return Ok(join(i, slot.generation));
        }
        if slots.len() >= MAX_SLOTS || slots.try_reserve(1).is_err() {
            return Err(v);
        }
        slots.push(Slot { generation: 1, value: Some(v) });
        Ok(join(slots.len() - 1, 1))
    }

    pub fn get(&self, id: u32) -> Option<&T> {
        let (index, generation) = split(id)?;
        self.all().get(index).filter(|s| s.generation == generation)?.value.as_ref()
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        let (index, generation) = split(id)?;
        self.slots.as_mut()?.get_mut(index).filter(|s| s.generation == generation)?.value.as_mut()
    }

    pub fn remove(&mut self, id: u32) -> Option<T> {
        let (index, generation) = split(id)?;
        self.slots.as_mut()?.get_mut(index).filter(|s| s.generation == generation)?.value.take()
    }

    /// The entries with their ids, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.all().iter().enumerate().filter_map(|(i, s)| Some((join(i, s.generation), s.value.as_ref()?)))
    }

    /// The slots in use or used before: the bound of [`id_at`](Self::id_at).
    pub fn slots(&self) -> usize {
        self.all().len()
    }

    /// The id of the entry in slot `index`: for a walk that changes entries.
    pub fn id_at(&self, index: usize) -> Option<u32> {
        self.all().get(index).filter(|s| s.value.is_some()).map(|s| join(index, s.generation))
    }
}
