//! msvcp140's multiprecision helpers `_MP_Get`, `_MP_Add`, `_MP_Mul` and
//! `_MP_Rem` (D796): the arithmetic `<random>` uses for a 64-bit
//! `linear_congruential_engine` whose product does not fit 64 bits.
//!
//! The header declares only `_MP_arr`, `unsigned long long[_MP_len]` with
//! `_MP_len` 5, and calls the four functions in one sequence:
//! `_MP_Mul(w, prev, a)`, `_MP_Add(w, c)`, `_MP_Rem(w, m)`, then
//! `_MP_Get(w)`, which is `(a * prev + c) mod m`. What the array holds
//! between the calls is the DLL's own business, as no inlined code reads
//! it. Ours (inferred, not Microsoft's digit layout): the value in the
//! first three words, least significant first, modulo 2^192; the last two
//! words are zero.

/// `_MP_len`.
pub const MP_LEN: usize = 5;

/// `_MP_arr`.
pub type MpArr = [u64; MP_LEN];

fn value_words(w: &MpArr) -> [u64; 3] {
    [w[0], w[1], w[2]]
}

fn store(w: &mut MpArr, words: [u64; 3]) {
    *w = [words[0], words[1], words[2], 0, 0];
}

/// `unsigned long long _MP_Get(_MP_arr)`: the value's low 64 bits.
pub fn get(w: &MpArr) -> u64 {
    w[0]
}

/// `void _MP_Add(_MP_arr, unsigned long long)`: the value plus `v`.
pub fn add(w: &mut MpArr, v: u64) {
    let mut words = value_words(w);
    let (lo, carry) = words[0].overflowing_add(v);
    words[0] = lo;
    if carry {
        let (mid, carry) = words[1].overflowing_add(1);
        words[1] = mid;
        if carry {
            words[2] = words[2].wrapping_add(1);
        }
    }
    store(w, words);
}

/// `void _MP_Mul(_MP_arr, unsigned long long, unsigned long long)`: the
/// array becomes `u * v`, whatever it held.
pub fn mul(w: &mut MpArr, u: u64, v: u64) {
    let p = u128::from(u) * u128::from(v);
    store(w, [p as u64, (p >> 64) as u64, 0]);
}

/// `void _MP_Rem(_MP_arr, unsigned long long)`: the value modulo `m`. A
/// modulus of 0 is not one `<random>` passes (it treats `m == 0` as
/// 2^64 itself); here it means 2^64 too (inferred).
pub fn rem(w: &mut MpArr, m: u64) {
    let words = value_words(w);
    if m == 0 {
        store(w, [words[0], 0, 0]);
        return;
    }
    let m = u128::from(m);
    let mut r = 0u128;
    for &d in words.iter().rev() {
        // r < m < 2^64, so the shifted value fits 128 bits.
        r = ((r << 64) | u128::from(d)) % m;
    }
    store(w, [r as u64, 0, 0]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(prev: u64, a: u64, c: u64, m: u64) -> u64 {
        let mut w = [0xdead_beef; MP_LEN];
        mul(&mut w, prev, a);
        add(&mut w, c);
        rem(&mut w, m);
        get(&w)
    }

    fn reference(prev: u64, a: u64, c: u64, m: u64) -> u64 {
        // (prev * a + c) < 2^128 for 64-bit operands.
        ((u128::from(prev) * u128::from(a) + u128::from(c)) % u128::from(m)) as u64
    }

    #[test]
    fn the_header_sequence_is_a_mod_m() {
        let cases = [
            (1, 48271, 0, 2_147_483_647),
            (u64::MAX, u64::MAX, u64::MAX, u64::MAX - 58),
            (0x0123_4567_89ab_cdef, 6_364_136_223_846_793_005, 1_442_695_040_888_963_407, 0xffff_ffff_ffff_ffc5),
            (12345, 0, 7, 10),
            (u64::MAX, 2, 0, 3),
            (7, 9, 0, 1),
        ];
        for (prev, a, c, m) in cases {
            assert_eq!(lcg(prev, a, c, m), reference(prev, a, c, m), "{prev} {a} {c} {m}");
        }
        // A small pseudo-random sweep.
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..2000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let (prev, a, c) = (x, x.rotate_left(17), x.rotate_left(41));
            let m = (x.rotate_left(29) | 1).max(2);
            assert_eq!(lcg(prev, a, c, m), reference(prev, a, c, m));
        }
    }

    #[test]
    fn add_carries_and_mul_resets() {
        let mut w = [0; MP_LEN];
        mul(&mut w, u64::MAX, u64::MAX);
        assert_eq!(w, [1, u64::MAX - 1, 0, 0, 0]);
        add(&mut w, u64::MAX);
        assert_eq!(w, [0, u64::MAX, 0, 0, 0]);
        add(&mut w, 0);
        add(&mut w, 1);
        assert_eq!(w, [1, u64::MAX, 0, 0, 0]);
        let mut w = [0, u64::MAX, 0, 9, 9];
        add(&mut w, u64::MAX);
        add(&mut w, 1);
        assert_eq!(w, [0, 0, 1, 0, 0]);
        rem(&mut w, 0);
        assert_eq!(w, [0; MP_LEN]);
        let mut w = [5, 0, 1, 0, 0];
        rem(&mut w, 7);
        // 2^128 + 5 mod 7: 2^128 = (2^3)^42 * 4 = 4 (mod 7).
        assert_eq!(w, [2, 0, 0, 0, 0]);
        assert_eq!(get(&[42, 1, 2, 3, 4]), 42);
    }
}
