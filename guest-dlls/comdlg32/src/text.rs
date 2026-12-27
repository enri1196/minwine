//! UTF-16 strings of comdlg32's own on the process heap, and their way to
//! and from the program's memory.

use alloc::vec::Vec;

use nt_types::Ptr;

use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, start_of, start_of_mut};

/// A string of comdlg32's own, without its NUL.
pub type W = Vec<u16, ProcessHeap>;

pub fn new() -> W {
    Vec::new_in(ProcessHeap::new())
}

pub fn of(s: &[u16]) -> W {
    let mut w = new();
    w.extend_from_slice(s);
    w
}

pub fn lit(s: &str) -> W {
    let mut w = new();
    w.extend(s.encode_utf16());
    w
}

/// `n` zero units, for a function that fills them in.
pub fn room(n: usize) -> W {
    let mut w = new();
    w.resize(n, 0);
    w
}

/// The units of `s` before its first NUL.
pub fn until_nul(s: &[u16]) -> &[u16] {
    &s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())]
}

/// A string with its NUL, for a function that takes a C string.
pub struct Z(W);

/// `s` with a NUL.
pub fn z(s: &[u16]) -> Z {
    let mut w = of(s);
    w.push(0);
    Z(w)
}

impl Z {
    /// Its address, valid while `self` lives.
    pub fn ptr(&self) -> GuestPtr<u16> {
        start_of(&self.0)
    }
}

/// `CP_ACP`.
const CP_ACP: u32 = 0;

/// The longest filter block read (units; inferred bound).
pub const MAX_BLOCK: usize = 1 << 16;

/// A string or a text buffer of the program's, in the character set of the
/// function that got it: the ANSI code page's or UTF-16. NULL is an empty
/// string, and a buffer that nothing fits in.
#[derive(Clone, Copy)]
pub enum Text {
    A(GuestPtr<u8>),
    W(GuestPtr<u16>),
}

impl Text {
    /// The one at `at`, a structure's member or a message's parameter.
    pub fn new(at: Ptr, ansi: bool) -> Text {
        Text::at(GuestPtr::<u16>::new(nt_types::wide(at)), ansi)
    }

    pub fn at<T>(at: GuestPtr<T>, ansi: bool) -> Text {
        if ansi { Text::A(at.cast()) } else { Text::W(at.cast()) }
    }

    pub fn is_null(self) -> bool {
        match self {
            Text::A(p) => p.is_null(),
            Text::W(p) => p.is_null(),
        }
    }

    /// The string, to its NUL.
    pub fn read(self) -> W {
        match self {
            Text::A(p) => read_a(p),
            Text::W(p) => read(p),
        }
    }

    /// What the buffer of `max` units (or bytes) holds, to its NUL if there is
    /// one.
    pub fn read_max(self, max: usize) -> W {
        if self.is_null() {
            return new();
        }
        match self {
            Text::A(p) => from_a(GuestSlice::new(p, (0..max).find(|&i| p.add(i).read() == 0).unwrap_or(max))),
            Text::W(p) => of_units((0..max).map(|i| p.add(i).read()).take_while(|&c| c != 0)),
        }
    }

    /// The double-NUL-terminated block (a filter list), as UTF-16 with its
    /// NULs, its final empty string's included; at most [`MAX_BLOCK`] units.
    pub fn read_block(self) -> W {
        if self.is_null() {
            return new();
        }
        match self {
            Text::A(p) => {
                let mut n = 0;
                BlockUnits::new(|i| p.add(i).read()).for_each(|_| n += 1);
                from_a(GuestSlice::new(p, n))
            }
            Text::W(p) => of_units(BlockUnits::new(|i| p.add(i).read())),
        }
    }

    /// Write `s` and a NUL into the buffer of `cap` units (or bytes); false
    /// (and nothing written) when it does not fit.
    pub fn write(self, cap: usize, s: &[u16]) -> bool {
        match self {
            Text::A(p) => write_a(p, cap, s),
            Text::W(p) => write(p, cap, s),
        }
    }

    /// The units (or bytes) that `s` takes with its NUL.
    pub fn needed(self, s: &[u16]) -> usize {
        1 + match self {
            Text::A(_) => to_a(s).len(),
            Text::W(_) => s.len(),
        }
    }
}

/// The units of a block that `unit` reads, to the NUL of its empty string: a
/// NUL at the start, or one after another string's.
struct BlockUnits<F> {
    unit: F,
    next: usize,
    after_nul: bool,
    done: bool,
}

impl<U: Copy + PartialEq + From<u8>, F: Fn(usize) -> U> BlockUnits<F> {
    fn new(unit: F) -> BlockUnits<F> {
        BlockUnits { unit, next: 0, after_nul: true, done: false }
    }
}

impl<U: Copy + PartialEq + From<u8>, F: Fn(usize) -> U> Iterator for BlockUnits<F> {
    type Item = U;

    fn next(&mut self) -> Option<U> {
        if self.done || self.next == MAX_BLOCK {
            return None;
        }
        let c = (self.unit)(self.next);
        self.next += 1;
        let nul = c == U::from(0);
        self.done = nul && self.after_nul;
        self.after_nul = nul;
        Some(c)
    }
}

fn of_units(units: impl Iterator<Item = u16>) -> W {
    let mut w = new();
    w.extend(units);
    w
}

/// The program's NUL-terminated string at `p` (empty for NULL).
pub fn read(p: GuestPtr<u16>) -> W {
    if p.is_null() { new() } else { of_units(ptr::wide_str(p).iter()) }
}

/// Write `s` and a NUL into the program's buffer of `cap` units at `dst`;
/// false (and nothing written) when it does not fit.
pub fn write(dst: GuestPtr<u16>, cap: usize, s: &[u16]) -> bool {
    if dst.is_null() || s.len() + 1 > cap {
        return false;
    }
    write_units(dst, s);
    dst.add(s.len()).write(0);
    true
}

/// Write the units `s` at `dst`, which has room for them.
pub fn write_units(dst: GuestPtr<u16>, s: &[u16]) {
    let out = GuestSlice::new(dst, s.len());
    for (i, &c) in s.iter().enumerate() {
        out.set(i, c);
    }
}

/// The program's ANSI string at `p` (NULL gives an empty string), through
/// the ANSI code page.
pub fn read_a(p: GuestPtr<u8>) -> W {
    if p.is_null() { new() } else { from_a(GuestSlice::new(p, ptr::strlen(p.addr()))) }
}

/// The ANSI text `s`, through the ANSI code page.
pub fn from_a(s: GuestSlice<u8>) -> W {
    if s.is_empty() {
        return new();
    }
    let len = s.len() as i32;
    let n = k::MultiByteToWideChar(CP_ACP, 0, s.ptr(), len, GuestPtr::null(), 0).max(0);
    let mut w = room(n as usize);
    let got = k::MultiByteToWideChar(CP_ACP, 0, s.ptr(), len, start_of_mut(&mut w), n);
    w.truncate(got.max(0) as usize);
    w
}

/// `s` in the ANSI code page, without a NUL.
pub fn to_a(s: &[u16]) -> Vec<u8, ProcessHeap> {
    let mut b = Vec::new_in(ProcessHeap::new());
    if s.is_empty() {
        return b;
    }
    let convert = |out: GuestPtr<u8>, room: i32| {
        let (default, used) = (GuestPtr::null(), GuestPtr::null());
        k::WideCharToMultiByte(CP_ACP, 0, start_of(s), s.len() as i32, out, room, default, used).max(0)
    };
    let n = convert(GuestPtr::null(), 0);
    b.resize(n as usize, 0);
    let got = convert(start_of_mut(&mut b), n);
    b.truncate(got as usize);
    b
}

/// Write `s` as ANSI and a NUL into the program's `cap`-byte buffer;
/// false (nothing written) when it does not fit.
pub fn write_a(dst: GuestPtr<u8>, cap: usize, s: &[u16]) -> bool {
    let b = to_a(s);
    if dst.is_null() || b.len() + 1 > cap {
        return false;
    }
    ptr::write_bytes(dst, &b);
    dst.add(b.len()).write(0);
    true
}

/// `a`, then `b`, then `c`.
pub fn cat(a: &[u16], b: &str, c: &[u16]) -> W {
    let mut w = of(a);
    w.extend(b.encode_utf16());
    w.extend_from_slice(c);
    w
}
