//! The 32-bit values of dispatchable handles (D1166): [`Handles`] for the
//! process.
//!
//! The driver's instances, physical devices, devices, queues and command
//! buffers are addresses of its own objects, above 4 GiB. A 32-bit program
//! gets a value of ours instead: a slot's number with the slot's generation
//! above it, so a value used after its object was freed is refused rather
//! than taken for the slot's next object.
//!
//! Every recorded command looks its command buffer up ([`Table::to_driver`]):
//! that takes no lock. Making and forgetting values does.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering, fence};
use std::sync::{Mutex, OnceLock, PoisonError};

use nt_types::vulkan::Dispatch;

use crate::dispatch::HandleMap;
use crate::x86::Handles;

/// The slots, made a chunk at a time.
const CHUNK: usize = 4096;
const CHUNKS: usize = 512;
/// A value is `generation << 24 | (slot + 1) << 3`: a multiple of 8, as a
/// pointer to an object is, never 0, and below 2 GiB.
const SLOT_SHIFT: u32 = 3;
const GENERATION_SHIFT: u32 = 24;
const GENERATIONS: u32 = 0x7E;

/// Freed slots wait this long in the queue, so that a value lives on as an
/// unknown one for a while after its object.
const RESTING: usize = 1024;

/// An object: its kind (`Dispatch as u8`) and the driver's handle. A command
/// pool is `Dispatch::Global`: a node of the tree only, under a number that
/// [`crate::x86::call`] makes from its device and its handle (D1164). The
/// program has the pool's own 64-bit handle.
type Key = (u8, u64);

#[derive(Debug, Default)]
struct Slot {
    /// `value << 8 | kind`, 0 for a free slot.
    tag: AtomicU64,
    handle: AtomicU64,
}

#[derive(Debug, Default)]
struct Tree {
    /// Each live object: its value (0 for a pool) and its parent.
    nodes: HandleMap<Key, (u32, Key)>,
    children: HandleMap<Key, HashSet<Key>>,
    /// Freed slots with the generation of their next value, oldest first.
    free: VecDeque<(u32, u32)>,
    /// The slots used so far.
    used: u32,
}

/// The process's table.
#[derive(Debug)]
pub struct Table {
    chunks: [OnceLock<Box<[Slot]>>; CHUNKS],
    tree: Mutex<Tree>,
}

impl Default for Table {
    fn default() -> Table {
        Table { chunks: [const { OnceLock::new() }; CHUNKS], tree: Mutex::default() }
    }
}

/// The kind an object of `kind` comes from.
fn parent_kind(kind: Dispatch) -> Dispatch {
    match kind {
        Dispatch::Instance | Dispatch::PhysicalDevice => Dispatch::Instance,
        Dispatch::Device => Dispatch::PhysicalDevice,
        Dispatch::Queue | Dispatch::Global => Dispatch::Device,
        Dispatch::CommandBuffer => Dispatch::Global,
    }
}

fn tag(kind: Dispatch, value: u32) -> u64 {
    u64::from(value) << 8 | kind as u64
}

fn slot_of(value: u32) -> Option<usize> {
    (((value & ((1 << GENERATION_SHIFT) - 1)) >> SLOT_SHIFT) as usize).checked_sub(1)
}

impl Table {
    pub fn new() -> Table {
        Table::default()
    }

    /// Slot `i`, if its chunk exists.
    fn slot(&self, i: usize) -> Option<&Slot> {
        Some(&self.chunks.get(i / CHUNK)?.get()?[i % CHUNK])
    }

    /// A free slot, taken, and its generation.
    fn take(&self, tree: &mut Tree) -> Option<(u32, u32)> {
        if tree.free.len() <= RESTING && (tree.used as usize) < CHUNK * CHUNKS - 1 {
            let i = tree.used;
            tree.used += 1;
            self.chunks[i as usize / CHUNK].get_or_init(|| (0..CHUNK).map(|_| Slot::default()).collect());
            return Some((i, 1));
        }
        tree.free.pop_front()
    }

    /// `key` and everything that came from it leaves the table.
    fn remove(&self, tree: &mut Tree, key: Key) {
        let mut left = vec![key];
        while let Some(key) = left.pop() {
            left.extend(tree.children.remove(&key).into_iter().flatten());
            let Some((value, parent)) = tree.nodes.remove(&key) else { continue };
            if let Some(siblings) = tree.children.get_mut(&parent) {
                siblings.remove(&key);
            }
            if let Some(i) = slot_of(value)
                && let Some(slot) = self.slot(i)
            {
                slot.tag.store(0, Ordering::Release);
                let generation = (value >> GENERATION_SHIFT) % GENERATIONS + 1;
                tree.free.push_back((i as u32, generation));
            }
        }
    }
}

impl Handles for Table {
    fn to_driver(&self, kind: Dispatch, value: u32) -> Option<u64> {
        let slot = self.slot(slot_of(value)?)?;
        let want = tag(kind, value);
        if slot.tag.load(Ordering::Acquire) != want {
            return None;
        }
        let handle = slot.handle.load(Ordering::Acquire);
        // The slot changed hands meanwhile if its tag did: `remove` clears
        // the tag before `to_program` stores another handle.
        fence(Ordering::Acquire);
        (slot.tag.load(Ordering::Relaxed) == want).then_some(handle)
    }

    fn to_program(&self, kind: Dispatch, handle: u64, parent: u64) -> Option<u32> {
        let (key, parent) = ((kind as u8, handle), (parent_kind(kind) as u8, parent));
        let mut tree = self.tree.lock().unwrap_or_else(PoisonError::into_inner);
        match tree.nodes.get(&key) {
            Some(&(value, p)) if p == parent => return Some(value),
            // An object of the driver's at a freed one's address, whose
            // free the program did not make.
            Some(_) => self.remove(&mut tree, key),
            None => {}
        }
        let value = if kind == Dispatch::Global {
            0
        } else {
            let (i, generation) = self.take(&mut tree)?;
            let value = generation << GENERATION_SHIFT | (i + 1) << SLOT_SHIFT;
            let slot = self.slot(i as usize)?;
            slot.handle.store(handle, Ordering::Release);
            slot.tag.store(tag(kind, value), Ordering::Release);
            value
        };
        tree.nodes.insert(key, (value, parent));
        if kind != Dispatch::Instance {
            tree.children.entry(parent).or_default().insert(key);
        }
        Some(value)
    }

    fn forget(&self, kind: Dispatch, handle: u64) {
        let mut tree = self.tree.lock().unwrap_or_else(PoisonError::into_inner);
        self.remove(&mut tree, (kind as u8, handle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Dispatch::{CommandBuffer, Device, Global, Instance, PhysicalDevice, Queue};

    const HIGH: u64 = 0x7F00_0000_0000;

    /// An instance, a physical device, a device, a queue, a pool and two of
    /// its command buffers: the values of all but the pool.
    fn tree(t: &Table) -> [(Dispatch, u64, u32); 6] {
        let v = |kind, handle, parent| (kind, HIGH + handle, t.to_program(kind, HIGH + handle, parent).unwrap());
        let i = v(Instance, 0x10, 0);
        let p = v(PhysicalDevice, 0x20, i.1);
        let d = v(Device, 0x30, p.1);
        let q = v(Queue, 0x40, d.1);
        // A pool's handle may equal an object's address.
        assert_eq!(t.to_program(Global, d.1, d.1), Some(0));
        let c = v(CommandBuffer, 0x50, d.1);
        let e = v(CommandBuffer, 0x60, d.1);
        [i, p, d, q, c, e]
    }

    #[test]
    fn values_lead_back_to_their_handles() {
        let t = Table::new();
        let all = tree(&t);
        for &(kind, handle, value) in &all {
            assert!(value != 0 && value.is_multiple_of(8) && value < 0x8000_0000, "{value:#x}");
            assert_eq!(t.to_driver(kind, value), Some(handle));
            assert_eq!(t.nodes().get(&(kind as u8, handle)).map(|n| n.0), Some(value));
        }
        let (_, handle, value) = all[4];
        assert_eq!(t.to_program(CommandBuffer, handle, all[2].1), Some(value), "the same until it is forgotten");
        assert_eq!(t.to_driver(Queue, value), None, "another kind");
        for bad in [0, 1, value + 1, value + 0x1000, u32::MAX] {
            assert_eq!(t.to_driver(CommandBuffer, bad), None, "{bad:#x}");
        }
    }

    impl Table {
        fn nodes(&self) -> HandleMap<Key, (u32, Key)> {
            self.tree.lock().unwrap().nodes.clone()
        }
    }

    /// Forgetting a node forgets what is under it, at every depth.
    #[test]
    fn what_came_from_a_forgotten_handle_goes_with_it() {
        let live = |t: &Table, all: &[(Dispatch, u64, u32)]| -> Vec<bool> {
            all.iter().map(|&(k, _, v)| t.to_driver(k, v).is_some()).collect()
        };
        let t = Table::new();
        let all = tree(&t);
        t.forget(CommandBuffer, all[4].1);
        assert_eq!(live(&t, &all), [true, true, true, true, false, true]);
        t.forget(Global, all[2].1);
        assert_eq!(live(&t, &all), [true, true, true, true, false, false], "the pool's, not the device's");
        assert_eq!(t.to_program(Global, all[2].1, all[2].1), Some(0));
        let c = t.to_program(CommandBuffer, all[4].1, all[2].1).unwrap();
        t.forget(PhysicalDevice, all[1].1);
        assert_eq!(live(&t, &all), [true, false, false, false, false, false]);
        assert_eq!(t.to_driver(CommandBuffer, c), None);
        t.forget(Instance, all[0].1);
        assert_eq!(live(&t, &all), [false; 6]);
        assert!(t.nodes().is_empty() && t.tree.lock().unwrap().children.values().all(HashSet::is_empty));
        // Forgetting what is not there changes nothing.
        t.forget(Device, 5);
    }

    /// The driver gives a freed object's address to the next one: it gets a
    /// value and a parent of its own.
    #[test]
    fn a_reused_address_is_a_new_object() {
        let t = Table::new();
        let old = t.to_program(CommandBuffer, HIGH, 1).unwrap();
        t.forget(CommandBuffer, HIGH);
        let new = t.to_program(CommandBuffer, HIGH, 2).unwrap();
        assert_ne!(old, new);
        assert_eq!((t.to_driver(CommandBuffer, old), t.to_driver(CommandBuffer, new)), (None, Some(HIGH)));
        t.forget(Global, 1);
        assert_eq!(t.to_driver(CommandBuffer, new), Some(HIGH), "not the old one's parent");
        // Without the free, as when another pool's death freed it.
        let third = t.to_program(CommandBuffer, HIGH, 3).unwrap();
        t.forget(Global, 2);
        assert_eq!((t.to_driver(CommandBuffer, new), t.to_driver(CommandBuffer, third)), (None, Some(HIGH)));
    }

    /// Slots are used again, with another generation, once none is left.
    #[test]
    fn slots_come_back() {
        let t = Table::new();
        let all = CHUNK * CHUNKS - 1;
        let first = t.to_program(Queue, 1, 9).unwrap();
        for i in 1..all as u64 {
            assert!(t.to_program(Queue, i + 1, 9).is_some());
        }
        assert_eq!(t.to_program(Queue, u64::MAX, 9), None, "none left");
        t.forget(Queue, 1);
        let again = t.to_program(Queue, u64::MAX, 9).unwrap();
        assert_eq!((again ^ first) & 0xFF_FFFF, 0, "the same slot");
        assert_eq!((t.to_driver(Queue, first), t.to_driver(Queue, again)), (None, Some(u64::MAX)));
    }

    /// Lookups race with the slot's reuse and never see another's handle.
    #[test]
    fn lookups_need_no_lock() {
        let t = Table::new();
        let keep = t.to_program(CommandBuffer, 7, 1).unwrap();
        std::thread::scope(|s| {
            for n in 0..4u64 {
                let t = &t;
                s.spawn(move || {
                    for i in 0..5000u64 {
                        let h = HIGH + (n << 32) + i;
                        let v = t.to_program(CommandBuffer, h, n + 10).unwrap();
                        assert_eq!(t.to_driver(CommandBuffer, v), Some(h));
                        assert_eq!(t.to_driver(CommandBuffer, keep), Some(7));
                        t.forget(CommandBuffer, h);
                        assert_eq!(t.to_driver(CommandBuffer, v), None);
                    }
                });
            }
        });
    }
}
