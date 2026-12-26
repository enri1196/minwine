//! Blocks that the program frees, or an object of the program's does with
//! the STL's inlined code: ucrtbase's `malloc` and `free`, as Microsoft's
//! DLL allocates them. What stays inside this DLL is `ProcessHeap`'s.

use crate::imports;
use crate::layout::Obj;
use crate::ptr::GuestPtr;

guest_common::process_heap!(crate::imports::RtlAllocateHeap, crate::imports::RtlFreeHeap);

/// Room for `n` elements, not initialized, or `None` without memory.
pub fn block<T>(n: usize) -> Option<GuestPtr<T>> {
    let p = imports::malloc(n * size_of::<T>());
    (!p.is_null()).then(|| p.cast())
}

/// Room for an object of class `T`, to be constructed there.
pub fn object<T>() -> Option<Obj<T>> {
    block(1).map(Obj::at)
}

/// Free a block; null is nothing to do.
pub fn free<T>(p: GuestPtr<T>) {
    imports::free(p.cast());
}

/// Room for an object of class `T`, all zero.
pub fn zeroed_object<T>() -> Option<Obj<T>> {
    let o = object::<T>()?;
    guest_common::ptr::fill(o.addr(), size_of::<T>() as u64, 0);
    Some(o)
}
