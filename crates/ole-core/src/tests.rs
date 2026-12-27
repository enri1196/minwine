//! Host tests: `std`'s `System` allocator, byte arrays in memory.

mod cfb;
mod dib;
mod doc;
mod moniker;
mod names;
mod oleds;
mod path;
mod picture;
mod propset;
mod save;

use std::alloc::System;
use std::cell::RefCell;
use std::rc::Rc;
use std::vec::Vec;

use crate::cfb::File;
use crate::{Bytes, Result};

/// A byte array a test can look at while a file is open in it.
#[derive(Clone, Debug, Default)]
pub struct Mem(pub Rc<RefCell<Vec<u8>>>);

impl Mem {
    pub fn of(v: Vec<u8>) -> Mem {
        Mem(Rc::new(RefCell::new(v)))
    }
    pub fn bytes(&self) -> Vec<u8> {
        self.0.borrow().clone()
    }
}

impl Bytes for Mem {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize> {
        let v = self.0.borrow();
        let from = (at as usize).min(v.len());
        let n = buf.len().min(v.len() - from);
        buf[..n].copy_from_slice(&v[from..from + n]);
        Ok(n)
    }
    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<()> {
        let mut v = self.0.borrow_mut();
        let end = at as usize + data.len();
        if v.len() < end {
            v.resize(end, 0);
        }
        v[at as usize..end].copy_from_slice(data);
        Ok(())
    }
    fn size(&mut self) -> Result<u64> {
        Ok(self.0.borrow().len() as u64)
    }
    fn set_size(&mut self, size: u64) -> Result<()> {
        self.0.borrow_mut().resize(size as usize, 0);
        Ok(())
    }
    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

pub fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn new_file(big: bool) -> (Mem, File<Mem, System>) {
    let m = Mem::default();
    let f = File::create(m.clone(), System, big, 1).unwrap();
    (m, f)
}

/// Bytes that differ from place to place.
pub fn pattern(n: usize, seed: u32) -> Vec<u8> {
    (0..n as u32).map(|i| (i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 13) as u8).collect()
}

/// A repeatable generator for the tests that try many inputs.
pub struct Rng(pub u64);
impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}
