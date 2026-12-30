//! The process's memory as `rtl`'s containers use it (D1275), and who owns what they
//! take while a call still runs (D1430).

use core::cell::Cell;

use guest_common::handle::Handle;
use nt_types::NtStatus;
use rtl::mem::{Heap, Pages, list};

use crate::copies::{Things, none, push};
use crate::heap::{HeapBlock, VirtualRegion};
use crate::ptr::{self, Building, GuestPtr};
use crate::stubs;
use crate::sync::{RtlAcquireSRWLockExclusive, RtlReleaseSRWLockExclusive, SrwLock};

/// This process. A bad address faults here, as in Windows' functions.
pub(crate) struct Guest;

/// `rtl`'s [`Memory`] for a type that stands for this process; `$read` is called with
/// it before each read of a word that may be a link.
macro_rules! this_process {
    ($type:ty) => {
        $crate::mem::this_process!($type, |_| ());
    };
    ($type:ty, $read:expr) => {
        impl rtl::mem::Memory for $type {
            type Ptr = nt_types::Ptr; // raw-address: `Memory`'s name for this width

            fn read_u8(&self, at: u64) -> u8 {
                $crate::ptr::read_u8(at)
            }
            fn read_u16(&self, at: u64) -> u16 {
                $crate::ptr::read_u16(at)
            }
            fn read_u32(&self, at: u64) -> u32 {
                let read: fn(&Self) = $read;
                read(self);
                $crate::ptr::read_u32(at)
            }
            fn read_u64(&self, at: u64) -> u64 {
                let read: fn(&Self) = $read;
                read(self);
                $crate::ptr::read_u64(at)
            }
            fn write_u8(&mut self, at: u64, v: u8) {
                $crate::ptr::write_u8(at, v)
            }
            fn write_u16(&mut self, at: u64, v: u16) {
                $crate::ptr::write_u16(at, v)
            }
            fn write_u32(&mut self, at: u64, v: u32) {
                $crate::ptr::write_u32(at, v)
            }
            fn write_u64(&mut self, at: u64, v: u64) {
                $crate::ptr::write_u64(at, v)
            }
            fn copy(&mut self, dst: u64, src: u64, len: u64) {
                $crate::ptr::copy(dst, src, len)
            }
            fn fill(&mut self, at: u64, len: u64, byte: u8) {
                $crate::ptr::fill(at, len, byte)
            }
        }
    };
}
pub(crate) use this_process;

this_process!(Guest);

impl Heap for Guest {
    fn allocate(&mut self, len: u64) -> u64 {
        zeroed(len).map_or(0, HeapBlock::into_raw)
    }
    fn free(&mut self, at: u64) {
        drop(HeapBlock::from_raw(at));
    }
}

impl Pages for Guest {
    fn map(&mut self, len: u64) -> u64 {
        pages(len).map_or(0, VirtualRegion::into_raw)
    }
    fn unmap(&mut self, at: u64) {
        drop(VirtualRegion::from_raw(at));
    }
    fn pin(&mut self, at: u64, len: u64, on: bool) -> NtStatus {
        pin(at, len, on)
    }
}

/// `len` zeroed bytes of the process heap. A length that is no size is none: on x86 the
/// allocation would take its low half.
fn zeroed(len: u64) -> Option<HeapBlock> {
    usize::try_from(len).ok().and_then(|_| HeapBlock::new_zeroed(len))
}

fn pages(len: u64) -> Option<VirtualRegion> {
    usize::try_from(len).ok().and_then(|_| VirtualRegion::commit(len).ok())
}

/// Keep the pages at `at` in memory, or let them go.
fn pin(at: u64, len: u64, on: bool) -> NtStatus {
    /// `MAP_PROCESS`: this process's working set.
    const MAP_PROCESS: u32 = 1;
    let mut base = GuestPtr::new(at); // raw-address: `rtl` has numbers
    let mut size = len as usize;
    let (base, size) = (GuestPtr::of(&mut base), GuestPtr::of(&mut size));
    if on {
        stubs::NtLockVirtualMemory(Handle::CURRENT_PROCESS, base, size, MAP_PROCESS)
    } else {
        stubs::NtUnlockVirtualMemory(Handle::CURRENT_PROCESS, base, size, MAP_PROCESS)
    }
}

// ------------------------------------------------------- memory of a call that may fault

/// Memory that a function of `rtl`'s has taken: it is named by numbers there.
enum Taken {
    Block(HeapBlock),
    Pages(VirtualRegion),
}

impl Taken {
    fn addr(&self) -> u64 {
        match self {
            Taken::Block(block) => block.addr(),   // raw-address: `Memory` has numbers
            Taken::Pages(region) => region.addr(), // raw-address: `Memory` has numbers
        }
    }
}

/// This process for a function that makes something: until the program has it, the call
/// owns what the function took.
pub(crate) struct Making<'a, 'b>(&'a mut Building<'b, Things<Taken>>);

this_process!(Making<'_, '_>);

impl Making<'_, '_> {
    /// The address of `new`, which the call owns now; 0 for none.
    fn own(&mut self, new: Option<Taken>) -> u64 {
        let Some(new) = new else { return 0 };
        let at = new.addr(); // raw-address: `Memory` has numbers
        if self.0.change(|all| push(all, new)).is_ok() { at } else { 0 }
    }

    /// What it took at `at` is gone.
    fn give_back(&mut self, at: u64) {
        self.0.change(|all| {
            let found = all.iter().position(|taken| taken.addr() == at); // raw-address: `Memory` has numbers
            if let Some(i) = found {
                all.swap_remove(i);
            }
        });
    }
}

impl Heap for Making<'_, '_> {
    fn allocate(&mut self, len: u64) -> u64 {
        self.own(zeroed(len).map(Taken::Block))
    }
    fn free(&mut self, at: u64) {
        self.give_back(at);
    }
}

impl Pages for Making<'_, '_> {
    fn map(&mut self, len: u64) -> u64 {
        self.own(pages(len).map(Taken::Pages))
    }
    fn unmap(&mut self, at: u64) {
        self.give_back(at);
    }
    fn pin(&mut self, at: u64, len: u64, on: bool) -> NtStatus {
        pin(at, len, on)
    }
}

/// Run `f` with the heap. What it has not freed, because of a fault or not, is freed.
pub(crate) fn with_heap<R>(f: impl FnOnce(&mut Making) -> R) -> R {
    let (all, result) = ptr::building(none(), |all| f(&mut Making(all)));
    drop(all);
    result
}

/// `make` something out of memory of its own, and give it to the program. If it faults, or
/// answers an error, all that it took and did not free is freed.
pub(crate) fn making<R, E>(make: impl FnOnce(&mut Making) -> Result<R, E>) -> Result<R, E> {
    let (all, made) = ptr::building(none(), |all| make(&mut Making(all)));
    if made.is_ok() {
        for taken in all {
            match taken {
                Taken::Block(block) => _ = block.into_raw(),
                Taken::Pages(region) => _ = region.into_raw(),
            }
        }
    }
    made
}

// ------------------------------------------------------- locks

/// An SRW lock that this thread holds alone.
struct Held(GuestPtr<SrwLock>);

impl Held {
    fn new(lock: GuestPtr<SrwLock>) -> Held {
        RtlAcquireSRWLockExclusive(lock);
        Held(lock)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        RtlReleaseSRWLockExclusive(self.0);
    }
}

/// Run `f` with the lock at `lock` held. A fault in `f` gives it back.
pub(crate) fn locked<R>(lock: GuestPtr<SrwLock>, f: impl FnOnce() -> R) -> R {
    let (held, result) = ptr::keeping(Held::new(lock), |_| f());
    drop(held);
    result
}

/// What a call under a lock may take, and what it has given back (D1427): the lock is let
/// go before any of it is.
#[derive(Default)]
struct Stock {
    block: Option<(HeapBlock, u64)>,
    region: Option<(VirtualRegion, u64)>,
    /// What was asked for and is not there: its length, and whether it is pages.
    lacks: Option<(u64, bool)>,
    /// The blocks given back: each has the address of the next one at its start.
    freed: GuestPtr<Freed>,
    unmapped: Option<VirtualRegion>,
}

/// A block of the heap that waits to be freed.
#[repr(transparent)]
struct Freed(GuestPtr<Freed>);

impl Drop for Stock {
    fn drop(&mut self) {
        while let Some(block) = HeapBlock::from_ptr(self.freed) {
            self.freed = self.freed.cast::<GuestPtr<Freed>>().read();
            drop(block);
        }
    }
}

impl Stock {
    /// Get what is lacking. False if nothing is, or if it cannot be had.
    fn refill(&mut self) -> bool {
        let Some((len, is_pages)) = self.lacks.take() else { return false };
        if is_pages {
            self.region = pages(len).map(|region| (region, len));
            self.region.is_some()
        } else {
            self.block = zeroed(len).map(|block| (block, len));
            self.block.is_some()
        }
    }

    fn block(&mut self, len: u64) -> u64 {
        match self.block.take_if(|(_, room)| *room == len) {
            Some((block, _)) => block.into_raw(),
            None => {
                self.lacks = Some((len, false));
                0
            }
        }
    }

    fn region(&mut self, len: u64) -> u64 {
        match self.region.take_if(|(_, room)| *room == len) {
            Some((region, _)) => region.into_raw(),
            None => {
                self.lacks = Some((len, true));
                0
            }
        }
    }

    fn free(&mut self, at: u64) {
        let block = GuestPtr::<Freed>::new(at); // raw-address: `Memory` has numbers
        if !block.is_null() {
            block.cast::<GuestPtr<Freed>>().write(self.freed);
            self.freed = block;
        }
    }
}

/// This process for a function that runs under a lock.
pub(crate) struct Stocked<'a, 'b>(&'a mut Building<'b, (Held, Stock)>);

this_process!(Stocked<'_, '_>);

impl Heap for Stocked<'_, '_> {
    fn allocate(&mut self, len: u64) -> u64 {
        self.0.change(|(_, stock)| stock.block(len))
    }
    fn free(&mut self, at: u64) {
        self.0.change(|(_, stock)| stock.free(at));
    }
}

impl Pages for Stocked<'_, '_> {
    fn map(&mut self, len: u64) -> u64 {
        self.0.change(|(_, stock)| stock.region(len))
    }
    /// One region in a call: `rtl` takes back only the one that it has just mapped.
    fn unmap(&mut self, at: u64) {
        self.0.change(|(_, stock)| stock.unmapped = VirtualRegion::from_raw(at));
    }
    /// The one NT call under a lock: a zone's pages cannot come or go while they are
    /// pinned.
    fn pin(&mut self, at: u64, len: u64, on: bool) -> NtStatus {
        pin(at, len, on)
    }
}

/// [`locked`] for an `f` that takes memory or gives some back. If `f` lacks some, it answers
/// that there is none, and runs again when it is there.
pub(crate) fn locked_with_memory<R>(lock: GuestPtr<SrwLock>, mut f: impl FnMut(&mut Stocked) -> R) -> R {
    let mut stock = Stock::default();
    loop {
        let ((held, used), result) = ptr::building((Held::new(lock), stock), |both| f(&mut Stocked(both)));
        drop(held);
        stock = used;
        if !stock.refill() {
            return result;
        }
    }
}

// ------------------------------------------------------- links

/// The process's memory for a walk along links that the program can break: a walk that
/// never ends ends the process, as Windows does when it finds a broken link.
pub(crate) struct Links {
    left: Cell<u32>,
    code: u32,
}

/// `FAST_FAIL_CORRUPT_LIST_ENTRY` (winnt.h).
pub(crate) const CORRUPT_LIST: u32 = 3;
/// `FAST_FAIL_INVALID_BALANCED_TREE`.
pub(crate) const CORRUPT_TREE: u32 = 29;

impl Links {
    /// Links that go in a circle end the process with `code` after `most` reads: more
    /// than the structure needs for one call.
    pub(crate) fn new(code: u32, most: u32) -> Links {
        Links { left: Cell::new(most), code }
    }

    fn step(&self) {
        match self.left.get().checked_sub(1) {
            Some(left) => self.left.set(left),
            None => ptr::fast_fail(self.code),
        }
    }

    /// End the process unless `holds`.
    pub(crate) fn check(&self, holds: bool) {
        if !holds {
            ptr::fast_fail(self.code);
        }
    }
}

/// End the process unless the next entry behind `entry` in a list knows it, as
/// `InsertHeadList` does.
pub(crate) fn check_next(m: &Links, entry: u64) {
    if list::prev(m, list::next(m, entry)) != entry {
        ptr::fast_fail(CORRUPT_LIST);
    }
}

/// End the process unless the entry before `entry` knows it, as `InsertTailList` does.
pub(crate) fn check_last(m: &Links, entry: u64) {
    if list::next(m, list::prev(m, entry)) != entry {
        ptr::fast_fail(CORRUPT_LIST);
    }
}

/// End the process unless both neighbours of `entry` know it, as `RemoveEntryList` does.
pub(crate) fn check_entry(m: &Links, entry: u64) {
    check_next(m, entry);
    check_last(m, entry);
}

this_process!(Links, |links| links.step());

impl Heap for Links {
    fn allocate(&mut self, len: u64) -> u64 {
        Guest.allocate(len)
    }
    fn free(&mut self, at: u64) {
        Guest.free(at);
    }
}
