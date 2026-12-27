//! The record writer.

use alloc::vec::Vec;
use core::alloc::Allocator;

/// Records one after another in a growing buffer. Without memory the writer
/// has [`failed`](Writer::failed) for good and writes no more, so a caller
/// asks once, at the end.
#[derive(Debug)]
pub struct Writer<A: Allocator> {
    buf: Vec<u8, A>,
    start: usize,
    records: u32,
    largest: usize,
    failed: bool,
}

impl<A: Allocator> Writer<A> {
    pub fn new(alloc: A) -> Writer<A> {
        Writer { buf: Vec::new_in(alloc), start: 0, records: 0, largest: 0, failed: false }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buf
    }

    pub fn into_bytes(self) -> Vec<u8, A> {
        self.buf
    }

    /// Memory ran out: what is written is not whole.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// What was to be written cannot be: the whole has failed.
    pub fn fail(&mut self) {
        self.failed = true;
    }

    /// Write a record another writer made.
    pub fn copy(&mut self, record: &[u8]) {
        self.start = self.buf.len();
        self.put(record);
        self.done(record.len());
    }

    /// How many records there are.
    pub fn records(&self) -> u32 {
        self.records
    }

    /// The size of the largest one, in bytes.
    pub fn largest(&self) -> usize {
        self.largest
    }

    pub fn put(&mut self, b: &[u8]) -> &mut Self {
        if self.failed || self.buf.try_reserve(b.len()).is_err() {
            self.failed = true;
        } else {
            self.buf.extend_from_slice(b);
        }
        self
    }

    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.put(&v.to_le_bytes())
    }

    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.put(&v.to_le_bytes())
    }

    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.put(&v.to_le_bytes())
    }

    pub fn f32(&mut self, v: f32) -> &mut Self {
        self.put(&v.to_le_bytes())
    }

    pub fn i32s(&mut self, v: &[i32]) -> &mut Self {
        v.iter().fold(self, |w, &v| w.i32(v))
    }

    /// A coordinate as WMF's words have it: the low 16 bits.
    pub fn word(&mut self, v: i32) -> &mut Self {
        self.u16(v as u16)
    }

    pub fn words(&mut self, v: &[i32]) -> &mut Self {
        v.iter().fold(self, |w, &v| w.word(v))
    }

    /// The length of the record being written so far.
    pub fn len(&self) -> usize {
        self.buf.len() - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Overwrite the u32 at `at` of the record being written.
    pub fn patch(&mut self, at: usize, v: u32) {
        self.patch_file(self.start + at, &v.to_le_bytes());
    }

    /// Overwrite bytes at `at` of the whole.
    pub fn patch_file(&mut self, at: usize, b: &[u8]) {
        if let Some(d) = self.buf.get_mut(at..at + b.len()) {
            d.copy_from_slice(b);
        }
    }

    /// Pad the record being written to a multiple of four bytes.
    pub fn align(&mut self) -> &mut Self {
        let pad = self.len().wrapping_neg() % 4;
        self.put(&[0; 3][..pad])
    }

    /// Begin an EMF record of type `kind`; [`Writer::end_emf`] ends it.
    pub fn emf(&mut self, kind: u32) -> &mut Self {
        self.start = self.buf.len();
        self.u32(kind).u32(0)
    }

    /// End the EMF record: padded to a multiple of four bytes, its size
    /// written.
    pub fn end_emf(&mut self) {
        self.align();
        let len = self.len();
        self.patch(4, len as u32);
        self.done(len);
    }

    /// Begin a WMF record of function `kind`; [`Writer::end_wmf`] ends it.
    pub fn wmf(&mut self, kind: u16) -> &mut Self {
        self.start = self.buf.len();
        self.u32(0).u16(kind)
    }

    /// End the WMF record: padded to a word, its size in words written.
    pub fn end_wmf(&mut self) {
        let pad = self.len() % 2;
        self.put(&[0][..pad]);
        let len = self.len();
        self.patch(0, (len / 2) as u32);
        self.done(len);
    }

    fn done(&mut self, len: usize) {
        if self.failed {
            return;
        }
        self.records += 1;
        self.largest = self.largest.max(len);
        self.start = self.buf.len();
    }
}
