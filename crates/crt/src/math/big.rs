//! Bounded exact magnitudes, independently derived for Task 10 (D123).
//!
//! A binary64 product has at most 106 significant bits. Aligning it with
//! any binary64 addend needs fewer than 4,352 bits, even across the full
//! subnormal-to-maximum-finite exponent range. No allocation or FP arithmetic.

use core::cmp::Ordering;

#[derive(Clone, Debug)]
pub(super) struct Big {
    words: [u64; 68],
    len: usize,
}

impl Big {
    pub fn new(value: u128, shift: usize) -> Self {
        let mut out = Self { words: [0; 68], len: 0 };
        for i in 0..2 {
            let word = (value >> (64 * i)) as u64;
            if word == 0 {
                continue;
            }
            let at = shift / 64 + i;
            let off = shift % 64;
            out.words[at] |= word << off;
            out.len = out.len.max(at + 1);
            if off != 0 && word >> (64 - off) != 0 {
                out.words[at + 1] |= word >> (64 - off);
                out.len = out.len.max(at + 2);
            }
        }
        out
    }

    pub fn bits(&self) -> usize {
        if self.len == 0 { 0 } else { 64 * self.len - self.words[self.len - 1].leading_zeros() as usize }
    }

    pub fn cmp(&self, other: &Self) -> Ordering {
        self.len
            .cmp(&other.len)
            .then_with(|| self.words[..self.len].iter().rev().cmp(other.words[..other.len].iter().rev()))
    }

    pub fn add(&mut self, other: &Self) {
        let mut carry = false;
        self.len = self.len.max(other.len);
        for i in 0..self.len {
            let (a, c1) = self.words[i].overflowing_add(other.words[i]);
            let (b, c2) = a.overflowing_add(u64::from(carry));
            self.words[i] = b;
            carry = c1 || c2;
        }
        if carry {
            self.words[self.len] = 1;
            self.len += 1;
        }
    }

    /// Subtract a magnitude known not to exceed this one.
    pub fn sub(&mut self, other: &Self) {
        debug_assert!(self.cmp(other) != Ordering::Less);
        let mut borrow = false;
        for i in 0..self.len {
            let (a, b1) = self.words[i].overflowing_sub(other.words[i]);
            let (b, b2) = a.overflowing_sub(u64::from(borrow));
            self.words[i] = b;
            borrow = b1 || b2;
        }
        debug_assert!(!borrow);
        while self.len != 0 && self.words[self.len - 1] == 0 {
            self.len -= 1;
        }
    }

    pub fn bit(&self, bit: usize) -> bool {
        bit / 64 < self.len && self.words[bit / 64] & (1u64 << (bit % 64)) != 0
    }

    /// Whether any bit strictly below `end` is nonzero.
    pub fn sticky(&self, end: usize) -> bool {
        let whole = (end / 64).min(self.len);
        self.words[..whole].iter().any(|&w| w != 0)
            || (whole < self.len && !end.is_multiple_of(64) && self.words[whole] & ((1u64 << (end % 64)) - 1) != 0)
    }

    pub fn shifted(&self, shift: usize) -> u64 {
        let at = shift / 64;
        if at >= self.len {
            return 0;
        }
        let off = shift % 64;
        let mut out = self.words[at] >> off;
        if off != 0 && at + 1 < self.len {
            out |= self.words[at + 1] << (64 - off);
        }
        out
    }
}
