//! The common dialogs' pure rules (M9 Task 46, D753), for comdlg32.dll.
//!
//! `no_std`, no allocator, no `unsafe`: the guest DLL hands these
//! functions slices it copied out of guest memory and a [`Sink`] to write
//! into, and the host tests them. The pieces:
//!
//! - [`err`]: `CommDlgExtendedError`'s codes (SDK `cderr.h`);
//! - [`filter`]: the `desc\0pattern\0…\0\0` filter strings, the chosen
//!   filter's default extension, and matching names against a filter;
//! - [`name`]: a typed name resolved against the current folder, quoted
//!   multi-select names, wildcards, the characters a name cannot hold,
//!   and the default extension's rule;
//! - [`result`]: what `lpstrFile`, `nFileOffset` and `nFileExtension`
//!   hold for one file or several, and `FNERR_BUFFERTOOSMALL`'s size;
//! - [`color`]: the colour dialog's basic colours and its spectrum and
//!   luminance bar arithmetic, over `shell`'s HLS conversions (D738);
//! - [`browse`]: the folder tree's paths and new names (D1127);
//! - [`font`]: the font dialog's sizes and the points ↔ `lfHeight`
//!   conversion.

#![no_std]

pub mod browse;
pub mod color;
pub mod err;
pub mod filter;
pub mod font;
pub mod name;
pub mod result;

#[cfg(test)]
mod tests;

/// Somewhere to write UTF-16 units: a fixed buffer ([`Buf`]), or the guest
/// DLL's heap vector.
pub trait Sink {
    /// Append `c`; false when there is no room (the unit is dropped).
    fn push(&mut self, c: u16) -> bool;

    /// Append every unit of `s`; false when one did not fit.
    fn extend(&mut self, s: &[u16]) -> bool {
        s.iter().all(|&c| self.push(c))
    }
}

/// A fixed buffer of `N` units, for paths and names.
#[derive(Clone)]
pub struct Buf<const N: usize> {
    u: [u16; N],
    len: usize,
}

impl<const N: usize> Default for Buf<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> core::fmt::Debug for Buf<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for c in char::decode_utf16(self.units().iter().copied()) {
            write!(f, "{}", c.unwrap_or('\u{FFFD}'))?;
        }
        Ok(())
    }
}

impl<const N: usize> Buf<N> {
    pub const fn new() -> Self {
        Buf { u: [0; N], len: 0 }
    }

    /// A buffer holding `s` (cut at `N` units).
    pub fn of(s: &[u16]) -> Self {
        let mut b = Self::new();
        b.extend(s);
        b
    }

    /// The units written.
    pub fn units(&self) -> &[u16] {
        &self.u[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Cut to `n` units.
    pub fn truncate(&mut self, n: usize) {
        self.len = self.len.min(n);
    }

    pub fn last(&self) -> Option<u16> {
        self.units().last().copied()
    }
}

impl<const N: usize> Sink for Buf<N> {
    fn push(&mut self, c: u16) -> bool {
        if self.len >= N {
            return false;
        }
        self.u[self.len] = c;
        self.len += 1;
        true
    }
}

/// `c` as a unit (ASCII only).
pub const fn u(c: u8) -> u16 {
    c as u16
}

/// `c` in upper case when it is an ASCII letter (names compare without
/// regard to case; other letters compare as they are, inferred).
pub fn fold(c: u16) -> u16 {
    if (u(b'a')..=u(b'z')).contains(&c) { c - 32 } else { c }
}

/// Whether `a` and `b` are equal without regard to ASCII case.
pub fn eq_fold(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| fold(x) == fold(y))
}
