//! A reading and a writing cursor over little-endian structures: each
//! field is read or written at the cursor, in the layout's order.

use crate::Error;

#[derive(Debug)]
pub(crate) struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(b: &'a [u8]) -> Reader<'a> {
        Reader { b, at: 0 }
    }

    pub(crate) fn pos(&self) -> usize {
        self.at
    }

    /// The next `n` bytes.
    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).ok_or(Error::Malformed)?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }

    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }

    pub(crate) fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub(crate) fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// A `DWORD` length, then that many bytes.
    pub(crate) fn sized(&mut self) -> Result<&'a [u8], Error> {
        let n = self.u32()? as usize;
        self.take(n)
    }

    /// A `QWORD` length, then that many bytes.
    pub(crate) fn part(&mut self, n: u64) -> Result<&'a [u8], Error> {
        let n = usize::try_from(n).map_err(|_| Error::Malformed)?;
        self.take(n)
    }
}

/// Writes into a buffer its caller sized exactly; a write past its end is
/// a bug in the size computation, and panics.
#[derive(Debug)]
pub(crate) struct Writer<'a> {
    b: &'a mut [u8],
    at: usize,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(b: &'a mut [u8]) -> Writer<'a> {
        Writer { b, at: 0 }
    }

    pub(crate) fn pos(&self) -> usize {
        self.at
    }

    pub(crate) fn put(&mut self, s: &[u8]) {
        self.b[self.at..self.at + s.len()].copy_from_slice(s);
        self.at += s.len();
    }

    pub(crate) fn u16(&mut self, v: u16) {
        self.put(&v.to_le_bytes());
    }

    pub(crate) fn u32(&mut self, v: u32) {
        self.put(&v.to_le_bytes());
    }

    pub(crate) fn u64(&mut self, v: u64) {
        self.put(&v.to_le_bytes());
    }

    /// A `DWORD` length, then the bytes.
    pub(crate) fn sized(&mut self, s: &[u8]) {
        self.u32(s.len() as u32);
        self.put(s);
    }

    /// The bytes written so far from `from` to `to`.
    pub(crate) fn written(&self, from: usize, to: usize) -> &[u8] {
        &self.b[from..to]
    }

    /// The bytes from `from` to `to`, to change in place.
    pub(crate) fn written_mut(&mut self, from: usize, to: usize) -> &mut [u8] {
        &mut self.b[from..to]
    }
}
