//! `SHOpenRegStream`: a stream over a registry value (M11, D1324, D1466).

use guest_common::com::{Com, IStream};
use shell::stgm;

use crate::handle::{HKey, RegKey, Win32};
use crate::imports as k;
use crate::imports::ProcessHeap;
use crate::memory::{self, Bytes, Value};
use crate::ptr::{GuestPtr, start_of_mut};
use crate::text::{self, NoMemory, Text, Unit, optional};

const KEY_READ: u32 = 0x2_0019;
const KEY_READ_WRITE: u32 = 0x2_001F;

/// The bytes of `name`, none when there is no such value. It is asked again when
/// another writer makes it longer in between.
fn read(key: HKey, name: &Option<Text>) -> Result<Bytes, Win32> {
    let none = GuestPtr::null();
    let mut bytes = Bytes::new_in(ProcessHeap::new());
    let mut size = 0u32;
    let mut answer = k::RegQueryValueExW(key, text::at(name), none, none, none.cast(), GuestPtr::of(&mut size));
    while answer.is_success() && size as usize > bytes.len() {
        let more = size as usize - bytes.len();
        memory::reserve(&mut bytes, more).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        bytes.resize(size as usize, 0);
        let to = start_of_mut(&mut bytes);
        answer = k::RegQueryValueExW(key, text::at(name), none, none, to, GuestPtr::of(&mut size));
        match answer {
            Win32::SUCCESS => bytes.truncate(size as usize),
            Win32::MORE_DATA => answer = Win32::SUCCESS,
            _ => {}
        }
    }
    match answer {
        Win32::SUCCESS => Ok(bytes),
        Win32::FILE_NOT_FOUND => Ok(Bytes::new_in(ProcessHeap::new())),
        e => Err(e),
    }
}

/// A stream over the value `name` below `key`; `None` when the key is not there. One
/// that writes makes the key, and becomes the value; one that writes alone starts
/// empty (runs C37 and C38).
pub fn open<T: Unit>(key: HKey, sub: GuestPtr<T>, name: GuestPtr<T>, mode: u32) -> Option<Com<IStream>> {
    let (sub, name) = (optional(sub), optional(name));
    let sub = text::copied(sub).ok()?;
    let name: Option<Text> = text::copied(name).map_err(|NoMemory| ()).ok()?;
    let none = GuestPtr::null();
    let writes = stgm::writes(mode);
    let access = if writes { KEY_READ_WRITE } else { KEY_READ };
    let key = RegKey::opened(|out| match &sub {
        Some(sub) if writes => k::RegCreateKeyExW(key, sub.ptr(), 0, none, 0, access, none.cast(), out, none.cast()),
        _ => k::RegOpenKeyExW(key, text::at(&sub), 0, access, out),
    })
    .ok()?;
    let bytes = if stgm::reads(mode) { read(key.get(), &name).ok()? } else { Bytes::new_in(ProcessHeap::new()) };
    memory::stream(bytes, writes.then_some(Value { key, name }), mode).ok()
}
