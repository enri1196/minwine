//! 32-bit callers (M11, D1155): a command with x86 layouts, converted.
//!
//! The 32-bit `vulkan-1.dll` makes the same `MinwineVulkan` call as the
//! 64-bit one, but its structures have 4-byte pointers and its dispatchable
//! handles are 32-bit values. [`call`] reads them, writes the x86-64 forms
//! into scratch buffers, hands those to `next`, and converts what came back.
//!
//! `next` sees a 64-bit call only: it is the engine's
//! [`call`](crate::engine::Engine::call), or what the process puts in front
//! of it (memory mapped below 4 GiB). Nothing here knows the host driver.
//!
//! What cannot be converted fails the call with [`Error::Unconverted`] and is
//! never passed through (invariant 5).

use nt_types::vulkan::{BLOCK_SLOTS, Dispatch, command};

use crate::engine::CallError;
use crate::memory::{Memory, Scratch};

/// Why a converted call did not run, or its result could not be returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The 64-bit call's own failure, or a bad guest pointer met on the way.
    Call(CallError),
    /// The command, or a structure it was given, has no conversion: its name.
    Unconverted(&'static str),
    /// A structure of a `pNext` chain has an `sType` the registry lacks.
    UnknownStructure(u32),
    /// The driver returned an address a 32-bit program cannot hold.
    AddressTooHigh,
}

impl From<CallError> for Error {
    fn from(e: CallError) -> Error {
        Error::Call(e)
    }
}

/// The 32-bit values that stand for the driver's dispatchable handles: the
/// addresses of its objects, which lie above 4 GiB. Every other Vulkan handle
/// is 64 bits wide in both layouts and passes as it is.
pub trait Handles {
    /// The driver's handle behind `value`; `None` for one never given out, or
    /// of another kind. 0 is the caller's to handle: it is NULL in both.
    fn to_driver(&self, kind: Dispatch, value: u32) -> Option<u64>;

    /// The value for the driver's `handle`, made on first sight, which stays
    /// the same until `handle` is forgotten. `parent` is the driver's handle
    /// it came from (0 for an instance): forgetting that one forgets this.
    /// `None` when no value is left.
    fn to_program(&self, kind: Dispatch, handle: u64, parent: u64) -> Option<u32>;

    /// The driver destroyed or freed `handle`.
    fn forget(&self, kind: Dispatch, handle: u64);
}

/// The 64-bit call behind a converted one. The memory it is given reads and
/// writes both the program's addresses and the scratch buffers.
pub type Next<'a> = dyn FnMut(&dyn Memory, &mut dyn Scratch, u16, &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> + 'a;

/// One command of a 32-bit caller: `index` is checked by the decoder,
/// `args` holds one slot per Vulkan parameter, a 64-bit one already joined
/// from its two stack words and a `float` as its bits. The value is the
/// result slot's.
pub fn call(
    next: &mut Next<'_>,
    mem: &dyn Memory,
    scratch: &mut dyn Scratch,
    handles: &dyn Handles,
    index: u16,
    args: &[u64; BLOCK_SLOTS],
) -> Result<u64, Error> {
    let _ = (next, mem, scratch, handles, args);
    Err(Error::Unconverted(command(index).map_or("a command outside the table", |c| c.name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::fake::FakeMemory;

    struct NoHandles;

    impl Handles for NoHandles {
        fn to_driver(&self, _: Dispatch, _: u32) -> Option<u64> {
            None
        }
        fn to_program(&self, _: Dispatch, _: u64, _: u64) -> Option<u32> {
            None
        }
        fn forget(&self, _: Dispatch, _: u64) {}
    }

    #[test]
    fn an_unconverted_command_never_reaches_the_driver() {
        let mem = FakeMemory::new();
        let mut next =
            |_: &dyn Memory, _: &mut dyn Scratch, _: u16, _: &[u64; BLOCK_SLOTS]| -> Result<u64, CallError> {
                panic!("passed through")
            };
        let index = nt_types::vulkan::command_index("vkCreateInstance").unwrap();
        let r = call(&mut next, &mem, &mut &mem, &NoHandles, index, &[0; BLOCK_SLOTS]);
        assert_eq!(r, Err(Error::Unconverted("vkCreateInstance")));
    }
}
