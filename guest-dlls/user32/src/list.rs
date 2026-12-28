//! A list in the process heap that a static can hold, and that says so when there is no
//! memory for one more.

use alloc::vec::Vec;
use core::ops::Deref;

use crate::imports::ProcessHeap;

/// It takes memory with the first [`push`](List::push).
pub(crate) struct List<T>(Option<Vec<T, ProcessHeap>>);

impl<T> List<T> {
    pub(crate) const fn new() -> List<T> {
        List(None)
    }

    /// Put `x` at the end; false without memory.
    #[must_use]
    pub(crate) fn push(&mut self, x: T) -> bool {
        let all = self.0.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
        let room = all.try_reserve(1).is_ok();
        if room {
            all.push(x);
        }
        room
    }

    pub(crate) fn retain(&mut self, keep: impl FnMut(&T) -> bool) {
        if let Some(all) = &mut self.0 {
            all.retain(keep);
        }
    }

    /// Take out the first that is `wanted`; the others keep their order.
    pub(crate) fn take(&mut self, wanted: impl FnMut(&T) -> bool) -> Option<T> {
        let i = self.iter().position(wanted)?;
        self.0.as_mut().map(|all| all.remove(i))
    }

    /// Take out the last that is `wanted`; the others keep their order.
    pub(crate) fn take_last(&mut self, wanted: impl FnMut(&T) -> bool) -> Option<T> {
        let i = self.iter().rposition(wanted)?;
        self.0.as_mut().map(|all| all.remove(i))
    }
}

impl<T> Deref for List<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        self.0.as_deref().unwrap_or(&[])
    }
}
