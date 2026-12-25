//! Strings of both widths, and the text on the process heap that shlwapi's
//! own functions build before they copy it out (M11, D1324).

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr};
use shell::text::{Text, TextMut};

use crate::imports::{self as k, ProcessHeap};

/// A guest string: UTF-16 (`wide`) or ANSI bytes, read and written by unit.
#[derive(Clone, Copy)]
pub struct G {
    pub p: u64,
    pub wide: bool,
}

impl G {
    /// The address of unit `i`.
    pub fn at_addr(&self, i: usize) -> u64 {
        self.p + ((i as u64) << u32::from(self.wide))
    }
}

impl Text for G {
    fn at(&self, i: usize) -> u16 {
        let p = self.at_addr(i);
        if self.wide { ptr::read_u16(p) } else { u16::from(ptr::read_u8(p)) }
    }
}

impl TextMut for G {
    fn put(&mut self, i: usize, c: u16) {
        let p = self.at_addr(i);
        if self.wide { ptr::write_u16(p, c) } else { ptr::write_u8(p, c as u8) }
    }
}

pub fn g(p: u64, wide: bool) -> G {
    G { p, wide }
}

/// UTF-16 text on the process heap, without a terminator.
pub type Wide = Vec<u16, ProcessHeap>;

pub const CP_ACP: u32 = 0;

/// Append `units`; `None` without memory.
pub fn push(to: &mut Wide, units: impl IntoIterator<Item = u16>) -> Option<()> {
    for u in units {
        to.try_reserve(1).ok()?;
        to.push(u);
    }
    Some(())
}

pub fn empty() -> Wide {
    Vec::new_in(ProcessHeap::new())
}

/// `n` zeros on the process heap.
pub fn zeros<T: Copy + Default>(n: usize) -> Option<Vec<T, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, T::default());
    Some(v)
}

/// The string at `p` in UTF-16, ANSI through the code page.
pub fn text_of(p: u64, wide: bool) -> Option<Wide> {
    let n = g(p, wide).len();
    if wide {
        let mut v = zeros(n)?;
        ptr::copy(v.as_mut_ptr() as u64, p, 2 * n as u64);
        return Some(v);
    }
    if n == 0 {
        return Some(empty());
    }
    // No byte becomes more than one unit.
    let mut v = zeros(n)?;
    let made = k::MultiByteToWideChar(CP_ACP, 0, p, n as i32, v.as_mut_ptr() as u64, n as i32);
    v.truncate(made.max(0) as usize);
    Some(v)
}

/// `text` in the ANSI code page.
pub fn ansi(text: &[u16]) -> Option<Vec<u8, ProcessHeap>> {
    let (src, n) = (text.as_ptr() as u64, text.len() as i32);
    if n == 0 {
        return zeros(0);
    }
    let need = k::WideCharToMultiByte(CP_ACP, 0, src, n, 0, 0, 0, 0).max(0);
    let mut v = zeros(need as usize)?;
    k::WideCharToMultiByte(CP_ACP, 0, src, n, v.as_mut_ptr() as u64, need, 0, 0);
    Some(v)
}

/// `text` cut to a buffer of `cch` characters of the wanted width, with its
/// terminator: the characters written without it, and whether all of them
/// were. Nothing is written without room or memory.
pub fn put(text: &[u16], dst: u64, cch: usize, wide: bool) -> Option<(usize, bool)> {
    if dst == 0 || cch == 0 {
        return None;
    }
    let mut out = g(dst, wide);
    let all = |len: usize| (len.min(cch - 1), len < cch);
    let (n, whole) = if wide {
        let (n, whole) = all(text.len());
        text[..n].iter().enumerate().for_each(|(i, &u)| out.put(i, u));
        (n, whole)
    } else {
        let bytes = ansi(text)?;
        let (n, whole) = all(bytes.len());
        bytes[..n].iter().enumerate().for_each(|(i, &b)| out.put(i, u16::from(b)));
        (n, whole)
    };
    out.put(n, 0);
    Some((n, whole))
}

/// The characters `text` has in the wanted width.
pub fn width(text: &[u16], wide: bool) -> Option<usize> {
    if wide { Some(text.len()) } else { ansi(text).map(|b| b.len()) }
}

/// The address of a value of the caller's, as `u64`.
pub fn addr_of<T>(v: &mut T) -> u64 {
    GuestPtr::<u8>::new(ptr::addr_of(v)).addr()
}

/// A heap copy of a string of either width with its terminator.
pub fn copy_of(p: u64, wide: bool) -> Option<k::HeapBlock> {
    let bytes = (g(p, wide).len() as u64 + 1) << u32::from(wide);
    let b = k::HeapBlock::new(bytes)?;
    ptr::copy(b.addr(), p, bytes);
    Some(b)
}

/// The upper or lower case of a unit, by `LCMapString`'s simple mapping; a
/// byte's through its character in the code page, and as it is when that
/// has no such byte.
pub fn mapped(wide: bool, upper: bool) -> impl Fn(u16) -> u16 {
    const LOCALE_INVARIANT: u32 = 0x7F;
    // LCMAP_UPPERCASE, LCMAP_LOWERCASE.
    let flags = if upper { 0x200 } else { 0x100 };
    move |c| {
        let mut unit = [c];
        if !wide {
            let mut byte = [c as u8];
            if k::MultiByteToWideChar(CP_ACP, 0, addr_of(&mut byte), 1, addr_of(&mut unit), 1) != 1 {
                return c;
            }
        }
        let mut out = [0u16];
        if k::LCMapStringW(LOCALE_INVARIANT, flags, addr_of(&mut unit), 1, addr_of(&mut out), 1) != 1 {
            return c;
        }
        if wide {
            return out[0];
        }
        match ansi(&out) {
            Some(b) if b.len() == 1 && (b[0] != b'?' || c == u16::from(b'?')) => u16::from(b[0]),
            _ => c,
        }
    }
}
