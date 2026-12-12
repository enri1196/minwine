//! D829: the fast paths answer exactly what the existing paths answer.
//!
//! Every comparison is of whole outcomes (bits, flags, error kind) of the
//! public function against the same function with the fast path off.
extern crate std;
use std::vec::Vec;

use super::super::circular::circular_with;
use super::super::elementary::{atan_wide, elementary_with, log_wide};
use super::super::exponential::exponential_series;
use super::super::logarithm::logarithm_with;
use super::super::wide::Wide;
use super::super::{Format, Function, Outcome, Rounding};
use super::*;

/// xorshift64*, deterministic.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const FORMATS: [Format; 2] = [Format::Binary64, Format::Binary32];

std::thread_local! {
    static SINGLE: core::cell::Cell<bool> = const { core::cell::Cell::new(true) };
}

/// Whether binary32 arguments try the Q62 paths first (the tests switch
/// them off to compare the Q124 paths' binary32 answers too).
pub(super) fn single_on() -> bool {
    SINGLE.with(core::cell::Cell::get)
}

/// The runs: binary64; binary32 through the Q62 paths; binary32 through
/// the Q124 paths alone.
const RUNS: [(Format, bool, &str); 3] = [
    (Format::Binary64, true, "binary64"),
    (Format::Binary32, true, "binary32"),
    (Format::Binary32, false, "binary32/Q124"),
];
const NEAREST: Rounding = Rounding::NearestEven;
const DIRECTED: [Rounding; 3] = [Rounding::Up, Rounding::Down, Rounding::TowardZero];

/// A value of format `f` with a random unbiased exponent in `lo..=hi`
/// (clamped to the format's normal range), a random fraction and the
/// given sign (`None`: random).
fn value(f: Format, rng: &mut Rng, lo: i32, hi: i32, negative: Option<bool>) -> u64 {
    let e = (lo + rng.below((hi - lo + 1) as u64) as i32).clamp(1 - f.bias(), f.bias());
    let negative = negative.unwrap_or_else(|| rng.next() & 1 == 0);
    let sign = if negative { f.sign() } else { 0 };
    sign | (((e + f.bias()) as u64) << f.fraction()) | (rng.next() & f.fraction_mask())
}

/// Values next to 1 (both sides) and to other interesting points.
fn near(rng: &mut Rng, centre: u64) -> u64 {
    let step = rng.below(1 << 12);
    if rng.next() & 1 == 0 { centre + step } else { centre - step }
}

fn one(f: Format) -> u64 {
    (f.bias() as u64) << f.fraction()
}

/// Fast against slow for one function on `inputs`: all outcomes equal;
/// returns how many the fast path answered (`answered` probes it).
fn agree(
    name: &str,
    inputs: &[(u64, u64)],
    public: impl Fn(u64, u64, Rounding) -> Outcome,
    slow: impl Fn(u64, u64, Rounding) -> Outcome,
    answered: impl Fn(u64, u64) -> bool,
) -> usize {
    let mut count = 0;
    for &(x, y) in inputs {
        assert_eq!(public(x, y, NEAREST), slow(x, y, NEAREST), "{name} {x:#x} {y:#x}");
        if answered(x, y) {
            count += 1;
        }
    }
    // Directed modes never take the fast paths: still equal, on a sample.
    for &(x, y) in inputs.iter().step_by(97) {
        for mode in DIRECTED {
            assert_eq!(public(x, y, mode), slow(x, y, mode), "{name} {x:#x} {y:#x} {mode:?}");
        }
    }
    count
}

// ------------------------------------------------------------ inputs

fn log_inputs(f: Format, n: usize, seed: u64) -> Vec<(u64, u64)> {
    let mut rng = Rng(seed);
    (0..n)
        .map(|i| {
            let x = match i % 4 {
                0 => near(&mut rng, one(f)),
                1 => value(f, &mut rng, -4, 4, Some(false)),
                2 => value(f, &mut rng, -f.bias() + 1, f.bias(), Some(false)),
                // Subnormal.
                _ => rng.next() & f.fraction_mask() | 1,
            };
            (x, 0)
        })
        .collect()
}

fn pow_inputs(f: Format, n: usize, seed: u64) -> Vec<(u64, u64)> {
    let mut rng = Rng(seed);
    (0..n)
        .map(|i| {
            let x = match i % 5 {
                0 => near(&mut rng, one(f)),
                _ => value(f, &mut rng, -40, 40, Some(false)),
            };
            let y = match i % 7 {
                // Small integers, both signs (and negative bases with them).
                0 => {
                    let k = 2 + rng.below(30) as i32;
                    let k = if rng.next() & 1 == 0 { k } else { -k };
                    let bits = Wide::integer(k).pack(f, NEAREST).bits;
                    return (x | if rng.next() & 1 == 0 { f.sign() } else { 0 }, bits);
                }
                1 => value(f, &mut rng, 6, 12, None),
                _ => value(f, &mut rng, -12, 6, None),
            };
            (x, y)
        })
        .collect()
}

fn exp2_inputs(f: Format, n: usize, seed: u64) -> Vec<(u64, u64)> {
    let mut rng = Rng(seed);
    (0..n).map(|i| (value(f, &mut rng, -56 + (i as i32 % 68), -56 + (i as i32 % 68), Some(i % 2 == 1)), 0)).collect()
}

/// `exp` arguments, 2^-56 to 2^6 (binary32 overflows past 88.7), both
/// signs: D827's path for binary64, the Q62 one for binary32.
fn exp_inputs(f: Format, n: usize, seed: u64) -> Vec<(u64, u64)> {
    let mut rng = Rng(seed);
    (0..n).map(|i| (value(f, &mut rng, -56 + (i as i32 % 63), -56 + (i as i32 % 63), Some(i % 2 == 1)), 0)).collect()
}

/// Trig arguments: moderate, large (Cody-Waite up to 2^24), huge (to the
/// top of the format) and next to multiples of pi/2.
fn trig_inputs(f: Format, n: usize, seed: u64) -> Vec<(u64, u64)> {
    let mut rng = Rng(seed);
    let half_pi = core::f64::consts::FRAC_PI_2;
    (0..n)
        .map(|i| {
            let negative = rng.next() & 1 == 0;
            let x = match i % 6 {
                0 | 1 => value(f, &mut rng, -16, 4, Some(negative)),
                2 => value(f, &mut rng, 4, 24, Some(negative)),
                3 => value(f, &mut rng, 24, f.bias(), Some(negative)),
                4 => value(f, &mut rng, -30, -12, Some(negative)),
                _ => {
                    // The value nearest k pi/2 and its neighbours.
                    let k = 1 + rng.below(1 << 20);
                    let target = k as f64 * half_pi;
                    let bits = match f {
                        Format::Binary64 => target.to_bits(),
                        Format::Binary32 => u64::from((target as f32).to_bits()),
                    };
                    let bits = near(&mut rng, bits) & !f.sign();
                    if negative { bits | f.sign() } else { bits }
                }
            };
            (x, 0)
        })
        .collect()
}

fn atan_inputs(f: Format, n: usize, seed: u64) -> Vec<(u64, u64)> {
    let mut rng = Rng(seed);
    (0..n)
        .map(|i| {
            let negative = rng.next() & 1 == 0;
            let x = match i % 3 {
                0 => near(&mut rng, one(f)) | if negative { f.sign() } else { 0 },
                _ => value(f, &mut rng, -40, 40, Some(negative)),
            };
            (x, 0)
        })
        .collect()
}

fn atan2_inputs(f: Format, n: usize, seed: u64) -> Vec<(u64, u64)> {
    let mut rng = Rng(seed);
    (0..n)
        .map(|i| {
            let ey = -30 + rng.below(61) as i32;
            let gap = match i % 4 {
                0 => -70 + rng.below(141) as i32,
                _ => -8 + rng.below(17) as i32,
            };
            let y = value(f, &mut rng, ey, ey, None);
            let x = value(f, &mut rng, ey - gap, ey - gap, None);
            (y, x)
        })
        .collect()
}

fn inverse_sine_inputs(f: Format, n: usize, seed: u64) -> Vec<(u64, u64)> {
    let mut rng = Rng(seed);
    (0..n)
        .map(|i| {
            let negative = rng.next() & 1 == 0;
            let sign = if negative { f.sign() } else { 0 };
            let x = match i % 3 {
                // Just below 1.
                0 => (one(f) - 1 - rng.below(1 << 14)) | sign,
                _ => value(f, &mut rng, -40, -1, Some(negative)),
            };
            (x, 0)
        })
        .collect()
}

// ------------------------------------------------------------ per function

/// Runs every function on `n` inputs per format; returns the counts the
/// fast paths answered, per (function, format).
fn run_all(n: usize, seed: u64) -> Vec<(&'static str, &'static str, usize, usize)> {
    let mut out = Vec::new();
    for (f, single, label) in RUNS {
        SINGLE.with(|s| s.set(single));
        for fun in [Function::Log, Function::Log2, Function::Log10] {
            let inputs = log_inputs(f, n, seed ^ fun as u64);
            let count = agree(
                fun.name(),
                &inputs,
                |x, _, m| logarithm_with(f, fun, x, m, true),
                |x, _, m| logarithm_with(f, fun, x, m, false),
                |x, _| log_nearest(f, fun, x, WINDOW).is_some(),
            );
            out.push((fun.name(), label, count, inputs.len()));
        }
        let inputs = pow_inputs(f, n, seed ^ 0x51);
        let count = agree(
            "pow",
            &inputs,
            |x, y, m| elementary_with(f, Function::Pow, x, y, m, true),
            |x, y, m| elementary_with(f, Function::Pow, x, y, m, false),
            |x, y| pow_nearest(f, f.magnitude(x), y, WINDOW).is_some(),
        );
        out.push(("pow", label, count, inputs.len()));
        let inputs = exp2_inputs(f, n, seed ^ 0x52);
        let count = agree(
            "exp2",
            &inputs,
            |x, _, m| super::super::exponential::exponential(f, Function::Exp2, x, m),
            |x, _, m| exponential_series(f, Function::Exp2, x, m),
            |x, _| exp2_nearest(f, x, WINDOW).is_some(),
        );
        out.push(("exp2", label, count, inputs.len()));
        let inputs = exp_inputs(f, n, seed ^ 0x57);
        let count = agree(
            "exp",
            &inputs,
            |x, _, m| super::super::exponential::exponential(f, Function::Exp, x, m),
            |x, _, m| exponential_series(f, Function::Exp, x, m),
            |x, _| match f {
                Format::Binary32 if single_on() => super::single::exp_nearest(x, WINDOW).is_some(),
                _ => super::super::exp_fast::exp_nearest(f, x, super::super::exp_fast::WINDOW).is_some(),
            },
        );
        out.push(("exp", label, count, inputs.len()));
        for fun in [Function::Sin, Function::Cos, Function::Tan] {
            let inputs = trig_inputs(f, n, seed ^ 0x53 ^ fun as u64);
            let count = agree(
                fun.name(),
                &inputs,
                |x, _, m| circular_with(f, fun, x, m, true),
                |x, _, m| circular_with(f, fun, x, m, false),
                |x, _| {
                    let b = super::super::convert(f, Format::Binary64, x, super::super::Environment::NEAREST).bits;
                    circular_nearest(f, fun, b, WINDOW).is_some()
                },
            );
            out.push((fun.name(), label, count, inputs.len()));
        }
        let inputs = atan_inputs(f, n, seed ^ 0x54);
        let count = agree(
            "atan",
            &inputs,
            |x, _, m| elementary_with(f, Function::Atan, x, 0, m, true),
            |x, _, m| elementary_with(f, Function::Atan, x, 0, m, false),
            |x, _| atan_nearest(f, x, WINDOW).is_some(),
        );
        out.push(("atan", label, count, inputs.len()));
        let inputs = atan2_inputs(f, n, seed ^ 0x55);
        let count = agree(
            "atan2",
            &inputs,
            |y, x, m| elementary_with(f, Function::Atan2, y, x, m, true),
            |y, x, m| elementary_with(f, Function::Atan2, y, x, m, false),
            |y, x| atan2_nearest(f, y, x, WINDOW).is_some(),
        );
        out.push(("atan2", label, count, inputs.len()));
        for fun in [Function::Asin, Function::Acos] {
            let inputs = inverse_sine_inputs(f, n, seed ^ 0x56 ^ fun as u64);
            let count = agree(
                fun.name(),
                &inputs,
                |x, _, m| elementary_with(f, fun, x, 0, m, true),
                |x, _, m| elementary_with(f, fun, x, 0, m, false),
                |x, _| inverse_sine_nearest(f, fun, x, WINDOW).is_some(),
            );
            out.push((fun.name(), label, count, inputs.len()));
        }
    }
    SINGLE.with(|s| s.set(true));
    out
}

/// Where a fast path answers, it answers the existing path's outcome, and
/// it answers most of its inputs.
#[test]
fn fast_paths_agree_with_the_existing_paths() {
    for (name, f, count, n) in run_all(1_500, 0x9E37_79B9_7F4A_7C15) {
        // pow's inputs include |y| beyond the path's range; trig's include
        // huge arguments (answered too) and asin/acos values next to 1.
        assert!(count * 2 > n, "{name} {f}: answered {count} of {n}");
    }
}

/// The large comparison (D829's evidence): 1,000,000 inputs per function
/// and format (`MINWINE_FAST_N` sets another count). `cargo test -p crt
/// --release -- --ignored large_comparison --nocapture`.
#[test]
#[ignore = "minutes in a release build; run by hand for the record"]
fn large_comparison() {
    let n = std::env::var("MINWINE_FAST_N").ok().and_then(|v| v.parse().ok()).unwrap_or(1_000_000);
    for (name, f, count, n) in run_all(n, 0xD1B5_4A32_D192_ED03) {
        std::println!("{name:6} {f:13}: {n} inputs equal, fast path answered {count}");
    }
}

/// The ambiguous-rounding fallback: with a window of 2^-58 (binary64) or
/// 2^-29 (binary32), one value in 16 or so sits inside it; those go to the
/// existing path. Every decision taken is still the existing path's.
#[test]
fn close_calls_take_the_existing_path() {
    for (f, window) in [(Format::Binary64, 58), (Format::Binary32, 29)] {
        let (mut declined, mut decided) = (0, 0);
        let mut count = |answer: Option<u64>, full: Option<u64>, slow: Outcome| match answer {
            Some(bits) => {
                decided += 1;
                assert_eq!(bits, slow.bits);
            }
            None if full.is_some() => declined += 1,
            None => {}
        };
        for (x, _) in log_inputs(f, 1_000, 7) {
            let slow = logarithm_with(f, Function::Log, x, NEAREST, false);
            count(log_nearest(f, Function::Log, x, window), log_nearest(f, Function::Log, x, WINDOW), slow);
        }
        for (x, y) in pow_inputs(f, 1_000, 8) {
            let slow = elementary_with(f, Function::Pow, x, y, NEAREST, false);
            let sign = if slow.bits & f.sign() != 0 { f.sign() } else { 0 };
            let answer = pow_nearest(f, f.magnitude(x), y, window).map(|b| b | sign);
            // Exact powers never reach the fast path.
            if slow.flags & super::super::INEXACT != 0 {
                count(answer, pow_nearest(f, f.magnitude(x), y, WINDOW), slow);
            }
        }
        for (x, _) in trig_inputs(f, 1_000, 9) {
            let b = super::super::convert(f, Format::Binary64, x, super::super::Environment::NEAREST).bits;
            let slow = circular_with(f, Function::Sin, x, NEAREST, false);
            count(circular_nearest(f, Function::Sin, b, window), circular_nearest(f, Function::Sin, b, WINDOW), slow);
        }
        for (y, x) in atan2_inputs(f, 1_000, 10) {
            let slow = elementary_with(f, Function::Atan2, y, x, NEAREST, false);
            count(atan2_nearest(f, y, x, window), atan2_nearest(f, y, x, WINDOW), slow);
        }
        assert!(declined > 20 && decided > 1_000, "{f:?}: {declined} declined, {decided} decided");
    }
}

/// Special values, subnormals, the format's edges: fast and slow agree
/// (the fast paths decline them or answer alike). NaNs stop in
/// `evaluate` before these functions.
#[test]
fn edges_agree() {
    let edges64: [f64; 30] = [
        10.0,
        100.0,
        1000.0,
        0.25,
        -2.0,
        87.0,
        0.0,
        -0.0,
        1.0,
        -1.0,
        2.0,
        0.5,
        -0.5,
        3.0,
        f64::MIN_POSITIVE,
        5e-324,
        -5e-324,
        f64::MAX,
        -f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        709.78,
        -745.1,
        1e300,
        1e-300,
        core::f64::consts::FRAC_PI_2,
        core::f64::consts::PI,
        1e22,
        16777216.0,
        0.999_999_999,
    ];
    for f in FORMATS {
        let bits = |v: f64| match f {
            Format::Binary64 => v.to_bits(),
            Format::Binary32 => u64::from((v as f32).to_bits()),
        };
        for &v in &edges64 {
            let x = bits(v);
            for mode in [NEAREST, Rounding::Up] {
                for fun in [Function::Log, Function::Log2, Function::Log10] {
                    let fast = logarithm_with(f, fun, x, mode, true);
                    assert_eq!(fast, logarithm_with(f, fun, x, mode, false), "{} {f:?} {v}", fun.name());
                }
                let fast = super::super::exponential::exponential(f, Function::Exp2, x, mode);
                assert_eq!(fast, exponential_series(f, Function::Exp2, x, mode), "exp2 {f:?} {v}");
                for fun in [Function::Sin, Function::Cos, Function::Tan] {
                    let fast = circular_with(f, fun, x, mode, true);
                    assert_eq!(fast, circular_with(f, fun, x, mode, false), "{} {f:?} {v}", fun.name());
                }
                for fun in [Function::Atan, Function::Asin, Function::Acos] {
                    let fast = elementary_with(f, fun, x, 0, mode, true);
                    assert_eq!(fast, elementary_with(f, fun, x, 0, mode, false), "{} {f:?} {v}", fun.name());
                }
                for &w in &edges64 {
                    let y = bits(w);
                    for fun in [Function::Pow, Function::Atan2] {
                        // evaluate answers pow(x, 0) and pow(1, y) itself.
                        if fun == Function::Pow && (f.magnitude(y) == 0 || x == one(f)) {
                            continue;
                        }
                        let fast = elementary_with(f, fun, x, y, mode, true);
                        assert_eq!(fast, elementary_with(f, fun, x, y, mode, false), "{} {f:?} {v} {w}", fun.name());
                    }
                }
            }
        }
    }
}

/// The tables against the independent existing evaluations (D126, D128).
#[test]
fn tables_agree_with_the_existing_series() {
    let to_q124 = |w: Wide| w.to_scaled(124);
    for (j, &r) in LOG_RECIP.iter().enumerate() {
        let ln = log_wide(Wide::new(u128::from(r), 120 - 10, false));
        let expected = -to_q124(ln);
        assert!(LOG_RECIP_LN[j].abs_diff(expected) < 1 << 10, "ln R[{j}]");
    }
    for (j, &a) in ATAN_TABLE.iter().enumerate() {
        let expected = if j == 0 { 0 } else { to_q124(atan_wide(Wide::new(j as u128, 120 - 6, false))) };
        assert!(a.abs_diff(expected) < 1 << 10, "atan {j}/64");
    }
    assert_eq!(LN2_Q124 >> 4, super::super::logarithm_constants::LN2);
    assert_eq!(LN2_Q116, LN2_Q124 >> 8);
    assert_eq!(HALF_PI_Q124 >> 4, super::super::elementary_constants::HALF_PI);
    assert_eq!(PI_Q124 >> 4, super::super::elementary_constants::PI);
    // pi/2 split for the reduction.
    assert_eq!(HALF_PI_HI_Q100, HALF_PI_Q124 >> 24);
}

/// The two integer helpers within their stated bounds.
#[test]
fn division_and_root_bounds() {
    let mut rng = Rng(0x1234_5678);
    for _ in 0..20_000 {
        let n = (u128::from(rng.next()) << 64 | u128::from(rng.next())) >> rng.below(120);
        let d = (u128::from(rng.next()) << 64 | u128::from(rng.next())) >> rng.below(120);
        if n == 0 || d == 0 {
            continue;
        }
        let (q, e) = divide(n, d);
        assert!((1 << 125..1 << 127).contains(&q), "{n:#x}/{d:#x}");
        // Exact: n 2^-e / d, compared against q (within 32 units).
        let (nn, sn) = (n << n.leading_zeros(), n.leading_zeros() as i32);
        let dd = d << d.leading_zeros();
        // n / d = (nn / dd) 2^(sd - sn): q 2^e = (nn / dd) 2^(sd - sn), so
        // q = nn 2^k / dd with k = sd - sn - e, here 125 or 126.
        let k = d.leading_zeros() as i32 - sn - e;
        assert!(k == 125 || k == 126 || k == 127, "{k}");
        // floor(nn 2^k / dd) via 256-bit long division by shifting.
        let exact = long_quotient(nn, k as u32, dd);
        assert!(q.abs_diff(exact) < 32, "{n:#x}/{d:#x}: {q:#x} vs {exact:#x}");
    }
    for _ in 0..20_000 {
        let v = (u128::from(rng.next()) << 64 | u128::from(rng.next())) >> rng.below(126);
        if v == 0 {
            continue;
        }
        let e = -(rng.below(200) as i32);
        let (s, se) = square_root(v, e);
        assert!(((1 << 126) - 64..=1 << 127).contains(&s));
        // s^2 2^(2 se) against v 2^e: compare s against the integer root of
        // v 2^(e - 2 se) (an integer shift of v, exact when non-negative).
        let shift = e - 2 * se;
        assert!((0..=128 + 127).contains(&shift));
        let root = big_isqrt(v, shift as u32);
        assert!(s.abs_diff(root) <= 24, "sqrt {v:#x} 2^{e}: {s:#x} vs {root:#x}");
    }
}

/// `floor(n 2^k / d)` for `k <= 127`, `d >= 2^127`, by restoring division.
fn long_quotient(n: u128, k: u32, d: u128) -> u128 {
    // (n 2^k) as 256 bits, divided bit by bit.
    let (mut high, mut low) = if k == 0 { (0, n) } else { (n >> (128 - k), n << k) };
    let mut quotient = 0u128;
    let mut remainder = 0u128;
    for _ in 0..256 {
        let top = high >> 127;
        high = (high << 1) | (low >> 127);
        low <<= 1;
        let carry = remainder >> 127;
        remainder = (remainder << 1) | top;
        quotient <<= 1;
        if carry != 0 || remainder >= d {
            remainder = remainder.wrapping_sub(d);
            quotient |= 1;
        }
    }
    quotient
}

/// `floor(sqrt(v 2^shift))` for `v 2^shift < 2^256`.
fn big_isqrt(v: u128, shift: u32) -> u128 {
    // Binary search on the root (at most 2^128).
    let square_at_most = |r: u128| {
        let (high, low) = wide(r, r);
        let (vh, vl) = if shift == 0 {
            (0, v)
        } else if shift < 128 {
            (v >> (128 - shift), v << shift)
        } else {
            (v << (shift - 128), 0)
        };
        (high, low) <= (vh, vl)
    };
    let (mut lo, mut hi) = (0u128, u128::MAX);
    while lo < hi {
        let mid = lo + (hi - lo) / 2 + 1;
        if square_at_most(mid) { lo = mid } else { hi = mid - 1 }
    }
    lo
}

/// Host-side cost per call (release build), for the record:
/// `cargo test -p crt --release -- --ignored cost_per_call --nocapture`.
#[test]
#[ignore = "timing, by hand"]
fn cost_per_call() {
    use super::super::{Environment, Operations, evaluate};
    struct NoSqrt;
    impl Operations for NoSqrt {
        fn sqrt(&self, _: Format, _: u64, _: Rounding) -> Outcome {
            unreachable!()
        }
    }
    let f = Format::Binary32;
    let xs: Vec<u64> = (0..1024).map(|i| u64::from((0.01f32 + i as f32 * 0.0039).to_bits())).collect();
    let ys: Vec<u64> = (0..1024).map(|i| u64::from((-3.0f32 + i as f32 * 0.0058).to_bits())).collect();
    let us: Vec<u64> = (0..1024).map(|i| u64::from((-0.99f32 + i as f32 * 0.0019).to_bits())).collect();
    let time = |name: &str, g: &dyn Fn(usize) -> u64| {
        let n = 2_000_000;
        let start = std::time::Instant::now();
        let mut acc = 0u64;
        for i in 0..n {
            acc = acc.wrapping_add(g(i & 1023));
        }
        let ns = start.elapsed().as_nanos() as f64 / n as f64;
        std::println!("{name:28} {ns:8.1} ns  ({acc:x})");
    };
    let env = Environment::NEAREST;
    time("evaluate expf", &|i| evaluate(f, Function::Exp, [xs[i], 0, 0], 0, env, &NoSqrt).bits);
    time("evaluate powf", &|i| evaluate(f, Function::Pow, [xs[i], ys[i], 0], 0, env, &NoSqrt).bits);
    time("evaluate sinf", &|i| evaluate(f, Function::Sin, [ys[i], 0, 0], 0, env, &NoSqrt).bits);
    time("evaluate logf", &|i| evaluate(f, Function::Log, [xs[i], 0, 0], 0, env, &NoSqrt).bits);
    time("evaluate atan2f", &|i| evaluate(f, Function::Atan2, [xs[i], ys[i], 0], 0, env, &NoSqrt).bits);
    time("evaluate acosf", &|i| evaluate(f, Function::Acos, [us[i], 0, 0], 0, env, &NoSqrt).bits);
    time("evaluate tanf", &|i| evaluate(f, Function::Tan, [ys[i], 0, 0], 0, env, &NoSqrt).bits);
    time("evaluate asinf", &|i| evaluate(f, Function::Asin, [us[i], 0, 0], 0, env, &NoSqrt).bits);
    time("evaluate exp2f", &|i| evaluate(f, Function::Exp2, [ys[i], 0, 0], 0, env, &NoSqrt).bits);
    time("evaluate pow f64", &|i| {
        let x = f64::from(f32::from_bits(xs[i] as u32)).to_bits();
        let y = f64::from(f32::from_bits(ys[i] as u32)).to_bits();
        evaluate(Format::Binary64, Function::Pow, [x, y, 0], 0, env, &NoSqrt).bits
    });
    time("divide", &|i| divide(u128::from(xs[i]) << 70, u128::from(ys[i]) << 40).0 as u64);
}

/// D829's `small` without a `Big` against the `Big` one: random magnitudes
/// of every length, exponents across both formats' ranges and past them,
/// every rounding mode.
#[test]
fn small_agrees_with_pack() {
    use super::super::{small, small_big};
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for i in 0..400_000u32 {
        let length = rng.below(129) as u32;
        let m = if length == 0 { 0 } else { (u128::from(rng.next()) << 64 | u128::from(rng.next())) >> (128 - length) };
        let e = rng.below(2600) as i32 - 1300 - length as i32 / 2;
        let neg = i & 1 != 0;
        for f in FORMATS {
            for mode in [NEAREST, Rounding::NearestAway, Rounding::Up, Rounding::Down, Rounding::TowardZero] {
                assert_eq!(small(f, m, e, neg, mode), small_big(f, m, e, neg, mode), "{f:?} {m:#x} {e} {neg} {mode:?}");
            }
        }
    }
}
