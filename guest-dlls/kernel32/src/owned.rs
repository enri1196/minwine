//! What kernel32 opens for the length of a call, and gives back when it is
//! dropped (D1443).

use core::mem::ManuallyDrop;

use nt_types::abi::Overlapped;

use crate::error::*;
use crate::handle::{FileHandle, Handle};
use crate::imports;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{Bytes, zeroed};

/// A handle of kernel32's own.
#[derive(Debug)]
pub struct Owned(Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        imports::NtClose(self.0);
    }
}

impl Owned {
    /// A handle that a function has just given; NULL is its failure.
    pub fn new(h: Handle) -> R<Owned> {
        if h.is_null() { Err(last()) } else { Ok(Owned(h)) }
    }

    pub fn handle(&self) -> Handle {
        self.0
    }

    /// The handle, to be closed by who gets it.
    pub fn into_handle(self) -> Handle {
        ManuallyDrop::new(self).0
    }
}

/// `GENERIC_READ` and `GENERIC_WRITE`.
pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
/// `FILE_SHARE_READ` and `FILE_SHARE_WRITE`, and every share mode.
pub const SHARE_READ: u32 = 1;
pub const SHARE_READ_WRITE: u32 = 3;
pub const SHARE_ALL: u32 = 7;
/// `CREATE_ALWAYS`, `OPEN_EXISTING` and `OPEN_ALWAYS`.
pub const CREATE_ALWAYS: u32 = 2;
pub const OPEN_EXISTING: u32 = 3;
pub const OPEN_ALWAYS: u32 = 4;

/// A file of kernel32's own, closed when dropped.
#[derive(Debug)]
pub struct File(FileHandle);

impl Drop for File {
    fn drop(&mut self) {
        imports::CloseHandle(self.0.into());
    }
}

impl File {
    /// The file that a function has just opened; `INVALID_HANDLE_VALUE` is its
    /// failure.
    pub fn new(h: FileHandle) -> R<File> {
        if h.is_invalid() { Err(last()) } else { Ok(File(h)) }
    }

    /// `CreateFileW` of the NUL-terminated `name`.
    pub fn open(name: GuestPtr<u16>, access: u32, share: u32, disposition: u32) -> R<File> {
        File::new(imports::CreateFileW(name, access, share, GuestPtr::null(), disposition, 0, Handle::NULL))
    }

    pub fn handle(&self) -> FileHandle {
        self.0
    }

    /// The handle, to be closed by who gets it.
    pub fn into_handle(self) -> FileHandle {
        ManuallyDrop::new(self).0
    }

    pub fn size(&self) -> R<u64> {
        let mut size = 0;
        done(imports::GetFileSizeEx(self.0, GuestPtr::of(&mut size)))?;
        Ok(size)
    }

    /// Read into memory of kernel32's own: how much there was.
    pub fn read(&self, to: &mut [u8]) -> R<usize> {
        let mut got = 0;
        let to = GuestSlice::new(ptr::start_of_mut(to), to.len());
        done(imports::ReadFile(self.0, to.ptr(), to.len() as u32, GuestPtr::of(&mut got), GuestPtr::null()))?;
        Ok(got as usize)
    }

    /// Write bytes of kernel32's own, all of them.
    pub fn write(&self, from: &[u8]) -> R<()> {
        let mut put = 0;
        let at = ptr::start_of(from);
        done(imports::WriteFile(self.0, at, from.len() as u32, GuestPtr::of(&mut put), GuestPtr::null()))
    }

    /// Go to the byte at `offset`.
    pub fn seek(&self, offset: u64) -> R<()> {
        done(imports::SetFilePointerEx(self.0, offset as i64, GuestPtr::null(), FILE_BEGIN))
    }

    /// The whole file, from where it is read next; one that is larger than
    /// `most` is refused. A small one takes one call: less than was asked for is
    /// all there is.
    pub fn contents(&self, most: u64) -> R<Bytes> {
        const FIRST: usize = 4096;
        let mut bytes = zeroed(FIRST)?;
        let got = self.read(&mut bytes)?;
        bytes.truncate(got);
        if got < FIRST {
            return Ok(bytes);
        }
        let size = self.size()?;
        if size > most {
            return Err(Win32::NOT_ENOUGH_MEMORY);
        }
        let more = (size as usize).saturating_sub(got);
        bytes.try_reserve_exact(more).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        bytes.resize(got + more, 0);
        if more != 0 {
            let got = got + self.read(&mut bytes[got..])?;
            bytes.truncate(got);
        }
        Ok(bytes)
    }

    /// Lock all of the file's bytes, once those who hold them have let go. Closing
    /// the file unlocks them.
    pub fn lock(&self, kind: LockKind) -> R<()> {
        let mut at = Overlapped::default();
        done(imports::LockFileEx(self.0, kind as u32, 0, ALL.0, ALL.1, GuestPtr::of(&mut at)))
    }
}

/// `FILE_BEGIN`.
const FILE_BEGIN: u32 = 0;
/// Every byte that a file can have, in the two halves that the functions take.
const ALL: (u32, u32) = (u32::MAX, u32::MAX);

/// Who else may have a [`File::lock`]: `LockFileEx`'s flags.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum LockKind {
    /// Other readers.
    Shared = 0,
    /// Nobody: `LOCKFILE_EXCLUSIVE_LOCK`.
    Exclusive = 2,
}
