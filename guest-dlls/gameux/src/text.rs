//! UTF-16 strings with a NUL at the end.

use alloc::vec::Vec;

use guest_common::ptr::{start_of, wide_str};

use crate::GuestPtr;
use crate::error::HResult;
use crate::imports::{self as k, ProcessHeap};

/// `s` in UTF-16 with a NUL.
pub const fn w<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() + 1 == N);
    let mut o = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        o[i] = b[i] as u16;
        i += 1;
    }
    o
}

/// A string of this DLL's own.
pub struct Text(Vec<u16, ProcessHeap>);

impl Text {
    /// Room for `units`, all of them NUL.
    pub fn zeroed(units: usize) -> Result<Text, HResult> {
        let mut t = Vec::new_in(ProcessHeap::new());
        t.try_reserve_exact(units).map_err(|_| HResult::E_OUTOFMEMORY)?;
        t.resize(units, 0);
        Ok(Text(t))
    }

    pub fn units_mut(&mut self) -> &mut [u16] {
        &mut self.0
    }

    /// For a function that reads it.
    pub fn at(&self) -> GuestPtr<u16> {
        start_of(&self.0)
    }
}

/// Are they the same path, but for case?
pub fn same_path(a: &Text, b: GuestPtr<u16>) -> bool {
    /// `CSTR_EQUAL`.
    const EQUAL: i32 = 2;
    k::CompareStringOrdinal(a.at(), -1, b, -1, 1) == EQUAL
}

/// The folder of the file at `path`: what stands before the last separator, and
/// that separator too if the folder is a root. Without a separator it is empty.
pub fn folder_of(path: GuestPtr<u16>) -> Result<Text, HResult> {
    let is = |c: u16, of: &[u8]| of.iter().any(|&b| u16::from(b) == c);
    let path = wide_str(path);
    let last = path.iter().enumerate().filter(|&(_, c)| is(c, b"\\/")).last();
    let units = last.map_or(0, |(at, _)| {
        let root = at == 0 || is(path.get(at - 1), b":");
        if root { at + 1 } else { at }
    });
    let mut folder = Text::zeroed(units + 1)?;
    folder.units_mut().iter_mut().zip(path.iter().take(units)).for_each(|(to, c)| *to = c);
    Ok(folder)
}
