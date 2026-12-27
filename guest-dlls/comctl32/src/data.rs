//! What a program gives by name: a module's resource, or a whole file (D1348).

use core::ops::RangeInclusive;

use crate::handle::{HModule, Handle};
use crate::imports::{self as im, HeapBlock};
use crate::ptr::{self, GuestPtr};

pub(crate) const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
pub(crate) const ERROR_INVALID_DATA: u32 = 13;

/// `INVALID_HANDLE_VALUE`.
const INVALID_HANDLE: Handle = Handle::from_wide(u64::MAX);

/// A resource's or a file's bytes.
#[derive(Clone, Copy)]
pub(crate) struct Bytes {
    pub at: GuestPtr<u8>,
    pub len: u64,
}

impl Bytes {
    /// `module`'s resource; a number under 65536 stands for a name or a type.
    pub(crate) fn resource(module: HModule, name: GuestPtr<u16>, ty: GuestPtr<u16>) -> Option<Bytes> {
        let res = im::FindResourceW(module, name, ty);
        (!res.is_null()).then(|| Bytes {
            at: im::LockResource(im::LoadResource(module, res)),
            len: im::SizeofResource(module, res).into(),
        })
    }

    /// `len` of them from `from` on.
    pub(crate) fn part(self, from: u64, len: u64) -> Bytes {
        Bytes { at: self.at.add(from as usize), len }
    }
}

/// A file read whole, on the heap.
pub(crate) struct File {
    block: HeapBlock,
    len: u64,
}

/// An open file, closed when dropped.
struct Open(Handle);

impl Drop for Open {
    fn drop(&mut self) {
        im::CloseHandle(self.0);
    }
}

impl File {
    /// The file `name`, if it has one of the `sizes`; else a last error for it.
    pub(crate) fn read(name: GuestPtr<u16>, sizes: RangeInclusive<u64>) -> Result<File, u32> {
        const GENERIC_READ: u32 = 0x8000_0000;
        const FILE_SHARE_READ: u32 = 1;
        const OPEN_EXISTING: u32 = 3;
        let f = im::CreateFileW(name, GENERIC_READ, FILE_SHARE_READ, GuestPtr::null(), OPEN_EXISTING, 0, Handle::NULL);
        if f == INVALID_HANDLE || f.is_null() {
            return Err(ptr::last_error());
        }
        let f = Open(f);
        let mut len = 0u64;
        if im::GetFileSizeEx(f.0, GuestPtr::of(&mut len)) == 0 || !sizes.contains(&len) {
            return Err(ERROR_INVALID_DATA);
        }
        let block = HeapBlock::new_zeroed(len).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let mut got = 0u32;
        let to = GuestPtr::new(block.addr());
        if im::ReadFile(f.0, to, len as u32, GuestPtr::of(&mut got), GuestPtr::null()) == 0 || u64::from(got) != len {
            return Err(ERROR_INVALID_DATA);
        }
        Ok(File { block, len })
    }

    /// Its bytes, as long as it is kept.
    pub(crate) fn bytes(&self) -> Bytes {
        Bytes { at: GuestPtr::new(self.block.addr()), len: self.len }
    }

    /// The block of its bytes, for a control's block to keep.
    pub(crate) fn into_block(self) -> HeapBlock {
        self.block
    }
}
