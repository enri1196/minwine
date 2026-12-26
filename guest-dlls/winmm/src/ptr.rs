//! winmm's guest-pointer boundary: guest_common's helpers, the address of a
//! buffer, the work that a thread lends the worker, and PlaySound's job
//! handed to its thread (D505 item 2, D1338).

use alloc::boxed::Box;

pub use guest_common::ptr::*;

use crate::handle::{HMidiOut, HMidiStream, HModule, HWaveIn, HWaveOut};
use crate::imports::ProcessHeap;
use crate::sound::Job;

// SAFETY: `#[repr(transparent)]` pointer-sized integers: every bit pattern
// is a value.
unsafe impl Pod for HWaveOut {}
// SAFETY: as above.
unsafe impl Pod for HWaveIn {}
// SAFETY: as above.
unsafe impl Pod for HMidiOut {}
// SAFETY: as above.
unsafe impl Pod for HMidiStream {}
// SAFETY: as above.
unsafe impl Pod for HModule {}

/// The address of `units`, for a function that only reads them.
pub fn units(units: &[u16]) -> GuestPtr<u16> {
    GuestPtr::new(units.as_ptr() as u64)
}

/// The address of `units`, for a function that fills them in.
pub fn units_mut(units: &mut [u16]) -> GuestPtr<u16> {
    GuestPtr::new(units.as_mut_ptr() as u64)
}

/// Work that one thread has another do while it waits, with room for the
/// result: `worker::run`'s, a local of its caller.
pub struct Errand<F, T> {
    work: Option<F>,
    result: Option<T>,
}

impl<T: Send, F: FnOnce() -> T + Send> Errand<F, T> {
    pub fn new(work: F) -> Errand<F, T> {
        Errand { work: Some(work), result: None }
    }

    /// Lend the errand to the thread that does it. The caller waits until
    /// [`Lent::run`] returned, and touches the errand only then.
    pub fn lend(&mut self) -> Lent {
        Lent { run: run_errand::<F, T>, errand: core::ptr::from_mut(self) as u64 }
    }

    pub fn result(self) -> Option<T> {
        self.result
    }
}

/// An [`Errand`] on its way to the thread that does it.
pub struct Lent {
    run: fn(u64),
    errand: u64,
}

impl Lent {
    pub fn run(self) {
        (self.run)(self.errand);
    }
}

fn run_errand<F: FnOnce() -> T, T>(errand: u64) {
    // SAFETY: `errand` is the address of an `Errand<F, T>` (`lend`, the only
    // maker of a `Lent`, paired it with this function), alive and untouched by
    // its owner until this returns (`lend`'s contract), so this is the only
    // reference to it.
    let errand = unsafe { &mut *(errand as *mut Errand<F, T>) };
    errand.result = errand.work.take().map(|work| work());
}

/// PlaySound's job as an address, for the thread that takes it back with
/// [`job_from_raw`].
pub(crate) fn job_into_raw(job: Box<Job, ProcessHeap>) -> GuestPtr<Job> {
    GuestPtr::new(Box::into_raw_with_allocator(job).0 as u64)
}

/// PlaySound's job back in the box that [`job_into_raw`] took it from: only
/// for `async_thread`, which owns it, or `play_sound` when the thread could
/// not start.
pub(crate) fn job_from_raw(job: GuestPtr<Job>) -> Box<Job, ProcessHeap> {
    // SAFETY: `job` comes from `job_into_raw`, and exactly one of the two
    // callers above takes it back, once.
    unsafe { Box::from_raw_in(job.addr() as *mut Job, ProcessHeap::new()) }
}
