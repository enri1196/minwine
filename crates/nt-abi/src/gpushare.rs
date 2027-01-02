//! `MinwineGpuShare` (D1661, `nt_types::gpushare`), decoded.

use guest_mem::{GuestMemory, GuestPtr};
use nt_types::gpushare::{MAX_INFO, SLOTS, by, kind, op};
use nt_types::{Handle, NtStatus};

use crate::ObjectAttributes;

/// What an object must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Resource,
    /// A semaphore or a fence of Vulkan's.
    Sync,
    KeyedMutex,
}

/// An object, by a handle of the process or its global number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Handle(Handle),
    Global(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Open { source: Source, kind: Kind },
    Info { source: Source, buffer: GuestPtr<u8>, length: u32 },
    SetInfo { resource: Handle, data: Vec<u8> },
    Share { objects: Vec<Handle>, object: ObjectAttributes, access: u32 },
    Close { object: Handle, kind: Kind },
    CreateKeyedMutex { key: u64 },
    Acquire { mutex: Handle, key: u64, event: Option<Handle> },
    Release { mutex: Handle, key: u64, fence_value: u64 },
}

/// The most objects one call shares: a resource, its keyed mutex and its
/// synchronization object.
const MAX_OBJECTS: u64 = 3;

fn source(how: u64, value: u64) -> Result<Source, NtStatus> {
    match how {
        by::HANDLE => Ok(Source::Handle(Handle(value))),
        by::GLOBAL => Ok(Source::Global(value as u32)),
        _ => Err(NtStatus::INVALID_PARAMETER),
    }
}

fn kind_of(k: u64) -> Result<Kind, NtStatus> {
    match k {
        kind::RESOURCE => Ok(Kind::Resource),
        kind::SYNC => Ok(Kind::Sync),
        kind::KEYED_MUTEX => Ok(Kind::KeyedMutex),
        _ => Err(NtStatus::INVALID_PARAMETER),
    }
}

/// `len` bytes at `at`; no memory is taken for a length past the limit.
fn bytes(mem: &dyn GuestMemory, at: u64, len: u64, most: usize) -> Result<Vec<u8>, NtStatus> {
    if len > most as u64 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut b = vec![0; len as usize];
    if len != 0 {
        mem.read(at, &mut b).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
    }
    Ok(b)
}

/// 64-bit values from their bytes.
fn words(b: &[u8]) -> impl Iterator<Item = u64> {
    b.as_chunks().0.iter().map(|c| u64::from_le_bytes(*c))
}

pub(crate) fn decode(operation: u32, block: GuestPtr<u64>, mem: &dyn GuestMemory) -> Result<Request, NtStatus> {
    let raw = bytes(mem, block.addr(), SLOTS as u64 * 8, SLOTS * 8)?;
    let mut a = [0u64; SLOTS];
    a.iter_mut().zip(words(&raw)).for_each(|(slot, v)| *slot = v);
    Ok(match operation {
        op::OPEN => Request::Open { source: source(a[0], a[1])?, kind: kind_of(a[2])? },
        op::INFO => Request::Info { source: source(a[0], a[1])?, buffer: GuestPtr::new(a[2]), length: a[3] as u32 },
        op::SET_INFO => Request::SetInfo { resource: Handle(a[0]), data: bytes(mem, a[1], a[2], MAX_INFO)? },
        op::SHARE => {
            if !(1..=MAX_OBJECTS).contains(&a[1]) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let objects = words(&bytes(mem, a[0], a[1] * 8, MAX_OBJECTS as usize * 8)?).map(Handle).collect();
            // A `UNICODE_STRING`'s length.
            if a[4] % 2 != 0 {
                return Err(NtStatus::OBJECT_NAME_INVALID);
            }
            let name = bytes(mem, a[3], a[4], usize::from(u16::MAX))?;
            let name: Vec<u16> = name.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let object = ObjectAttributes {
                root: Handle(a[2]),
                name: (!name.is_empty()).then_some(name),
                attributes: a[5] as u32,
            };
            Request::Share { objects, object, access: a[6] as u32 }
        }
        op::CLOSE => Request::Close { object: Handle(a[0]), kind: kind_of(a[1])? },
        op::CREATE_KEYED_MUTEX => Request::CreateKeyedMutex { key: a[0] },
        op::ACQUIRE => Request::Acquire { mutex: Handle(a[0]), key: a[1], event: (a[2] != 0).then_some(Handle(a[2])) },
        op::RELEASE => Request::Release { mutex: Handle(a[0]), key: a[1], fence_value: a[2] },
        _ => return Err(NtStatus::INVALID_PARAMETER),
    })
}
