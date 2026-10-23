//! The handle table (plan M3).
//!
//! - Values are multiples of 4 starting at 4. As on Windows, the low two
//!   bits of a handle value are tag bits and are ignored on lookup.
//! - `-1` (current process) and `-2` (current thread) are pseudo-handles and
//!   are interpreted by the handlers, not stored here. Every other negative
//!   value is `STATUS_INVALID_HANDLE`.
//! - Each entry stores the object and the access granted when it was opened.
//!   Handlers check the granted access, and return
//!   `STATUS_OBJECT_TYPE_MISMATCH` for the wrong kind of object.
//! - The table is bounded (plan §8, invariant 5).

use std::fs::File;

use nt_types::file::access as a;
use nt_types::{Handle, NtStatus};

use crate::vfs::NtPath;

/// Granted access rights: an NT access mask with the generic rights
/// already mapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access(pub u32);

impl Access {
    pub const READ: Access = Access(a::FILE_READ_DATA);
    pub const WRITE: Access = Access(a::FILE_WRITE_DATA | a::FILE_APPEND_DATA);
    pub const SYNCHRONIZE: Access = Access(a::SYNCHRONIZE);

    pub const fn intersects(self, o: Access) -> bool {
        self.0 & o.0 != 0
    }

    pub const fn contains(self, o: Access) -> bool {
        self.0 & o.0 == o.0
    }
}

/// The std streams the broker wraps (plan §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StdStream {
    Stdin,
    Stdout,
    Stderr,
}

/// A host file or directory opened through the virtual FS.
#[derive(Debug)]
pub struct FileObject {
    pub file: File,
    /// The normalized path it was opened by: the base for relative opens.
    pub path: NtPath,
    pub is_dir: bool,
    /// The file pointer. All files are synchronous (plan M3), so the I/O
    /// manager's per-handle position applies.
    pub position: u64,
}

/// Objects a handle can refer to. Grows with the milestones (files in M3,
/// events/mutexes/semaphores/threads in M6).
#[derive(Debug)]
pub enum Object {
    StdStream(StdStream),
    File(FileObject),
    /// `\Device\Null`.
    NullDevice,
}

#[derive(Debug)]
pub struct Entry {
    pub object: Object,
    pub access: Access,
}

#[derive(Debug)]
pub struct HandleTable {
    slots: Vec<Option<Entry>>,
    live: usize,
    limit: usize,
}

impl HandleTable {
    pub const DEFAULT_LIMIT: usize = 4096;

    pub fn new(limit: usize) -> Self {
        Self { slots: Vec::new(), live: 0, limit }
    }

    fn index(h: Handle) -> Result<usize, NtStatus> {
        if h.is_negative() || h.0 < 4 {
            return Err(NtStatus::INVALID_HANDLE);
        }
        Ok(((h.0 & !3) / 4 - 1) as usize)
    }

    /// Insert an object, returning the lowest free handle value.
    pub fn insert(&mut self, object: Object, access: Access) -> Result<Handle, NtStatus> {
        if self.live >= self.limit {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let i = match self.slots.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                self.slots.push(None);
                self.slots.len() - 1
            }
        };
        self.slots[i] = Some(Entry { object, access });
        self.live += 1;
        Ok(Handle((i as u64 + 1) * 4))
    }

    pub fn get(&self, h: Handle) -> Result<&Entry, NtStatus> {
        let i = Self::index(h)?;
        self.slots.get(i).and_then(Option::as_ref).ok_or(NtStatus::INVALID_HANDLE)
    }

    pub fn get_mut(&mut self, h: Handle) -> Result<&mut Entry, NtStatus> {
        let i = Self::index(h)?;
        self.slots.get_mut(i).and_then(Option::as_mut).ok_or(NtStatus::INVALID_HANDLE)
    }

    pub fn remove(&mut self, h: Handle) -> Result<Entry, NtStatus> {
        let i = Self::index(h)?;
        let e = self.slots.get_mut(i).and_then(Option::take).ok_or(NtStatus::INVALID_HANDLE)?;
        self.live -= 1;
        Ok(e)
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj() -> Object {
        Object::StdStream(StdStream::Stdout)
    }

    #[test]
    fn values_are_multiples_of_four_from_four() {
        let mut t = HandleTable::new(8);
        assert_eq!(t.insert(obj(), Access::WRITE).unwrap(), Handle(4));
        assert_eq!(t.insert(obj(), Access::WRITE).unwrap(), Handle(8));
        t.remove(Handle(4)).unwrap();
        // Lowest free value is reused.
        assert_eq!(t.insert(obj(), Access::WRITE).unwrap(), Handle(4));
    }

    #[test]
    fn forged_and_stale_handles_are_invalid() {
        let mut t = HandleTable::new(8);
        let h = t.insert(obj(), Access::WRITE).unwrap();
        for bad in [0, 1, 2, 3, 0x1000, u64::MAX, u64::MAX - 1, u64::MAX - 2, 1 << 63] {
            assert_eq!(t.get(Handle(bad)).unwrap_err(), NtStatus::INVALID_HANDLE, "{bad:#x}");
        }
        t.remove(h).unwrap();
        assert_eq!(t.get(h).unwrap_err(), NtStatus::INVALID_HANDLE, "closed handle reused");
        assert_eq!(t.remove(h).unwrap_err(), NtStatus::INVALID_HANDLE, "double close");
    }

    #[test]
    fn tag_bits_are_ignored() {
        let mut t = HandleTable::new(8);
        let h = t.insert(obj(), Access::WRITE).unwrap();
        assert!(t.get(Handle(h.0 | 3)).is_ok());
    }

    #[test]
    fn table_is_bounded() {
        let mut t = HandleTable::new(2);
        t.insert(obj(), Access::WRITE).unwrap();
        t.insert(obj(), Access::WRITE).unwrap();
        assert_eq!(t.insert(obj(), Access::WRITE).unwrap_err(), NtStatus::INSUFFICIENT_RESOURCES);
    }
}
