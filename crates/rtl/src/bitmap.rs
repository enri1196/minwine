//! The `RTL_BITMAP` and `RTL_BITMAP_EX` functions (D1275).
//!
//! ```c
//! typedef struct { ULONG SizeOfBitMap; PULONG Buffer; } RTL_BITMAP;
//! typedef struct { ULONG64 SizeOfBitMap; PULONG64 Buffer; } RTL_BITMAP_EX;
//! ```
//!
//! Bit `n` is bit `n % 32` of `ULONG` `n / 32`. Behaviour from Learn (wdm.h's
//! bitmap functions) and phnt's notes: a range question about no bits or
//! about bits outside the bitmap is FALSE (or `0xFFFFFFFF` as a count), a
//! search starts at the hint and wraps once, and `*AllBits` writes whole
//! `ULONG`s.

use crate::field;
use crate::mem::{At, Memory};

/// `RTL_BITMAP`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RtlBitmap<P> {
    pub size_of_bit_map: u32,
    pub buffer: P,
}

/// `RTL_BITMAP_EX` (64-bit processes only).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RtlBitmapEx {
    pub size_of_bit_map: u64,
    pub buffer: u64,
}

/// `RTL_BITMAP_RUN`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RtlBitmapRun {
    pub starting_index: u32,
    pub number_of_bits: u32,
}

const _: () = assert!(size_of::<RtlBitmap<u64>>() == 16 && size_of::<RtlBitmap<u32>>() == 8);
const _: () = assert!(size_of::<RtlBitmapEx>() == 16 && size_of::<RtlBitmapRun>() == 8);

/// A bitmap: its bits, and where its buffer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bitmap {
    pub bits: u64,
    pub buffer: u64,
}

/// "Not found", and the count of a range that is not in the bitmap; the
/// 32-bit functions return its low half.
pub const NONE: u64 = u64::MAX;

/// The bits `at % 32 ..` of a `ULONG`, at most `len` of them.
const fn mask(shift: u64, len: u64) -> u32 {
    let ones = if len >= 32 { u32::MAX } else { (1 << len) - 1 };
    ones << shift
}

/// The `ULONG`s that `len` bits from `start` lie in: each one's index and the
/// bits of it in the range.
pub fn words(start: u64, len: u64) -> impl Iterator<Item = (u64, u32)> {
    let end = start + len;
    let mut at = start;
    core::iter::from_fn(move || {
        if at >= end {
            return None;
        }
        let shift = at % 32;
        let n = (32 - shift).min(end - at);
        let word = (at / 32, mask(shift, n));
        at += n;
        Some(word)
    })
}

impl Bitmap {
    /// The `RTL_BITMAP` at `header`.
    pub fn load<M: Memory>(m: &M, header: u64) -> Bitmap {
        type H<M> = RtlBitmap<<M as Memory>::Ptr>;
        let bits = m.get(field!(header, H<M>, size_of_bit_map));
        Bitmap { bits: u64::from(bits), buffer: m.ptr(field!(header, H<M>, buffer)) }
    }

    /// The `RTL_BITMAP_EX` at `header`.
    pub fn load_ex<M: Memory>(m: &M, header: u64) -> Bitmap {
        Bitmap {
            bits: m.get(field!(header, RtlBitmapEx, size_of_bit_map)),
            buffer: m.get(field!(header, RtlBitmapEx, buffer)),
        }
    }

    /// `RtlInitializeBitMap`.
    pub fn store<M: Memory>(self, m: &mut M, header: u64) {
        type H<M> = RtlBitmap<<M as Memory>::Ptr>;
        m.set(field!(header, H<M>, size_of_bit_map), self.bits as u32);
        m.set_ptr(field!(header, H<M>, buffer), self.buffer);
    }

    /// `RtlInitializeBitMapEx`.
    pub fn store_ex<M: Memory>(self, m: &mut M, header: u64) {
        m.set(field!(header, RtlBitmapEx, size_of_bit_map), self.bits);
        m.set(field!(header, RtlBitmapEx, buffer), self.buffer);
    }

    /// `ULONG` `i` of the buffer.
    fn word_at(self, i: u64) -> At<u32> {
        At::new(self.buffer).add(i)
    }

    /// The byte that holds bit `bit`.
    fn byte_at(self, bit: u64) -> At<u8> {
        At::new(self.buffer).add(bit / 8)
    }

    /// `ULONG` `i`, with the bits that are `value` as ones.
    fn word<M: Memory>(self, m: &M, i: u64, value: bool) -> u32 {
        let w = m.get(self.word_at(i));
        if value { w } else { !w }
    }

    /// `RtlTestBit`; `bit` is not checked, as in Windows.
    pub fn test<M: Memory>(self, m: &M, bit: u64) -> bool {
        m.get(self.byte_at(bit)) >> (bit % 8) & 1 != 0
    }

    /// `RtlSetBit` and `RtlClearBit`.
    pub fn assign<M: Memory>(self, m: &mut M, bit: u64, value: bool) {
        self.assign_run(m, bit, 1, value)
    }

    /// `RtlSetAllBits` and `RtlClearAllBits`: whole `ULONG`s.
    pub fn assign_all<M: Memory>(self, m: &mut M, value: bool) {
        m.fill(self.buffer, self.bits.div_ceil(32) * 4, if value { 0xFF } else { 0 })
    }

    /// `RtlSetBits` and `RtlClearBits`. Only the bytes that hold bits of the
    /// run are touched.
    pub fn assign_run<M: Memory>(self, m: &mut M, start: u64, len: u64, value: bool) {
        let end = start + len;
        let mut at = start;
        while at < end {
            let byte = self.byte_at(at);
            if at.is_multiple_of(8) && end - at >= 8 {
                let whole = (end - at) / 8;
                m.fill(byte.addr(), whole, if value { 0xFF } else { 0 });
                at += 8 * whole;
                continue;
            }
            let n = (8 - at % 8).min(end - at);
            let bits = mask(at % 8, n) as u8;
            let old = m.get(byte);
            m.set(byte, if value { old | bits } else { old & !bits });
            at += n;
        }
    }

    /// Is the range not empty, and inside the bitmap?
    fn contains(self, start: u64, len: u64) -> bool {
        len != 0 && start < self.bits && len <= self.bits - start
    }

    /// `RtlAreBitsSet` and `RtlAreBitsClear`.
    pub fn is_run<M: Memory>(self, m: &M, start: u64, len: u64, value: bool) -> bool {
        self.contains(start, len) && words(start, len).all(|(i, bits)| self.word(m, i, value) & bits == bits)
    }

    /// `RtlNumberOfSetBits` and `RtlNumberOfClearBits`.
    pub fn count<M: Memory>(self, m: &M, value: bool) -> u64 {
        self.count_words(m, 0, self.bits, value)
    }

    fn count_words<M: Memory>(self, m: &M, start: u64, len: u64, value: bool) -> u64 {
        words(start, len).map(|(i, bits)| u64::from((self.word(m, i, value) & bits).count_ones())).sum()
    }

    /// `RtlNumberOfSetBitsInRange` and `RtlNumberOfClearBitsInRange`:
    /// [`NONE`] for an empty range or one outside the bitmap.
    pub fn count_run<M: Memory>(self, m: &M, start: u64, len: u64, value: bool) -> u64 {
        if self.contains(start, len) { self.count_words(m, start, len, value) } else { NONE }
    }

    /// The first bit in `from..end` that is `value`, or `end`.
    fn next<M: Memory>(self, m: &M, from: u64, end: u64, value: bool) -> u64 {
        if from >= end {
            return end;
        }
        words(from, end - from)
            .find_map(|(i, bits)| {
                let w = self.word(m, i, value) & bits;
                (w != 0).then(|| 32 * i + u64::from(w.trailing_zeros()))
            })
            .unwrap_or(end)
    }

    /// One past the last bit below `end` that is `value`, or 0.
    fn last<M: Memory>(self, m: &M, end: u64, value: bool) -> u64 {
        let mut end = end;
        while end != 0 {
            let i = (end - 1) / 32;
            let w = self.word(m, i, value) & mask(0, end - 32 * i);
            if w != 0 {
                return 32 * i + 32 - u64::from(w.leading_zeros());
            }
            end = 32 * i;
        }
        0
    }

    /// The clear runs that start at or after `from`, in order: start and
    /// length.
    fn clear_runs<M: Memory>(self, m: &M, from: u64) -> impl Iterator<Item = (u64, u64)> {
        let mut at = from;
        core::iter::from_fn(move || {
            let start = self.next(m, at, self.bits, false);
            if start >= self.bits {
                return None;
            }
            at = self.next(m, start, self.bits, true);
            Some((start, at - start))
        })
    }

    /// The first `len` bits of `value` in a row in `from..end`.
    fn find_in<M: Memory>(self, m: &M, from: u64, end: u64, len: u64, value: bool) -> Option<u64> {
        let mut at = from;
        loop {
            let start = self.next(m, at, end, value);
            if start >= end || len > end - start {
                return None;
            }
            let stop = self.next(m, start, start + len, !value);
            if stop == start + len {
                return Some(start);
            }
            at = stop;
        }
    }

    /// `RtlFindSetBits` and `RtlFindClearBits`: where `len` bits of `value`
    /// start, or [`NONE`]. The search goes from `hint` to the end, then from
    /// the start to runs that begin before `hint`; a hint outside the
    /// bitmap is 0. For no bits it is the hint, rounded down to a byte
    /// (phnt).
    pub fn find<M: Memory>(self, m: &M, len: u64, hint: u64, value: bool) -> u64 {
        let hint = if hint < self.bits { hint } else { 0 };
        if len == 0 {
            return hint & !7;
        }
        if len > self.bits {
            return NONE;
        }
        if let Some(at) = self.find_in(m, hint, self.bits, len, value) {
            return at;
        }
        if hint == 0 {
            return NONE;
        }
        self.find_in(m, 0, (hint + len).min(self.bits), len, value).unwrap_or(NONE)
    }

    /// `RtlFindClearBitsAndSet` and `RtlFindSetBitsAndClear`.
    pub fn find_and_flip<M: Memory>(self, m: &mut M, len: u64, hint: u64, value: bool) -> u64 {
        let at = self.find(m, len, hint, value);
        if at != NONE {
            self.assign_run(m, at, len, !value);
        }
        at
    }

    /// `RtlFindNextForwardRunClear`: the clear run that `from` is in, from
    /// `from` on, or the next one.
    pub fn next_clear_run<M: Memory>(self, m: &M, from: u64) -> Option<(u64, u64)> {
        self.clear_runs(m, from).next()
    }

    /// `RtlFindLastBackwardRunClear`: the clear run that `from` is in, up to
    /// `from`, or the one before it.
    pub fn previous_clear_run<M: Memory>(self, m: &M, from: u64) -> Option<(u64, u64)> {
        let end = self.last(m, from.saturating_add(1).min(self.bits), false);
        if end == 0 {
            return None;
        }
        let start = self.last(m, end, true);
        Some((start, end - start))
    }

    /// `RtlFindLongestRunClear`: the first of the longest.
    pub fn longest_clear_run<M: Memory>(self, m: &M) -> Option<(u64, u64)> {
        self.clear_runs(m, 0).reduce(|best, run| if run.1 > best.1 { run } else { best })
    }

    /// `RtlFindClearRuns` into the `RTL_BITMAP_RUN`s (`StartingIndex`,
    /// `NumberOfBits`) at `runs`: the first `room` clear runs, or the longest
    /// ones, longest first. How many were stored.
    pub fn find_clear_runs<M: Memory>(self, m: &mut M, runs: u64, room: u32, longest: bool) -> u32 {
        let run = |i: u32| At::<RtlBitmapRun>::new(runs).add(u64::from(i)).addr();
        let mut n = 0u32;
        let mut from = 0;
        while longest || n < room {
            let Some((start, len)) = self.next_clear_run(m, from) else { break };
            from = start + len;
            // Where it goes: behind every run at least as long.
            let mut at = n;
            while longest && at > 0 && u64::from(m.get(field!(run(at - 1), RtlBitmapRun, number_of_bits))) < len {
                at -= 1;
            }
            if at >= room {
                continue;
            }
            let last = n.min(room - 1);
            m.copy(run(at + 1), run(at), run(last) - run(at));
            m.set(field!(run(at), RtlBitmapRun, starting_index), start as u32);
            m.set(field!(run(at), RtlBitmapRun, number_of_bits), len as u32);
            n = (n + 1).min(room);
        }
        n
    }

    /// 32 bits or fewer from `start`.
    fn get<M: Memory>(self, m: &M, start: u64, len: u64) -> u32 {
        let mut out = 0u64;
        let mut filled = 0;
        for (i, bits) in words(start, len) {
            out |= u64::from((self.word(m, i, true) & bits) >> bits.trailing_zeros()) << filled;
            filled += bits.count_ones();
        }
        out as u32
    }

    fn put<M: Memory>(self, m: &mut M, start: u64, len: u64, value: u32) {
        let mut value = u64::from(value);
        for (i, bits) in words(start, len) {
            let old = self.word(m, i, true);
            m.set(self.word_at(i), old & !bits | (value << bits.trailing_zeros()) as u32 & bits);
            value >>= bits.count_ones();
        }
    }

    /// `len` bits from bit `from` of `self` to bit `to` of `dst`, as many as
    /// both have.
    fn copy_run<M: Memory>(self, m: &mut M, from: u64, dst: Bitmap, to: u64, len: u64) {
        let len = len.min(self.bits.saturating_sub(from)).min(dst.bits.saturating_sub(to));
        let mut at = 0;
        while at < len {
            let n = (len - at).min(32);
            let bits = self.get(m, from + at, n);
            dst.put(m, to + at, n, bits);
            at += n;
        }
    }

    /// `RtlCopyBitMap`: all of `self` to bit `target` of `dst` on.
    pub fn copy_to<M: Memory>(self, m: &mut M, dst: Bitmap, target: u64) {
        self.copy_run(m, 0, dst, target, self.bits)
    }

    /// `RtlExtractBitMap`: `len` bits from bit `target` of `self` to the
    /// start of `dst`.
    pub fn extract_to<M: Memory>(self, m: &mut M, dst: Bitmap, target: u64, len: u64) {
        self.copy_run(m, target, dst, 0, len)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::{Fake, Lcg};

    fn map(m: &mut Fake<u64>, bits: u64) -> Bitmap {
        let b = Bitmap { bits, buffer: m.alloc(bits.div_ceil(32) * 4) };
        b.assign_all(m, false);
        b
    }

    fn model(m: &Fake<u64>, b: Bitmap) -> Vec<bool> {
        (0..b.bits).map(|i| b.test(m, i)).collect()
    }

    #[test]
    fn headers_have_the_layout_of_each_width() {
        let b = Bitmap { bits: 33, buffer: 0x1234_5678 };
        let mut m = Fake::<u64>::default();
        let h = m.alloc(16);
        b.store(&mut m, h);
        assert_eq!((&m.at(h, 4), &m.at(h + 8, 8)), (&&[33, 0, 0, 0][..], &&[0x78, 0x56, 0x34, 0x12, 0, 0, 0, 0][..]));
        assert_eq!(Bitmap::load(&m, h), b);
        b.store_ex(&mut m, h);
        assert_eq!(m.at(h, 16), [33, 0, 0, 0, 0, 0, 0, 0, 0x78, 0x56, 0x34, 0x12, 0, 0, 0, 0]);
        assert_eq!(Bitmap::load_ex(&m, h), b);
        let mut m = Fake::<u32>::default();
        let h = m.alloc(8);
        b.store(&mut m, h);
        assert_eq!(m.at(h, 8), [33, 0, 0, 0, 0x78, 0x56, 0x34, 0x12]);
        assert_eq!(Bitmap::load(&m, h), b);
    }

    #[test]
    fn every_operation_agrees_with_a_vector_of_bools() {
        let mut r = Lcg(7);
        for bits in [1u64, 7, 8, 31, 32, 33, 64, 95, 200] {
            let mut m = Fake::<u64>::default();
            let b = map(&mut m, bits);
            for _ in 0..300 {
                let start = u64::from(r.below(bits as u32));
                let len = u64::from(r.below((bits - start) as u32 + 1));
                let value = r.below(2) == 0;
                let mut want = model(&m, b);
                want[start as usize..(start + len) as usize].fill(value);
                b.assign_run(&mut m, start, len, value);
                assert_eq!(model(&m, b), want);

                let hint = u64::from(r.below(bits as u32 + 3));
                let n = 1 + u64::from(r.below(12));
                let run = |at: u64| (at..at + n).all(|i| want.get(i as usize) == Some(&value));
                let h = if hint < bits { hint } else { 0 };
                let found = (h..bits).find(|&i| run(i)).or_else(|| (0..h).find(|&i| run(i))).unwrap_or(NONE);
                assert_eq!(b.find(&m, n, hint, value), found, "bits {bits} n {n} hint {hint}");

                let of = |v| want.iter().filter(|&&x| x == v).count() as u64;
                assert_eq!((b.count(&m, true), b.count(&m, false)), (of(true), of(false)));
                if len != 0 {
                    let part = &want[start as usize..(start + len) as usize];
                    assert_eq!(b.is_run(&m, start, len, value), part.iter().all(|&x| x == value));
                    let n = part.iter().filter(|&&x| !x).count() as u64;
                    assert_eq!(b.count_run(&m, start, len, false), n);
                }

                let next = (start..bits).find(|&i| !want[i as usize]);
                let next = next.map(|s| (s, (s..bits).take_while(|&i| !want[i as usize]).count() as u64));
                assert_eq!(b.next_clear_run(&m, start), next);
                let back = (0..=start).rev().find(|&i| !want[i as usize]);
                let back = back.map(|e| {
                    let n = (0..=e).rev().take_while(|&i| !want[i as usize]).count() as u64;
                    (e + 1 - n, n)
                });
                assert_eq!(b.previous_clear_run(&m, start), back);
            }
        }
    }

    #[test]
    fn ranges_that_are_empty_or_outside_are_refused() {
        let mut m = Fake::<u64>::default();
        let b = map(&mut m, 40);
        assert!(b.is_run(&m, 0, 40, false) && b.is_run(&m, 39, 1, false));
        for (start, len) in [(0, 0), (39, 2), (40, 1), (0, 41), (u64::MAX, 2), (1, u64::MAX)] {
            assert!(!b.is_run(&m, start, len, false), "{start} {len}");
            assert_eq!(b.count_run(&m, start, len, false), NONE);
        }
        assert_eq!(b.find(&m, 41, 0, false), NONE);
        assert_eq!(b.find(&m, 0, 21, false), 16, "a byte boundary");
        assert_eq!(b.find(&m, 0, 40, false), 0, "a hint outside is 0");
        assert_eq!(b.previous_clear_run(&m, u64::MAX), Some((0, 40)));
        assert_eq!(b.next_clear_run(&m, 40), None);
    }

    #[test]
    fn all_bits_are_whole_ulongs_and_runs_only_their_bytes() {
        let mut m = Fake::<u64>::default();
        let b = Bitmap { bits: 33, buffer: m.alloc(16) };
        b.assign_all(&mut m, true);
        assert_eq!(m.at(b.buffer, 9), [255, 255, 255, 255, 255, 255, 255, 255, 0xCC]);
        b.assign_all(&mut m, false);
        assert_eq!(b.count(&m, true), 0);
        let b = Bitmap { bits: 0, buffer: 0 };
        b.assign_all(&mut m, true);
        assert_eq!((b.count(&m, true), b.find(&m, 1, 0, true)), (0, NONE));
    }

    #[test]
    fn find_and_flip_takes_the_run() {
        let mut m = Fake::<u64>::default();
        let b = map(&mut m, 64);
        b.assign_run(&mut m, 0, 10, true);
        assert_eq!(b.find_and_flip(&mut m, 5, 0, false), 10);
        assert_eq!(b.find_and_flip(&mut m, 5, 0, false), 15);
        assert_eq!(b.find_and_flip(&mut m, 60, 0, false), NONE);
        assert_eq!(b.count(&m, true), 20);
        assert_eq!(b.find_and_flip(&mut m, 20, 3, true), 0, "wrapped past the hint");
        assert_eq!(b.count(&m, true), 0);
    }

    #[test]
    fn clear_runs_in_order_or_longest_first() {
        let mut m = Fake::<u64>::default();
        let b = map(&mut m, 100);
        b.assign_all(&mut m, true);
        for (s, n) in [(3, 2), (10, 7), (20, 1), (40, 30), (98, 2)] {
            b.assign_run(&mut m, s, n, false);
        }
        let runs = m.alloc(8 * 8);
        let word = |i: u64| At::<u32>::new(runs).add(i);
        let read = |m: &Fake<u64>, n: u32| -> Vec<(u32, u32)> {
            (0..u64::from(n)).map(|i| (m.get(word(2 * i)), m.get(word(2 * i + 1)))).collect()
        };
        assert_eq!(b.find_clear_runs(&mut m, runs, 8, false), 5);
        assert_eq!(read(&m, 5), [(3, 2), (10, 7), (20, 1), (40, 30), (98, 2)]);
        assert_eq!(b.find_clear_runs(&mut m, runs, 2, false), 2);
        assert_eq!(read(&m, 2), [(3, 2), (10, 7)]);
        assert_eq!(b.find_clear_runs(&mut m, runs, 8, true), 5);
        assert_eq!(read(&m, 5), [(40, 30), (10, 7), (3, 2), (98, 2), (20, 1)]);
        m.set(word(6), 0xAAAA);
        assert_eq!(b.find_clear_runs(&mut m, runs, 3, true), 3);
        assert_eq!(read(&m, 4)[..3], [(40, 30), (10, 7), (3, 2)]);
        assert_eq!(m.get(word(6)), 0xAAAA, "nothing past the array");
        assert_eq!(b.find_clear_runs(&mut m, runs, 0, true), 0);
        assert_eq!(b.longest_clear_run(&m), Some((40, 30)));
        b.assign_all(&mut m, true);
        assert_eq!(b.longest_clear_run(&m), None);
    }

    #[test]
    fn copies_stop_at_the_shorter_bitmap() {
        let mut m = Fake::<u64>::default();
        let mut r = Lcg(3);
        for _ in 0..200 {
            let a = map(&mut m, 1 + u64::from(r.below(150)));
            let b = map(&mut m, 1 + u64::from(r.below(150)));
            for i in 0..a.bits {
                a.assign(&mut m, i, r.below(2) == 0);
            }
            b.assign_all(&mut m, r.below(2) == 0);
            let (src, mut want) = (model(&m, a), model(&m, b));
            let at = r.below(b.bits as u32 + 5) as usize;
            for (d, s) in want.iter_mut().skip(at).zip(&src) {
                *d = *s;
            }
            a.copy_to(&mut m, b, at as u64);
            assert_eq!(model(&m, b), want);
            let (from, n) = (r.below(a.bits as u32 + 5) as usize, r.below(160) as usize);
            for (d, s) in want.iter_mut().zip(src.iter().skip(from).take(n)) {
                *d = *s;
            }
            a.extract_to(&mut m, b, from as u64, n as u64);
            assert_eq!(model(&m, b), want);
        }
    }

    #[test]
    fn words_cover_a_range_once() {
        let all: Vec<_> = words(30, 36).collect();
        assert_eq!(all, [(0, 0xC000_0000), (1, u32::MAX), (2, 3)]);
        assert_eq!(words(5, 0).count(), 0);
        assert_eq!(words(4, 3).collect::<Vec<_>>(), [(0, 0x70)]);
    }
}
