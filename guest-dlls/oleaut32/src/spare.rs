//! The global allocator, which zune-jpeg alone uses (D1490, `cargo xtask
//! check-lints`), over the process heap, with memory put by for it.
//!
//! The decoder answers when there is no memory for an image or its rows. A few
//! small blocks, the state of a scan and its tables, it cannot do without, and
//! the process would end. So there is a block for each file that is read, taken
//! before the decoder begins. When the heap has no small block, one lies in
//! there: to free it for the heap would not do, which keeps what was freed for
//! blocks of the same size.

use guest_common::ptr::GuestPtr;
use guest_common::sync::SpinLock;

use crate::imports as k;

/// The largest block that the decoder cannot do without has 6,568 bytes.
const SMALL: usize = 8 << 10;
/// The places for one in a [`Reserve`]. The decoder has fewer than 20 at once.
const PLACES: usize = u32::BITS as usize;

/// Memory that is put by.
struct Reserve {
    block: k::HeapBlock,
    /// The places that are taken, a bit for each.
    taken: u32,
    /// The file that it was made for is still read.
    reading: bool,
}

impl Reserve {
    fn start(&self) -> GuestPtr<u8> {
        GuestPtr::new(self.block.addr()) // raw-address: what a HeapBlock has
    }

    /// A free place, which is taken from now on.
    fn take(&mut self) -> Option<GuestPtr<u8>> {
        let place = self.taken.trailing_ones() as usize;
        if place == PLACES {
            return None;
        }
        self.taken |= 1 << place;
        Some(self.start().add(place * SMALL))
    }

    /// The place at `at`, if it is one of these.
    fn place(&self, at: GuestPtr<u8>) -> Option<usize> {
        (0..PLACES).find(|&place| self.start().add(place * SMALL) == at)
    }
}

/// The reserves of the files that are read now. When there are more, the others
/// use these.
static RESERVES: SpinLock<[Option<Reserve>; 8]> = SpinLock::new([const { None }; 8]);

/// Change one reserve. It goes when its file is read and nothing lies in it, and
/// is freed after the lock.
fn change(find: impl Fn(&Reserve) -> bool, change: impl FnOnce(&mut Reserve)) -> bool {
    let (found, gone) = RESERVES.with(|all| {
        let Some(slot) = all.iter_mut().find(|r| r.as_ref().is_some_and(&find)) else { return (false, None) };
        if let Some(reserve) = slot {
            change(reserve);
        }
        (true, slot.take_if(|r| !r.reading && r.taken == 0))
    });
    drop(gone);
    found
}

/// Memory is put by for as long as this lives, while a file is read.
#[must_use]
pub struct Spare(Option<GuestPtr<u8>>);

impl Spare {
    pub fn new() -> Option<Spare> {
        let block = k::HeapBlock::new((SMALL * PLACES) as u64)?;
        let reserve = Reserve { block, taken: 0, reading: true };
        let start = reserve.start();
        let mut reserve = Some(reserve);
        RESERVES.with(|all| {
            if let Some(slot) = all.iter_mut().find(|r| r.is_none()) {
                *slot = reserve.take();
            }
        });
        Some(Spare(reserve.is_none().then_some(start)))
    }
}

impl Drop for Spare {
    fn drop(&mut self) {
        if let Some(start) = self.0 {
            change(|r| r.start() == start, |r| r.reading = false);
        }
    }
}

/// A block of the process heap, or, if it is small, of a reserve. Only the decoder
/// gets one here: this file's `ProcessHeap`, below, is no other than the global
/// allocator, which check-lints keeps everything else of this DLL from. What a
/// program is given, and frees itself, comes from the `ProcessHeap` and `HeapBlock`
/// of `imports.rs`, so no place of a reserve is ever a program's.
fn allocate(_heap: u64, flags: u32, size: u64) -> u64 {
    match k::HeapBlock::with_flags(flags, size) {
        Some(block) => block.into_raw(),
        // The decoder asks for no flags.
        None if size <= SMALL as u64 && flags == 0 => {
            let place = RESERVES.with(|all| all.iter_mut().flatten().find_map(Reserve::take));
            place.map_or(0, |p| p.addr()) // raw-address: process_heap! passes numbers
        }
        None => 0,
    }
}

fn free(_heap: u64, _flags: u32, block: u64) {
    let at = GuestPtr::new(block); // raw-address: as above
    let of = |r: &Reserve| r.place(at);
    let given_back = change(|r| of(r).is_some(), |r| r.taken &= !of(r).map_or(0, |place| 1 << place));
    if !given_back {
        drop(k::HeapBlock::from_raw(block));
    }
}

guest_common::process_heap!(allocate, free);

#[global_allocator]
static DECODER: ProcessHeap = ProcessHeap::new();
