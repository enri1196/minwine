//! What the engine may read of the guest while it decodes tables (D165): the
//! thread's stack, any loaded image, and the record and context the handler
//! was given. A table that points elsewhere is bad metadata, not a fault.

use core::cell::Cell;
use core::marker::PhantomData;
use core::mem::size_of;

use crt::cxxeh::Mem;
use guest_common::field;
use guest_common::handle::HModule;
use guest_common::ptr::{GuestImage, GuestPtr, copy};
use nt_types::abi::{Context, Teb};
use pe_core::image::{ImageHeaders, Infallibly};

use crate::Runtime;
use crate::record::Raised;

/// Addresses from `start` up to `end`.
#[derive(Clone, Copy, Debug)]
struct Range {
    start: u64,
    end: u64,
}

impl Range {
    const EMPTY: Range = Range { start: 0, end: 0 };

    /// The value `p` points at; nothing for NULL.
    fn of<T>(p: GuestPtr<T>) -> Range {
        if p.is_null() { Range::EMPTY } else { Range { start: p.addr(), end: p.addr() + size_of::<T>() as u64 } }
    }

    fn holds(self, start: u64, end: u64) -> bool {
        start >= self.start && end <= self.end
    }
}

/// The memory the engine may read.
pub struct Guest<R> {
    stack: Range,
    given: [Range; 2],
    /// The image last read from.
    image: Cell<Range>,
    runtime: PhantomData<fn() -> R>,
}

/// The loaded image that holds `addr`.
fn image_of<R: Runtime>(addr: u64) -> Option<Range> {
    let mut base = HModule::NULL;
    if R::rtl_pc_to_file_header(GuestPtr::new(addr), GuestPtr::of(&mut base)).is_null() {
        return None;
    }
    let base = base.wide();
    let nt = base + u64::from(ImageHeaders::e_lfanew(&GuestImage, base).infallible());
    let size = ImageHeaders::new(&GuestImage, nt).size_of_image().infallible();
    Some(Range { start: base, end: base + u64::from(size) })
}

impl<R: Runtime> Guest<R> {
    /// The stack, the images, and what a handler was given; NULL for what it
    /// was not.
    pub fn new(exception: Raised, context: GuestPtr<Context>) -> Guest<R> {
        let t = guest_common::ptr::this_teb();
        Guest {
            stack: Range { start: field!(t, Teb.stack_limit).read(), end: field!(t, Teb.stack_base).read() },
            given: [Range::of(exception.record()), Range::of(context)],
            image: Cell::new(Range::EMPTY),
            runtime: PhantomData,
        }
    }

    fn readable(&self, start: u64, end: u64) -> bool {
        if self.stack.holds(start, end)
            || self.given.iter().any(|r| r.holds(start, end))
            || self.image.get().holds(start, end)
        {
            return true;
        }
        let Some(image) = image_of::<R>(start) else { return false };
        self.image.set(image);
        image.holds(start, end)
    }
}

impl<R: Runtime> Mem for Guest<R> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let Some(end) = addr.checked_add(buf.len() as u64) else { return false };
        if !self.readable(addr, end) {
            return false;
        }
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}
