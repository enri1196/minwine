//! A window buffer's memory (D1028): a memfd sealed against shrinking (so
//! the compositor's mapping of it can never fault on a truncated file),
//! mapped shared and written as bytes. The compositor reads it only while
//! a buffer on it is attached and not yet released, and the presenter
//! never writes a slot then (`plan::pick` never returns a busy slot).

use std::io;
use std::os::fd::OwnedFd;
use std::ptr::NonNull;

use rustix::fs::{MemfdFlags, SealFlags};
use rustix::io::Errno;
use rustix::mm::{MapFlags, ProtFlags};

#[derive(Debug)]
pub(crate) struct Pixels {
    ptr: NonNull<u8>,
    len: usize,
}

impl Pixels {
    /// `len` zero bytes in a new sealed memfd (close-on-exec), and their
    /// mapping. The fd is for `wl_shm.create_pool`, which duplicates it:
    /// the caller drops it afterwards.
    pub(crate) fn create(len: usize) -> io::Result<(OwnedFd, Pixels)> {
        if len == 0 {
            return Err(Errno::INVAL.into());
        }
        let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
        let fd = rustix::fs::memfd_create("minwine-wl-shm", flags)?;
        rustix::fs::ftruncate(&fd, len as u64)?;
        rustix::fs::fcntl_add_seals(&fd, SealFlags::SHRINK)?;
        let rw = ProtFlags::READ | ProtFlags::WRITE;
        // SAFETY: a fresh mapping chosen by the kernel (no MAP_FIXED) of a
        // file at least `len` bytes long, so no existing memory is replaced.
        let p = unsafe { rustix::mm::mmap(std::ptr::null_mut(), len, rw, MapFlags::SHARED, &fd, 0) }?;
        let ptr = NonNull::new(p.cast::<u8>()).ok_or(Errno::NOMEM)?;
        Ok((fd, Pixels { ptr, len }))
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// The bytes, to write a region of the buffer.
    pub(crate) fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: `ptr` maps `len` readable and writable bytes, initialised
        // (a memfd reads as zeros until written), live until drop; in this
        // process only this value reaches them, and the borrow of `self` is
        // exclusive. The compositor's own mapping is another process's.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        // SAFETY: the mapping `create` made, of `len` bytes; no borrow of it
        // outlives `self`. A failure leaves a mapping behind, nothing worse.
        let _ = unsafe { rustix::mm::munmap(self.ptr.as_ptr().cast(), self.len) };
    }
}
