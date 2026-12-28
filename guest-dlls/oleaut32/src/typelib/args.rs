//! The words on a function's stack, or in its registers.

use com::hr;
use guest_common::ptr::{self, GuestPtr, GuestSlice, start_of, start_of_mut};
use nt_types::{Ptr, narrow};

use crate::base::{HEAP, Vector, append, copied_in, push};
use crate::ptr::{Code, Returned, call};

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

    /// An integer of a pointer's size.
    pub fn word(&mut self, v: Ptr) -> Result<(), u32> {
        push(&mut self.words, v)
    }

    pub fn pointer<T>(&mut self, p: GuestPtr<T>) -> Result<(), u32> {
        self.word(p.arg())
    }

    /// The first `n` bytes of `v`, at most 8 of them.
    pub fn bits(&mut self, v: u64, n: usize) -> Result<(), u32> {
        self.word(narrow(v))?;
        if n > WORD { self.word((v >> 32) as Ptr) } else { Ok(()) }
    }

    /// The value of `n` bytes at `p`. On x86 it lies on the stack; on x64 it
    /// has one slot, or a pointer to it there when it is no 1, 2, 4 or 8 bytes.
    pub fn value(&mut self, p: GuestPtr<u8>, n: usize) -> Result<(), u32> {
        let mut copy = Vector::new_in(HEAP);
        copy.try_reserve_exact(n.div_ceil(8).max(1)).map_err(|_| hr::E_OUTOFMEMORY)?;
        copy.resize(n.div_ceil(8).max(1), 0u64);
        if n != 0 {
            ptr::copy(start_of_mut(&mut copy).addr(), p.addr(), n as u64);
        }
        if WORD == 4 {
            let words = copied_in(GuestSlice::<Ptr>::new(start_of(&copy).cast(), n.div_ceil(4)))?;
            append(&mut self.words, &words)
        } else if matches!(n, 1 | 2 | 4 | 8) {
            self.word(narrow(copy[0]))
        } else {
            self.pointer(start_of(&copy))?;
            push(&mut self.copies, copy)
        }
    }

    pub fn call(&self, f: GuestPtr<Code>, float: bool) -> Returned {
        call(f, &self.words, float)
    }
}
