//! kernelbase's handles that are numbers: `guest-slots` over this DLL's heap.

pub use guest_slots::Gone;

use crate::imports::HeapImports;

pub type Slots<T, H> = guest_slots::Slots<T, H, HeapImports>;
pub type Lent<'a, T, H> = guest_slots::Lent<'a, T, H, HeapImports>;
