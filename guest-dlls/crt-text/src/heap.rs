//! Blocks the calling runtime's `free` takes.

use crate::Crt;

pub fn alloc_in(st: impl Crt, size: u64, zero: bool) -> u64 {
    st.alloc(size, zero)
}
