//! The shared helpers: a method's answer, vtables and the log.

use nt_types::abi::IUnknownVtbl;
use nt_types::{Ptr, narrow};
use xaudio2::hr::S_OK;

use crate::imports::HeapBlock;
use crate::ptr::{GuestPtr, Pod};

/// A vtable on the heap holding `fns`, built once, at attach, for the
/// rest of the process; 0 without memory. For the interfaces whose vtable
/// `nt_types::abi` does not define (XAudio2's voices, IXAudio2, IXAPO);
/// the others are [`vtable_of`]'s.
pub fn vtable(fns: &[u64]) -> u64 {
    HeapBlock::new_zeroed(size_of::<Ptr>() as u64 * fns.len() as u64).map_or(0, |v| {
        let slots = GuestPtr::<Ptr>::new(v.addr());
        for (i, &f) in fns.iter().enumerate() {
            slots.add(i).write(narrow(f));
        }
        v.into_raw()
    })
}

/// The vtable `v`, one of `nt_types::abi`'s SDK vtable structs (its slots
/// by name), on the heap as [`vtable`] makes one: the same block of a
/// pointer a method, written whole before anyone has its address.
pub fn vtable_of<V: Pod>(v: V) -> u64 {
    HeapBlock::new_zeroed(size_of::<V>() as u64).map_or(0, |b| {
        GuestPtr::<V>::new(b.addr()).write(v);
        b.into_raw()
    })
}

/// The IUnknown part of a vtable of this DLL's.
pub fn unknown(query_interface: u64, add_ref: u64, release: u64) -> IUnknownVtbl {
    IUnknownVtbl { query_interface: narrow(query_interface), add_ref: narrow(add_ref), release: narrow(release) }
}

/// The `HRESULT` of a method whose body is `f`: `S_OK`, or the failure that
/// `f` returned with `?`.
pub fn answer(f: impl FnOnce() -> Result<(), u32>) -> u32 {
    f().err().unwrap_or(S_OK)
}

/// What a call answered, for `?`: anything but `S_OK` is a failure.
pub fn check(h: u32) -> Result<(), u32> {
    if h == S_OK { Ok(()) } else { Err(h) }
}

use guest_common::log::Once;
pub use guest_common::log::log;

/// Restriction lines already written, by bit (see [`absent`]).
static NOTED: Once = Once::new();

/// `restriction xaudio2-<row> absent: <what>` once per `bit`: a slot or
/// export of a later slice of Task 34 (each one is listed in the
/// execution record).
pub fn absent(bit: u32, row: &[u8], what: &[u8]) {
    NOTED.log(1 << (bit & 63), &[b"restriction xaudio2-", row, b" absent: ", what, b" (a later slice of M9 Task 34)"]);
}

/// One line of `parts` once per `bit` (a bit of [`NOTED`] that [`absent`]
/// does not use): a `restriction xaudio2-<row> absent: ...` line of a
/// recorded difference that stays (D549 item 5, D560).
pub fn restriction(bit: u32, parts: &[&[u8]]) {
    NOTED.log(1 << (bit & 63), parts);
}
