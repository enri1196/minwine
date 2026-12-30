//! The vectored exception handlers and the vectored continue handlers (M7,
//! D77, D1431).
//!
//! An exception goes through its list one handler at a time: the next one is the
//! one that follows in the list as it is then. So a handler that has been taken
//! out is not called any more, for its DLL may be gone, and one that was put at
//! the end is (native runs A48 and A49). No lock is held while one runs, nor is
//! memory of the heap taken or freed: the exception may have come out of the heap.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use nt_types::abi::disposition as disp;

use crate::except::{ExceptionFilter, ExceptionPointers};
use crate::heap::HeapBlock;
use crate::ptr::{FnPtr, GuestPtr};
use crate::sync::RwLock;

/// A handler in its list: a block of the heap, whose address the program has as its
/// handle.
#[repr(C)]
pub struct Entry {
    next: GuestPtr<Entry>,
    /// Its place in the order of the calls, which no other one of the list ever has.
    place: i64,
    handler: FnPtr<ExceptionFilter>,
}

/// The entries, by their places.
struct Entries {
    first: GuestPtr<Entry>,
    /// The places given out so far at the front and at the end.
    front: i64,
    end: i64,
}

impl Entries {
    /// Where the pointer to the first entry with `which` is, or the one that ends the list.
    fn link(&mut self, which: impl Fn(GuestPtr<Entry>) -> bool) -> GuestPtr<GuestPtr<Entry>> {
        let mut link = GuestPtr::of(&mut self.first);
        loop {
            let e = link.read();
            if e.is_null() || which(e) {
                return link;
            }
            link = field!(e, Entry.next);
        }
    }

    fn add(&mut self, block: HeapBlock, first: bool) -> GuestPtr<Entry> {
        let place = if first {
            self.front -= 1;
            self.front
        } else {
            self.end += 1;
            self.end
        };
        let link = if first { GuestPtr::of(&mut self.first) } else { self.link(|_| false) };
        let e = block.into_ptr::<Entry>();
        field!(e, Entry.place).write(place);
        field!(e, Entry.next).write(link.read());
        link.write(e);
        e
    }

    fn take(&mut self, handle: GuestPtr<Entry>) -> Option<HeapBlock> {
        let link = self.link(|e| e == handle);
        let e = link.read();
        if !e.is_null() {
            link.write(field!(e, Entry.next).read());
        }
        HeapBlock::from_ptr(e)
    }

    /// The first handler behind `place`, and its place.
    fn after(&self, place: i64) -> Option<(i64, FnPtr<ExceptionFilter>)> {
        let mut e = self.first;
        while !e.is_null() {
            let at = field!(e, Entry.place).read();
            if at > place {
                return Some((at, field!(e, Entry.handler).read()));
            }
            e = field!(e, Entry.next).read();
        }
        None
    }
}

struct List {
    /// How many there are, for the exceptions that nobody watches.
    count: AtomicU32,
    entries: RwLock<Entries>,
}

static EXCEPTION: List = List::new();
static CONTINUE: List = List::new();

impl List {
    const fn new() -> List {
        List { count: AtomicU32::new(0), entries: RwLock::new(Entries { first: GuestPtr::null(), front: 0, end: 0 }) }
    }

    /// The new handler's handle; NULL without memory. One that is NULL gets a handle too
    /// (run A48), and is never called.
    fn add(&self, first: u32, handler: FnPtr<ExceptionFilter>) -> GuestPtr<Entry> {
        let Some(block) = HeapBlock::new(size_of::<Entry>() as u64) else { return GuestPtr::null() };
        field!(block.start::<Entry>(), Entry.handler).write(handler);
        let handle = self.entries.write().add(block, first != 0);
        self.count.fetch_add(1, Ordering::Release);
        handle
    }

    /// Take the handler out: 1, or 0 if the list has no such handle. It may still run on
    /// another thread, as on Windows (run A48).
    fn remove(&self, handle: GuestPtr<Entry>) -> u32 {
        // The lock is let go before the block is freed.
        let block = if handle.is_null() { None } else { self.entries.write().take(handle) };
        if block.is_some() {
            self.count.fetch_sub(1, Ordering::Release);
        }
        block.is_some().into()
    }

    /// Call the handlers in order until one returns `EXCEPTION_CONTINUE_EXECUTION`: true if
    /// one did.
    #[inline(always)]
    fn call(&self, e: ExceptionPointers) -> bool {
        self.count.load(Ordering::Acquire) != 0 && self.call_each(e)
    }

    #[inline(never)]
    fn call_each(&self, mut e: ExceptionPointers) -> bool {
        let e = GuestPtr::of(&mut e);
        let mut place = i64::MIN;
        loop {
            let next = self.entries.read().after(place);
            let Some((at, handler)) = next else { return false };
            place = at;
            if handler.get().is_some_and(|h| h.call((e,)) == disp::FILTER_CONTINUE_EXECUTION) {
                return true;
            }
        }
    }
}

/// Is there a vectored exception handler?
pub(crate) fn any() -> bool {
    EXCEPTION.count.load(Ordering::Acquire) != 0
}

/// Ask the vectored exception handlers: true if one continues execution, and then the
/// continue handlers have been called too.
#[inline(always)]
pub(crate) fn handled(e: ExceptionPointers) -> bool {
    let handled = EXCEPTION.call(e);
    if handled {
        continued(e);
    }
    handled
}

/// Tell the vectored continue handlers that the program goes on after the exception.
#[inline(always)]
pub(crate) fn continued(e: ExceptionPointers) {
    CONTINUE.call(e);
}

/// `PVOID RtlAddVectoredExceptionHandler(ULONG First, PVECTORED_EXCEPTION_HANDLER Handler)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddVectoredExceptionHandler(first: u32, handler: FnPtr<ExceptionFilter>) -> GuestPtr<Entry> {
    EXCEPTION.add(first, handler)
}

/// `ULONG RtlRemoveVectoredExceptionHandler(PVOID Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveVectoredExceptionHandler(handle: GuestPtr<Entry>) -> u32 {
    EXCEPTION.remove(handle)
}

/// `PVOID RtlAddVectoredContinueHandler(ULONG First, PVECTORED_EXCEPTION_HANDLER Handler)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddVectoredContinueHandler(first: u32, handler: FnPtr<ExceptionFilter>) -> GuestPtr<Entry> {
    CONTINUE.add(first, handler)
}

/// `ULONG RtlRemoveVectoredContinueHandler(PVOID Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveVectoredContinueHandler(handle: GuestPtr<Entry>) -> u32 {
    CONTINUE.remove(handle)
}
