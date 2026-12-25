//! A WM_DDE_* message for a window of another process.
//!
//! Atoms, global memory and registered clipboard formats belong to one
//! process here (D862), so a message to another process's window goes as a
//! record: names instead of atoms and formats, bytes instead of handles. The
//! receiving user32 makes atoms and blocks of its own from it and posts the
//! message its window's thread expects. The record is minwine's own, the same
//! for 32-bit and 64-bit processes, and at most one WM_COPYDATA's data
//! (D540).

use alloc::vec::Vec;

use crate::{Alloc, push};

/// What the high value of a message is.
#[derive(Clone, Debug)]
pub enum High<A: Alloc> {
    /// Nothing, or a value both processes read alike (an integer atom).
    Value(u16),
    /// A string atom, by its name.
    Name(Vec<u16, A>),
    /// The handle of the commands an acknowledged WM_DDE_EXECUTE had, as its
    /// sender knows it.
    Handle(u64),
}

/// One message.
#[derive(Clone, Debug)]
pub struct Record<A: Alloc> {
    pub message: u32,
    /// The status or option word.
    pub bits: u16,
    /// The clipboard format, when it is not a registered one.
    pub format: u16,
    /// A registered clipboard format's name.
    pub format_name: Option<Vec<u16, A>>,
    /// The application's name: WM_DDE_INITIATE and its answer only.
    pub low: High<A>,
    pub high: High<A>,
    /// WM_DDE_EXECUTE: the sender's handle.
    pub handle: u64,
    /// The bytes of the block, `None` for a NULL handle.
    pub data: Option<Vec<u8, A>>,
}

impl<A: Alloc> Record<A> {
    pub fn new(message: u32) -> Record<A> {
        Record {
            message,
            bits: 0,
            format: 0,
            format_name: None,
            low: High::Value(0),
            high: High::Value(0),
            handle: 0,
            data: None,
        }
    }
}

/// The record's first word: "DDE" and its version.
const MAGIC: u32 = 0x0145_4444;

struct Out<A: Alloc>(Vec<u8, A>, bool);

impl<A: Alloc> Out<A> {
    fn bytes(&mut self, b: &[u8]) {
        if self.0.try_reserve(b.len()).is_err() {
            self.1 = false;
        } else if self.1 {
            self.0.extend_from_slice(b);
        }
    }
    fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
    fn units(&mut self, v: &[u16]) {
        self.u32(v.len() as u32);
        for &u in v {
            self.u16(u);
        }
    }
    fn high(&mut self, h: &High<A>) {
        match h {
            High::Value(v) => {
                self.u16(0);
                self.u16(*v);
            }
            High::Name(n) => {
                self.u16(1);
                self.units(n);
            }
            High::Handle(h) => {
                self.u16(2);
                self.u64(*h);
            }
        }
    }
}

/// The record's bytes; `None` without memory.
pub fn encode<A: Alloc>(r: &Record<A>, a: A) -> Option<Vec<u8, A>> {
    let mut o = Out(Vec::new_in(a), true);
    o.u32(MAGIC);
    o.u32(r.message);
    o.u16(r.bits);
    o.u16(r.format);
    o.u64(r.handle);
    o.high(&r.low);
    o.high(&r.high);
    o.u16(u16::from(r.format_name.is_some()));
    if let Some(n) = &r.format_name {
        o.units(n);
    }
    o.u16(u16::from(r.data.is_some()));
    if let Some(d) = &r.data {
        o.u32(d.len() as u32);
        o.bytes(d);
    }
    o.1.then_some(o.0)
}

struct In<'a, A: Alloc>(&'a [u8], A);

impl<A: Alloc> In<'_, A> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_at_checked(N)?;
        self.0 = rest;
        head.try_into().ok()
    }
    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    fn units(&mut self) -> Option<Vec<u16, A>> {
        let n = self.u32()? as usize;
        // The length is checked before anything is allocated for it.
        if n.checked_mul(2)? > self.0.len() {
            return None;
        }
        let mut v = Vec::new_in(self.1.clone());
        for _ in 0..n {
            let u = self.u16()?;
            if !push(&mut v, u) {
                return None;
            }
        }
        Some(v)
    }
    fn high(&mut self) -> Option<High<A>> {
        Some(match self.u16()? {
            0 => High::Value(self.u16()?),
            1 => High::Name(self.units()?),
            2 => High::Handle(self.u64()?),
            _ => return None,
        })
    }
}

/// The message in `bytes`; `None` for anything [`encode`] does not write, and
/// without memory.
pub fn decode<A: Alloc>(bytes: &[u8], a: A) -> Option<Record<A>> {
    let mut i = In(bytes, a.clone());
    if i.u32()? != MAGIC {
        return None;
    }
    let mut r = Record::new(i.u32()?);
    if !crate::is_dde(r.message) {
        return None;
    }
    r.bits = i.u16()?;
    r.format = i.u16()?;
    r.handle = i.u64()?;
    r.low = i.high()?;
    r.high = i.high()?;
    if i.u16()? != 0 {
        r.format_name = Some(i.units()?);
    }
    if i.u16()? != 0 {
        let n = i.u32()? as usize;
        let d = i.0.get(..n)?;
        let mut v = Vec::new_in(a);
        v.try_reserve_exact(n).ok()?;
        v.extend_from_slice(d);
        r.data = Some(v);
        i.0 = &i.0[n..];
    }
    i.0.is_empty().then_some(r)
}
