//! What our ole32.dll computes (M11, P14, D1318).
//!
//! `no_std` with `alloc`, generic over the allocator: the guest ole32.dll
//! passes its process heap (D682), the host tests `std`'s `System`.
//!
//! - [`cfb`]: a compound file ([MS-CFB]) read and written over any byte
//!   array ([`Bytes`]), each save whole or not at all;
//! - [`doc`]: the storages and streams a program opens in one, with their
//!   access modes and transactions;
//! - [`propset`]: property set streams ([MS-OLEPS]);
//! - [`oleds`]: the streams of an OLE object's storage ([MS-OLEDS]);
//! - [`names`]: element names, and the names of property sets;
//! - [`moniker`]: what monikers save, and their display names;
//! - [`path`]: what file monikers do with paths;
//! - [`dosdate`]: MS-DOS dates and times;
//! - [`dib`]: bitmaps as pictures of objects;
//! - [`picture`]: metafiles as such pictures.
//!
//! Compound files and property sets come from anywhere: every malformed
//! input is an error, no length or link is followed before it is checked,
//! and every walk is bounded by the size of what was read.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod cfb;
pub mod dib;
pub mod doc;
pub mod dosdate;
pub mod moniker;
pub mod names;
pub mod oleds;
pub mod path;
pub mod picture;
pub mod propset;
mod view;
mod wire;

#[cfg(test)]
mod tests;

use alloc::vec::Vec;
use core::alloc::Allocator;

use com::hr;

/// An allocator each collection can clone.
pub trait Alloc: Allocator + Clone {}
impl<T: Allocator + Clone> Alloc for T {}

/// A failed `HRESULT`.
pub type Hr = u32;
pub type Result<T> = core::result::Result<T, Hr>;

/// The byte array a compound file is in: a file, or a program's
/// `ILockBytes`.
pub trait Bytes {
    /// Read at `at`: how many bytes were there, fewer only at the end.
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize>;
    /// Write all of `data` at `at`; the array grows as needed.
    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<()>;
    fn size(&mut self) -> Result<u64>;
    fn set_size(&mut self, size: u64) -> Result<()>;
    /// Everything written so far is on the disk, before what follows.
    fn flush(&mut self) -> Result<()>;
    /// Keep others who have the array open from saving to it until
    /// [`Bytes::unlock`], and with `alone` from reading a state of it too.
    /// Waits for them. An array nobody else has open needs nothing.
    fn lock(&mut self, alone: bool) -> Result<()> {
        let _ = alone;
        Ok(())
    }
    fn unlock(&mut self) {}
}

impl<T: Bytes + ?Sized> Bytes for &mut T {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize> {
        (**self).read_at(at, buf)
    }

    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<()> {
        (**self).write_at(at, data)
    }

    fn size(&mut self) -> Result<u64> {
        (**self).size()
    }

    fn set_size(&mut self, size: u64) -> Result<()> {
        (**self).set_size(size)
    }

    fn flush(&mut self) -> Result<()> {
        (**self).flush()
    }

    fn lock(&mut self, alone: bool) -> Result<()> {
        (**self).lock(alone)
    }

    fn unlock(&mut self) {
        (**self).unlock();
    }
}

/// `v.push(t)`, without memory `STG_E_INSUFFICIENTMEMORY`.
pub(crate) fn push<T, A: Alloc>(v: &mut Vec<T, A>, t: T) -> Result<()> {
    v.try_reserve(1).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    v.push(t);
    Ok(())
}

/// `n` more of `t` at the end of `v`.
pub(crate) fn extend<T: Clone, A: Alloc>(v: &mut Vec<T, A>, n: usize, t: T) -> Result<()> {
    v.try_reserve(n).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    v.resize(v.len() + n, t);
    Ok(())
}

/// `n` zeroed bytes.
pub(crate) fn zeroed<A: Alloc>(a: &A, n: usize) -> Result<Vec<u8, A>> {
    let mut v = Vec::new_in(a.clone());
    extend(&mut v, n, 0)?;
    Ok(v)
}

/// The slice in memory of `a`.
pub(crate) fn copied<T: Copy, A: Alloc>(a: &A, s: &[T]) -> Result<Vec<T, A>> {
    let mut v = Vec::new_in(a.clone());
    v.try_reserve(s.len()).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    v.extend_from_slice(s);
    Ok(v)
}
