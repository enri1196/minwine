//! A short queue in the process heap.

use alloc::vec::Vec;

use crate::imports::ProcessHeap;

/// What goes in last comes out last. It holds a few things only: taking the
/// first one moves the others up.
pub struct Queue<T>(Vec<T, ProcessHeap>);

impl<T> Queue<T> {
    pub fn new() -> Queue<T> {
        Queue(Vec::new_in(ProcessHeap::new()))
    }

    /// Give `v` back when there is no memory for it.
    pub fn push(&mut self, v: T) -> Result<(), T> {
        if self.0.try_reserve(1).is_err() {
            return Err(v);
        }
        self.0.push(v);
        Ok(())
    }

    pub fn pop_first(&mut self) -> Option<T> {
        (!self.0.is_empty()).then(|| self.0.remove(0))
    }

    pub fn pop_last(&mut self) -> Option<T> {
        self.0.pop()
    }

    pub fn first_mut(&mut self) -> Option<&mut T> {
        self.0.first_mut()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn as_slice(&self) -> &[T] {
        &self.0
    }
}
