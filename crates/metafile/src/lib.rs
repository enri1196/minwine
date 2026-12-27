//! Windows metafiles (WMF) and enhanced metafiles (EMF) as bytes (P11,
//! D1312), `no_std` with `alloc` and generic over the allocator: gdi32.dll
//! passes its process heap, the host tests `std`'s.
//!
//! The layouts are those of Microsoft's published specifications, MS-WMF and
//! MS-EMF, and of the SDK's `wingdi.h`.
//!
//! - [`emf`] and [`wmf`]: the headers, [`emf::check`] and [`wmf::check`] (what
//!   bytes pass before they become a metafile), and `decode`, which turns one
//!   record into the [`Op`] it stands for.
//! - [`op`]: the operations both formats share, over borrowed bytes.
//! - [`embed`]: a metafile of the one format in one of the other.
//! - [`Writer`], [`emf_record`] and [`wmf_record`]: an [`Op`] as a record.
//!
//! A metafile's bytes come from files, other processes and the network:
//! every size, offset and count is checked against the record it is in, and
//! a record that lies about one decodes to `None`. Handle indices are for the
//! player to check, which has the table.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod dib;
pub mod embed;
pub mod emf;
mod encode;
pub mod op;
pub mod wmf;
mod writer;

#[cfg(test)]
mod tests;

pub use encode::{emf_record, wmf_record, wmf_region};
pub use op::Op;
pub use writer::Writer;

/// The fields of a structure one after another at the start of `to`.
fn lay_out(to: &mut [u8], fields: &[&[u8]]) {
    for (to, from) in to.iter_mut().zip(fields.iter().copied().flatten()) {
        *to = *from;
    }
}

/// Little-endian fields of untrusted bytes: `None` past the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields<'a>(pub &'a [u8]);

impl<'a> Fields<'a> {
    fn array<const N: usize>(self, at: usize) -> Option<[u8; N]> {
        self.slice(at, N)?.try_into().ok()
    }

    /// `len` bytes at `at`.
    pub fn slice(self, at: usize, len: usize) -> Option<&'a [u8]> {
        self.0.get(at..at.checked_add(len)?)
    }

    pub fn u16(self, at: usize) -> Option<u16> {
        self.array(at).map(u16::from_le_bytes)
    }

    /// A signed word as the coordinate it stands for.
    pub fn i16(self, at: usize) -> Option<i32> {
        self.array(at).map(|b| i32::from(i16::from_le_bytes(b)))
    }

    pub fn u32(self, at: usize) -> Option<u32> {
        self.array(at).map(u32::from_le_bytes)
    }

    pub fn i32(self, at: usize) -> Option<i32> {
        self.array(at).map(i32::from_le_bytes)
    }

    pub fn f32(self, at: usize) -> Option<f32> {
        self.array(at).map(f32::from_le_bytes)
    }

    /// `count` items of `size` bytes at `at`.
    pub fn items(self, at: usize, count: u32, size: usize) -> Option<&'a [u8]> {
        self.slice(at, (count as usize).checked_mul(size)?)
    }
}
