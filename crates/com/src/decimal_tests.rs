//! DECIMAL arithmetic against schoolbook arithmetic on strings of digits.

extern crate std;

use core::cmp::Ordering;
use std::vec::Vec;
use std::{format, vec};

use crate::decimal::{Dec, MAX, MAX_SCALE};
use crate::hr;

/// A natural number, the lowest decimal digit first, no zeros at the end.
type Digits = Vec<u8>;

fn digits(v: u128) -> Digits {
    trim(format!("{v}").bytes().rev().map(|b| b - b'0').collect())
}

fn trim(mut d: Digits) -> Digits {
    while d.last() == Some(&0) {
        d.pop();
    }
    d
}

fn shift(d: &Digits, by: usize) -> Digits {
    if d.is_empty() { vec![] } else { [vec![0; by], d.clone()].concat() }
}

fn add(a: &Digits, b: &Digits) -> Digits {
    let mut out = vec![];
    let mut carry = 0;
    for i in 0..a.len().max(b.len()) + 1 {
        let v = a.get(i).unwrap_or(&0) + b.get(i).unwrap_or(&0) + carry;
        out.push(v % 10);
        carry = v / 10;
    }
    trim(out)
}

fn order(a: &Digits, b: &Digits) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

fn sub(a: &Digits, b: &Digits) -> Digits {
    let mut out = vec![];
    let mut borrow = 0i8;
    for (i, &d) in a.iter().enumerate() {
        let v = d as i8 - *b.get(i).unwrap_or(&0) as i8 - borrow;
        out.push(v.rem_euclid(10) as u8);
        borrow = i8::from(v < 0);
    }
    trim(out)
}

fn mul(a: &Digits, b: &Digits) -> Digits {
    let mut sum = vec![];
    for (i, &d) in b.iter().enumerate() {
        for _ in 0..d {
            sum = add(&sum, &shift(a, i));
        }
    }
    sum
}

/// Numbers of all sizes, from a fixed seed.
struct Source(u64);

impl Source {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn dec(&mut self) -> Dec {
        let wide = (u128::from(self.next()) << 64 | u128::from(self.next())) & MAX;
        // Short, round and full mantissas alike.
        let mant = match self.next() % 5 {
            0 => wide % 1000,
            1 => wide >> (self.next() % 90),
            2 => MAX - wide % 7,
            3 => 5 * 10u128.pow((self.next() % 28) as u32),
            _ => wide,
        };
        Dec { neg: self.next().is_multiple_of(2), scale: (self.next() % 29) as u8, mant }
    }
}

/// Check that `d` is within half a unit of its last place of `num / (den *
/// 10^scale)`, and even when just between two; whether it is exact.
fn near(num: &Digits, den: &Digits, scale: usize, d: Dec, what: &str) -> bool {
    // 2 * num * 10^d.scale against 2 * d.mant * den * 10^scale.
    let exact = mul(&shift(num, d.scale.into()), &digits(2));
    let rounded = mul(&shift(&mul(&digits(d.mant), den), scale), &digits(2));
    let half = shift(den, scale);
    let error = if order(&exact, &rounded).is_ge() { sub(&exact, &rounded) } else { sub(&rounded, &exact) };
    match order(&error, &half) {
        Ordering::Greater => panic!("{what}: {d:?} is off by more than half a unit"),
        Ordering::Equal => assert_eq!(d.mant % 2, 0, "{what}: {d:?} is a tie rounded to odd"),
        Ordering::Less => {}
    }
    error.is_empty()
}

/// Check that `got` is `num / (den * 10^scale)` rounded once: within half a
/// unit of its last place, to the even neighbour when just between two, and
/// with no digit less than would have fitted.
fn check(num: &Digits, den: &Digits, scale: usize, got: Result<Dec, u32>, what: &str) {
    let Ok(d) = got else {
        assert_eq!(got, Err(hr::DISP_E_OVERFLOW), "{what}");
        // Too large even without a fraction: 2 * num >= (2 * MAX + 1) * den * 10^scale.
        let limit = mul(&digits(2 * MAX + 1), &shift(den, scale));
        assert_ne!(order(&mul(num, &digits(2)), &limit), Ordering::Less, "{what}: overflow for a value that fits");
        return;
    };
    assert!(d.mant <= MAX && d.scale <= MAX_SCALE, "{what}");
    let half = shift(den, scale);
    // Zeros at the end may have been dropped from it.
    let mut d = d;
    while d.scale < MAX_SCALE && d.mant <= MAX / 10 && !near(num, den, scale, d, what) {
        d = Dec { scale: d.scale + 1, mant: d.mant * 10, ..d };
    }
    let exact = mul(&shift(num, d.scale.into()), &digits(2));
    if !near(num, den, scale, d, what) && d.scale < MAX_SCALE {
        // One digit more would not have fitted: 20 * num * 10^d.scale >= (2 * MAX + 1) * den * 10^scale.
        let longer = shift(&exact, 1);
        assert_ne!(order(&longer, &mul(&digits(2 * MAX + 1), &half)), Ordering::Less, "{what}: {d:?} dropped a digit");
    }
}

#[test]
fn products_are_exact_or_rounded_once() {
    let mut s = Source(0x9E37_79B9_7F4A_7C15);
    for _ in 0..3000 {
        let (a, b) = (s.dec(), s.dec());
        let r = a.times(b);
        check(
            &mul(&digits(a.mant), &digits(b.mant)),
            &vec![1],
            usize::from(a.scale + b.scale),
            r,
            &format!("{a:?} * {b:?}"),
        );
        assert!(r.is_err() || r.unwrap().neg == (a.neg != b.neg));
    }
}

#[test]
fn quotients_are_exact_or_rounded_once() {
    let mut s = Source(0xD1B5_4A32_D192_ED03);
    for _ in 0..3000 {
        let (a, b) = (s.dec(), s.dec());
        if b.is_zero() {
            continue;
        }
        let (num, den) = (shift(&digits(a.mant), b.scale.into()), shift(&digits(b.mant), a.scale.into()));
        check(&num, &den, 0, a.over(b), &format!("{a:?} / {b:?}"));
    }
    assert_eq!(Dec::from_int(1).unwrap().over(Dec::ZERO), Err(hr::DISP_E_DIVBYZERO));
    assert_eq!(Dec::ZERO.over(Dec::ZERO), Err(hr::DISP_E_DIVBYZERO));
}

#[test]
fn sums_are_exact_or_rounded_once() {
    let mut s = Source(0x94D0_49BB_1331_11EB);
    for _ in 0..3000 {
        let (a, b) = (s.dec(), s.dec());
        let scale = a.scale.max(b.scale);
        let (x, y) =
            (shift(&digits(a.mant), (scale - a.scale).into()), shift(&digits(b.mant), (scale - b.scale).into()));
        let (exact, neg) = if a.neg == b.neg {
            (add(&x, &y), a.neg)
        } else if order(&x, &y).is_ge() {
            (sub(&x, &y), a.neg)
        } else {
            (sub(&y, &x), b.neg)
        };
        let r = a.plus(b);
        check(&exact, &vec![1], scale.into(), r, &format!("{a:?} + {b:?}"));
        if let Ok(r) = r
            && !r.is_zero()
        {
            assert_eq!(r.neg, neg, "{a:?} + {b:?}");
        }
        // The difference is the sum with the other sign, and the order agrees with it.
        assert_eq!(a.minus(b.negated()), r);
        let d = if a.neg == b.neg { order(&x, &y) } else { Ordering::Greater };
        let expected = if x.is_empty() && y.is_empty() {
            Ordering::Equal
        } else if a.neg {
            d.reverse()
        } else {
            d
        };
        assert_eq!(a.compare(b), expected, "{a:?} <> {b:?}");
    }
}

#[test]
fn rounding_goes_to_the_even_neighbour() {
    let d = |mant, scale| Dec { neg: false, scale, mant };
    assert_eq!(d(25, 1).round(0), d(2, 0));
    assert_eq!(d(35, 1).round(0), d(4, 0));
    assert_eq!(d(251, 2).round(0), d(3, 0));
    assert_eq!(d(12345, 4).round(3), d(1234, 3));
    assert_eq!(d(12355, 4).round(3), d(1236, 3));
    assert_eq!(d(12345, 4).round(6), d(12345, 4));
    assert_eq!(d(25, 1).negated().to_int(), -2);
    assert_eq!(d(MAX, 28).round(0), d(8, 0));
}

#[test]
fn integer_parts_go_toward_zero_or_down() {
    let d = |neg, mant, scale| Dec { neg, scale, mant };
    assert_eq!(d(true, 12345, 4).fix(), d(true, 1, 0));
    assert_eq!(d(true, 12345, 4).floor(), d(true, 2, 0));
    assert_eq!(d(false, 12345, 4).floor(), d(false, 1, 0));
    assert_eq!(d(true, 20000, 4).floor(), d(true, 2, 0));
    assert_eq!(d(true, MAX, 0).floor(), d(true, MAX, 0));
    assert_eq!(d(true, MAX, 28).floor(), d(true, 8, 0));
}

#[test]
fn doubles_keep_fifteen_digits_and_floats_seven() {
    let d = |neg, mant, scale| Ok(Dec { neg, scale, mant });
    assert_eq!(Dec::from_f64(0.1, 15), d(false, 1, 1));
    assert_eq!(Dec::from_f64(-2.5, 15), d(true, 25, 1));
    assert_eq!(Dec::from_f64(1.0 / 3.0, 15), d(false, 333_333_333_333_333, 15));
    assert_eq!(Dec::from_f64(f64::from(0.1f32), 7), d(false, 1, 1));
    assert_eq!(Dec::from_f64(1e28, 15), d(false, 10u128.pow(28), 0));
    assert_eq!(Dec::from_f64(1.234e-30, 15), d(false, 0, 0));
    assert_eq!(Dec::from_f64(-1e-40, 15).map(|v| v.mant), Ok(0));
    assert_eq!(Dec::from_f64(0.0, 15), d(false, 0, 0));
    for bad in [1e29, -8e28, f64::INFINITY, f64::NAN] {
        assert_eq!(Dec::from_f64(bad, 15), Err(hr::DISP_E_OVERFLOW), "{bad}");
    }
    assert_eq!(Dec::from_f64(7.9e28, 15).unwrap().to_f64(), 7.9e28);
}

#[test]
fn values_go_to_the_nearest_double_integer_and_currency() {
    let mut s = Source(0x2545_F491_4F6C_DD1D);
    for _ in 0..2000 {
        let a = s.dec();
        let x: f64 = format!("{}{}e-{}", if a.neg { "-" } else { "" }, a.mant, a.scale).parse().unwrap();
        assert_eq!(a.to_f64().to_bits(), x.to_bits(), "{a:?}");
        let i = Dec::from_int(a.to_int()).unwrap();
        near(&digits(a.mant), &vec![1], a.scale.into(), i, &format!("{a:?} to an integer"));
    }
    assert_eq!(Dec::from_cy(-12345), Dec { neg: true, scale: 4, mant: 12345 });
    assert_eq!(Dec::from_cy(i64::MIN).to_cy(), Ok(i64::MIN));
    assert_eq!(Dec { neg: false, scale: 5, mant: 5 }.to_cy(), Ok(0));
    assert_eq!(Dec { neg: false, scale: 5, mant: 15 }.to_cy(), Ok(2));
    assert_eq!(Dec::from_int(3).unwrap().to_cy(), Ok(30000));
    assert_eq!(Dec::from_int(922_337_203_685_478).unwrap().to_cy(), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(Dec { neg: false, scale: 0, mant: MAX }.to_cy(), Err(hr::DISP_E_OVERFLOW));
}

#[test]
fn the_largest_values_round_or_overflow() {
    let d = |mant, scale| Dec { neg: false, scale, mant };
    assert_eq!(d(MAX, 0).plus(d(1, 0)), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(d(MAX, 0).plus(d(4, 1)), Ok(d(MAX, 0)));
    assert_eq!(d(MAX, 0).plus(d(5, 1)), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(d(MAX, 1).plus(d(1, 1)), Ok(d(MAX / 10 + 1, 0)));
    assert_eq!(d(MAX, 0).times(d(10, 0)), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(d(MAX, 28).times(d(1, 28)), Ok(d(8, 28)));
}
