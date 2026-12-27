//! The contexts that the program has open: `TBS_HCONTEXT`s.

use alloc::boxed::Box;
use core::ops::Deref;

use guest_common::handles::{HandleTable, Locked};

use crate::device::{Device, Tpm};
use crate::imports::ProcessHeap;

guest_common::handle_types! {
    /// A `TBS_HCONTEXT`: the address of a [`Context`], opaque to the program.
    HContext;
}

/// The most open contexts (inferred: Learn names
/// `TBS_E_TOO_MANY_TBS_CONTEXTS` without a number).
const MAX: usize = 64;

/// One context, and the calls that use its device now.
#[derive(Debug)]
struct Context {
    device: Device,
    calls: u32,
    /// The program has closed it: its handle is no context's any more, and
    /// the last of its calls takes it out.
    closed: bool,
}

type Boxed = Box<Context, ProcessHeap>;

/// Nothing asks the device or reaches the program's memory while they are
/// locked, and no device closes.
static CONTEXTS: HandleTable<Boxed, MAX, HContext> = HandleTable::new();

/// The context `h`, unless the program has closed it.
fn live<'a>(contexts: &'a mut Locked<'_, Boxed, MAX, HContext>, h: HContext) -> Option<&'a mut Context> {
    contexts.get(h).map(|c| &mut **c).filter(|c| !c.closed)
}

/// Why there is no new context.
pub enum Refused {
    NoMemory,
    TooMany,
}

/// A new context on `device`.
pub fn open(device: Device) -> Result<HContext, Refused> {
    let context = Context { device, calls: 0, closed: false };
    let context = guest_common::try_box!(context, ProcessHeap::new()).map_err(|_| Refused::NoMemory)?;
    CONTEXTS.insert(context).map_err(|_| Refused::TooMany)
}

pub fn is_open(h: HContext) -> bool {
    let mut contexts = CONTEXTS.lock();
    live(&mut contexts, h).is_some()
}

/// Close `h`: its device closes now, or after the last call that uses it.
/// False if it is not open.
pub fn close(h: HContext) -> bool {
    let mut contexts = CONTEXTS.lock();
    let Some(context) = live(&mut contexts, h) else { return false };
    context.closed = true;
    let done = take_done(&mut contexts);
    drop(contexts);
    drop(done);
    true
}

/// A closed context that no call uses, to drop once the table is unlocked.
fn take_done(contexts: &mut Locked<'_, Boxed, MAX, HContext>) -> Option<Boxed> {
    contexts.take(|c| c.closed && c.calls == 0)
}

/// A call's use of a context's device, which stays open until this drops.
/// The program's memory is not reached meanwhile but by the device: an
/// exception would leave the context in use for ever.
pub struct Call {
    context: HContext,
    tpm: Tpm,
}

impl Call {
    /// `None` if `h` is not open.
    pub fn begin(h: HContext) -> Option<Call> {
        let mut contexts = CONTEXTS.lock();
        let context = live(&mut contexts, h)?;
        context.calls += 1;
        Some(Call { context: h, tpm: *context.device })
    }
}

impl Deref for Call {
    type Target = Tpm;
    fn deref(&self) -> &Tpm {
        &self.tpm
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let mut contexts = CONTEXTS.lock();
        if let Some(context) = contexts.get(self.context) {
            context.calls -= 1;
        }
        let done = take_done(&mut contexts);
        drop(contexts);
        drop(done);
    }
}
