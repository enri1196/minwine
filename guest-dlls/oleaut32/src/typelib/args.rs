//! The words on a function's stack, or in its registers.

use com::hr;
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::{Ptr, narrow};

use crate::base::{HEAP, Vector, append, push};
use crate::ptr::{Returned, call};

const WORD: usize = size_of::<Ptr>();

pub struct Args {
    words: Vector<Ptr>,
    /// Copies of what is given by value and goes as a pointer.
    copies: Vector<Vector<u64>>,
}

impl Args {
    pub fn new() -> Args {
        Args { words: Vector::new_in(HEAP), copies: Vector::new_in(HEAP) }
    }

    /// A pointer or an integer of its size.
    pub fn word(&mut self, v: u64) -> Result<(), u32> {
        push(&mut self.words, narrow(v))
    }

    /// The value of `n` bytes at `p`. On x86 it lies on the stack; on x64 it
    /// has one slot, or a pointer to it there when it is no 1, 2, 4 or 8 bytes.
    pub fn value(&mut self, p: u64, n: usize) -> Result<(), u32> {
        let mut copy = Vector::new_in(HEAP);
        copy.try_reserve_exact(n.div_ceil(8).max(1)).map_err(|_| hr::E_OUTOFMEMORY)?;
        copy.resize(n.div_ceil(8).max(1), 0u64);
        let to = copy.as_mut_ptr() as u64;
        if n != 0 {
            guest_common::ptr::copy(to, p, n as u64);
        }
        if WORD == 4 {
            let mut words = Vector::new_in(HEAP);
            words.try_reserve_exact(n.div_ceil(4)).map_err(|_| hr::E_OUTOFMEMORY)?;
            words.extend(GuestSlice::<Ptr>::new(GuestPtr::new(to), n.div_ceil(4)).iter());
            append(&mut self.words, &words)
        } else if matches!(n, 1 | 2 | 4 | 8) {
            self.word(copy[0])
        } else {
            self.word(to)?;
            push(&mut self.copies, copy)
        }
    }

    pub fn call(&self, f: u64, float: bool) -> Returned {
        call(f, &self.words, float)
    }
}
