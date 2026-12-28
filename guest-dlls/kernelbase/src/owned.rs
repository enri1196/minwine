//! What kernelbase opens for the length of a call, and gives back when it is
//! dropped (D1444).

use core::mem::ManuallyDrop;

use nt_types::NtStatus;
use nt_types::abi::IoStatusBlock;

use crate::answer::*;
use crate::handle::{FileHandle, Handle};
use crate::nt::imports as ntdll;
use crate::ptr::{GuestPtr, Pod};

/// A file of kernelbase's own, closed when dropped.
#[derive(Debug)]
pub struct File(FileHandle);

impl Drop for File {
    fn drop(&mut self) {
        ntdll::NtClose(self.0.into());
    }
}

impl File {
    /// The file that a call has just opened.
    pub fn new(h: FileHandle) -> File {
        File(h)
    }

    pub fn handle(&self) -> FileHandle {
        self.0
    }

    /// The handle, to be closed by who gets it.
    pub fn into_handle(self) -> FileHandle {
        ManuallyDrop::new(self).0
    }

    /// What [`query`] finds of it.
    pub fn query<T: Pod + Default>(&self, class: u32) -> N<T> {
        query(self.0, class)
    }

    /// [`set`] it.
    pub fn set<T: Pod>(&self, class: u32, mut info: T) -> NtStatus {
        set(self.0, class, GuestPtr::of(&mut info).cast(), size_of::<T>())
    }
}

/// The information `class` of `file`, which is a `T`.
pub fn query<T: Pod + Default>(file: FileHandle, class: u32) -> N<T> {
    let (mut info, mut iosb) = (T::default(), IoStatusBlock::default());
    let (at, length) = (GuestPtr::of(&mut info).cast(), size_of::<T>() as u32);
    success(ntdll::NtQueryInformationFile(file, GuestPtr::of(&mut iosb), at, length, class))?;
    Ok(info)
}

/// Set the information `class` of `file` to the `length` bytes at `info`.
pub fn set(file: FileHandle, class: u32, info: GuestPtr<u8>, length: usize) -> NtStatus {
    let mut iosb = IoStatusBlock::default();
    ntdll::NtSetInformationFile(file, GuestPtr::of(&mut iosb), info, length as u32, class)
}

/// A handle of kernelbase's own that is no file's.
#[derive(Debug)]
pub struct Owned(Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        ntdll::NtClose(self.0);
    }
}

impl Owned {
    /// The object that a call has just opened.
    pub fn new(h: Handle) -> Owned {
        Owned(h)
    }

    pub fn handle(&self) -> Handle {
        self.0
    }

    /// The handle, to be closed by who gets it.
    pub fn into_handle(self) -> Handle {
        ManuallyDrop::new(self).0
    }
}
