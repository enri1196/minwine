//! The shared helpers: a method's answer, the log and the vtables.

use ds::hr::DS_OK;
use guest_common::log::Once;
pub use guest_common::log::log;
use nt_types::abi::Plain;

use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr};

/// The `HRESULT` of a method whose body is `f`: `DS_OK`, or the failure that
/// `f` returned with `?`.
pub fn answer(f: impl FnOnce() -> Result<(), u32>) -> u32 {
    f().err().unwrap_or(DS_OK)
}

/// Lines already written, by bit: 1 the mixing thread's failure, 2 no
/// COM or endpoint, 4 a full device table, 8 a full buffer table, 16 a
/// lost endpoint, 32 `IDirectSoundNotify`, 64 3D, 128 effects, 256 the
/// primary buffer written, 512 `SetSpeakerConfig`, 1024 an interface not
/// served, 2048 a duplicate refused, 4096 more endpoint channels than 8.
static NOTED: Once = Once::new();

/// Log `parts` once per process under `bit`.
pub fn once(bit: u32, parts: &[&[u8]]) {
    NOTED.log(bit.into(), parts);
}

/// The vtable `v` (one of `nt_types::abi`'s, its slots by name) on the
/// heap for the rest of the process: its bytes written whole before
/// anyone has its address. 0 without memory.
pub fn vtable_of<V: Plain>(v: V) -> u64 {
    let mut bytes = [0u8; 256];
    let n = V::SIZE.min(bytes.len());
    v.write_to(&mut bytes[..n]);
    HeapBlock::new_zeroed(n as u64).map_or(0, |b| {
        ptr::write_bytes(GuestPtr::new(b.addr()), &bytes[..n]);
        b.into_raw()
    })
}

/// Copy the struct `v` to the program's `at` (a bad pointer faults in the
/// caller; never under the lock).
pub fn put<V: Plain>(at: GuestPtr<V>, v: &V) {
    let mut bytes = [0u8; 256];
    v.write_to(&mut bytes[..V::SIZE]);
    ptr::write_bytes(at.cast(), &bytes[..V::SIZE]);
}
