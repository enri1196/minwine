//! D829: the fast paths answer exactly what the existing paths answer.
//!
//! Every comparison is of whole outcomes (bits, flags, error kind) of the
//! public function against the same function with the fast path off.
extern crate std;
use std::vec::Vec;

use super::super::circular::circular_with;
use super::super::elementary::{atan_wide, elementary_with, log_wide};
use super::super::exponential::{exp_wide, exp2_wide, exponential_series};
use super::super::fast_constants::{EXP2_Q124, RSQRT_SEED};
use super::super::logarithm::logarithm_with;
use super::super::wide::Wide;
use super::super::{Environment, Format, Function, Operations, Outcome, Rounding, evaluate};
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

std::thread_local! {
    static DOUBLE: core::cell::Cell<bool> = const { core::cell::Cell::new(true) };
    static DOUBLE_WINDOW: core::cell::Cell<u32> = const { core::cell::Cell::new(0) };
}

/// Whether binary64 arguments try the 64-bit first tier ([`super::double`]).
pub(super) fn double_on() -> bool {
    DOUBLE.with(core::cell::Cell::get)
}

/// The first tier's window: the caller's, or a narrower one a test sets
/// (nonzero) to force declines.
pub(super) fn double_window(window: u32) -> u32 {
    match DOUBLE_WINDOW.with(core::cell::Cell::get) {
        0 => window,
        w => w,
    }
}

/// The runs: each format through its first tier (binary64's 64-bit paths,
/// binary32's Q62 ones), then through the Q124 paths alone.
const RUNS: [(Format, bool, &str); 4] = [
    (Format::Binary64, true, "binary64"),
    (Format::Binary64, false, "binary64/Q124"),
    (Format::Binary32, true, "binary32"),
    (Format::Binary32, false, "binary32/Q124"),
];

/// Switches the first tier of `f` on or off for this thread.
fn first_tier(f: Format, on: bool) {
    match f {
        Format::Binary64 => DOUBLE.with(|s| s.set(on)),
        Format::Binary32 => SINGLE.with(|s| s.set(on)),
    }
}

/// Whether the first tier of `f` is on.
fn first_on(f: Format) -> bool {
    match f {
        Format::Binary64 => double_on(),
        Format::Binary32 => single_on(),
    }
}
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
/// returns how many the first tier answered and how many any fast path
/// answered (`answered` probes both, in that order).
fn agree(
    name: &str,
    inputs: &[(u64, u64)],
    public: impl Fn(u64, u64, Rounding) -> Outcome,
    slow: impl Fn(u64, u64, Rounding) -> Outcome,
    answered: impl Fn(u64, u64) -> (bool, bool),
) -> (usize, usize) {
    let mut count = (0, 0);
    for &(x, y) in inputs {
        assert_eq!(public(x, y, NEAREST), slow(x, y, NEAREST), "{name} {x:#x} {y:#x}");
        let (first, any) = answered(x, y);
        count.0 += usize::from(first);
        count.1 += usize::from(any);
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

/// Whether the first tier of `f` (binary64's 64-bit paths, binary32's Q62
/// ones), when on, answers `fun` at `(x, y)` (`pow`: base and exponent;
/// `atan2`: `y` then `x`).
fn first_answers(f: Format, fun: Function, x: u64, y: u64) -> bool {
    if !first_on(f) {
        return false;
    }
    let b = super::super::convert(f, Format::Binary64, x, super::super::Environment::NEAREST).bits;
    match (f, fun) {
        (Format::Binary64, Function::Log | Function::Log2 | Function::Log10) => double::log_nearest(fun, x, WINDOW),
        (Format::Binary64, Function::Pow) => double::pow_nearest(f.magnitude(x), y, WINDOW),
        (Format::Binary64, Function::Exp2) => double::exp2_nearest(x, WINDOW),
        (Format::Binary64, Function::Exp) => double::exp_nearest(x, WINDOW),
        (Format::Binary64, Function::Sin | Function::Cos | Function::Tan) => {
            reduce(b).and_then(|(q, r, err, negative)| double::circular_nearest(fun, q, r, err, negative, WINDOW))
        }
        (Format::Binary64, Function::Atan) => double::atan_nearest(x, WINDOW),
        (Format::Binary64, Function::Atan2) => double::atan2_nearest(x, y, WINDOW),
        (Format::Binary64, Function::Asin | Function::Acos) => double::inverse_sine_nearest(fun, x, WINDOW),
        (_, Function::Log | Function::Log2 | Function::Log10) => single::log_nearest(fun, x, WINDOW),
        (_, Function::Pow) => single::pow_nearest(f.magnitude(x), y, WINDOW),
        (_, Function::Exp2) => single::exp2_nearest(x, WINDOW),
        (_, Function::Exp) => single::exp_nearest(x, WINDOW),
        (_, Function::Sin | Function::Cos | Function::Tan) => single::circular_nearest(fun, b, WINDOW),
        (_, Function::Atan) => single::atan_nearest(x, WINDOW),
        (_, Function::Atan2) => single::atan2_nearest(x, y, WINDOW),
        (_, Function::Asin | Function::Acos) => single::inverse_sine_nearest(fun, x, WINDOW),
        _ => unreachable!(),
    }
    .is_some()
}

/// Whether any fast path (first tier or Q124) answers `fun` at `(x, y)`.
fn any_answers(f: Format, fun: Function, x: u64, y: u64) -> bool {
    match fun {
        Function::Log | Function::Log2 | Function::Log10 => log_nearest(f, fun, x, WINDOW).is_some(),
        Function::Pow => pow_nearest(f, f.magnitude(x), y, WINDOW).is_some(),
        Function::Exp2 => exp2_nearest(f, x, WINDOW).is_some(),
        Function::Exp => {
            first_answers(f, fun, x, y)
                || super::super::exp_fast::exp_nearest(f, x, super::super::exp_fast::WINDOW).is_some()
        }
        Function::Sin | Function::Cos | Function::Tan => {
            let b = super::super::convert(f, Format::Binary64, x, super::super::Environment::NEAREST).bits;
            circular_nearest(f, fun, b, WINDOW).is_some()
        }
        Function::Atan => atan_nearest(f, x, WINDOW).is_some(),
        Function::Atan2 => atan2_nearest(f, x, y, WINDOW).is_some(),
        Function::Asin | Function::Acos => inverse_sine_nearest(f, fun, x, WINDOW).is_some(),
        _ => unreachable!(),
    }
}

/// The functions with fast paths, their inputs (`n`, a seed) and the public
/// and slow forms ((x, y, mode) to outcome) for format `f`.
type Inputs = fn(Format, usize, u64) -> Vec<(u64, u64)>;
const FUNCTIONS: [(Function, Inputs, u64); 13] = [
    (Function::Log, log_inputs, Function::Log as u64),
    (Function::Log2, log_inputs, Function::Log2 as u64),
    (Function::Log10, log_inputs, Function::Log10 as u64),
    (Function::Pow, pow_inputs, 0x51),
    (Function::Exp2, exp2_inputs, 0x52),
    (Function::Exp, exp_inputs, 0x57),
    (Function::Sin, trig_inputs, 0x53 ^ Function::Sin as u64),
    (Function::Cos, trig_inputs, 0x53 ^ Function::Cos as u64),
    (Function::Tan, trig_inputs, 0x53 ^ Function::Tan as u64),
    (Function::Atan, atan_inputs, 0x54),
    (Function::Atan2, atan2_inputs, 0x55),
    (Function::Asin, inverse_sine_inputs, 0x56 ^ Function::Asin as u64),
    (Function::Acos, inverse_sine_inputs, 0x56 ^ Function::Acos as u64),
];

/// `fun`'s outcome with the fast paths (`fast`) or without, as the public
/// function computes it.
fn outcome(f: Format, fun: Function, x: u64, y: u64, mode: Rounding, fast: bool) -> Outcome {
    match fun {
        Function::Log | Function::Log2 | Function::Log10 => logarithm_with(f, fun, x, mode, fast),
        Function::Exp | Function::Exp2 if fast => super::super::exponential::exponential(f, fun, x, mode),
        Function::Exp | Function::Exp2 => exponential_series(f, fun, x, mode),
        Function::Sin | Function::Cos | Function::Tan => circular_with(f, fun, x, mode, fast),
        _ => elementary_with(f, fun, x, y, mode, fast),
    }
}

/// Runs every function on `n` inputs per run; returns, per (function,
/// run), the counts the first tier and any fast path answered, and `n`.
fn run_all(n: usize, seed: u64) -> Vec<(&'static str, &'static str, usize, usize, usize)> {
    let mut out = Vec::new();
    for (f, first, label) in RUNS {
        first_tier(f, first);
        for (fun, inputs, salt) in FUNCTIONS {
            let inputs = inputs(f, n, seed ^ salt);
            let (first, any) = agree(
                fun.name(),
                &inputs,
                |x, y, m| outcome(f, fun, x, y, m, true),
                |x, y, m| outcome(f, fun, x, y, m, false),
                |x, y| (first_answers(f, fun, x, y), any_answers(f, fun, x, y)),
            );
            out.push((fun.name(), label, first, any, inputs.len()));
        }
        first_tier(f, true);
    }
    out
}

/// Where a fast path answers, it answers the existing path's outcome, and
/// it answers most of its inputs.
#[test]
fn fast_paths_agree_with_the_existing_paths() {
    for (name, f, first, any, n) in run_all(1_500, 0x9E37_79B9_7F4A_7C15) {
        // pow's inputs include |y| beyond the path's range; trig's include
        // huge arguments (answered too) and asin/acos values next to 1.
        assert!(any * 2 > n, "{name} {f}: answered {any} of {n}");
        // Where a first tier runs, it answers nearly all the fast paths do
        // (binary64's first tier leaves trig arguments beyond 2^24 out).
        if !f.ends_with("Q124") {
            assert!(first * 10 >= any * 8, "{name} {f}: first tier {first} of {any}");
        }
    }
}

/// The large comparison (D829's evidence, and the binary64 first tier's):
/// 1,000,000 inputs per function and run (`MINWINE_FAST_N` sets another
/// count), then the special values. `cargo test -p crt --release --
/// --ignored large_comparison --nocapture`.
#[test]
#[ignore = "minutes in a release build; run by hand for the record"]
fn large_comparison() {
    let n = std::env::var("MINWINE_FAST_N").ok().and_then(|v| v.parse().ok()).unwrap_or(1_000_000);
    for (name, f, first, any, n) in run_all(n, 0xD1B5_4A32_D192_ED03) {
        std::println!(
            "{name:6} {f:13}: {n} inputs equal; first tier answered {first}, Q124 tier {}, existing path {}",
            any - first,
            n - any
        );
    }
    std::println!("special values: {} outcomes equal", specials_agree());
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

/// No square root: the functions compared here never ask for one.
struct Unused;
impl Operations for Unused {
    fn sqrt(&self, _: Format, _: u64, _: Rounding) -> Outcome {
        unreachable!()
    }
}

/// Special binary64 values (and their binary32 counterparts below): signed
/// zeros, infinities, quiet and signaling NaNs, subnormals, the format's
/// limits, values next to 1, multiples of pi/2, the edges of each path's
/// range (`exp`'s 708, `exp2`'s 2^10 and 2^11, `pow`'s 2^9, trig's 2^24).
const SPECIALS64: [u64; 44] = [
    0,
    1 << 63,
    0x7ff0_0000_0000_0000,
    0xfff0_0000_0000_0000,
    0x7ff8_0000_0000_0000,
    0x7ff0_0000_0000_0001,
    0xfff8_0000_0000_0123,
    0x0010_0000_0000_0000,
    0x0000_0000_0000_0001,
    0x800f_ffff_ffff_ffff,
    0x7fef_ffff_ffff_ffff,
    0xffef_ffff_ffff_ffff,
    0x3ff0_0000_0000_0000,
    0xbff0_0000_0000_0000,
    0x3ff0_0000_0000_0001,
    0x3fef_ffff_ffff_ffff,
    0xbfef_ffff_ffff_ffff,
    0x3fe0_0000_0000_0000,
    0x4000_0000_0000_0000,
    0xc000_0000_0000_0000,
    0x4008_0000_0000_0000,
    0x4024_0000_0000_0000,
    0x3ff9_21fb_5444_2d18,
    0x4009_21fb_5444_2d18,
    0x4012_d97c_7f33_29d4,
    0x44b5_2d02_c7e1_4af6,
    0x4170_0000_0000_0000,
    0x4340_0000_0000_0000,
    0x4086_2e42_fefa_39ef,
    0x4086_2000_0000_0000,
    0xc087_4910_d52d_3051,
    0x408f_fe00_0000_0000,
    0x4090_0000_0000_0000,
    0x4090_0200_0000_0000,
    0x409f_ff00_0000_0000,
    0xc090_c900_0000_0000,
    0x4080_0000_0000_0000,
    0x407f_fe00_0000_0000,
    0x3c90_0000_0000_0000,
    0x3c80_0000_0000_0000,
    0x01a5_6e1f_c2f8_f359,
    0x7e37_e43c_8800_759c,
    0x3fe8_0000_0000_0000,
    0xbfe8_0000_0000_0000,
];

/// [`SPECIALS64`] as binary32: each value converted, plus binary32's own
/// NaNs, subnormals and limits.
fn specials(f: Format) -> Vec<u64> {
    match f {
        Format::Binary64 => SPECIALS64.to_vec(),
        Format::Binary32 => {
            let mut out: Vec<u64> = SPECIALS64
                .iter()
                .map(|&b| super::super::convert(Format::Binary64, f, b, Environment::NEAREST).bits)
                .collect();
            out.extend([0x7f80_0001, 0x7fc0_0000, 0xffc0_0123, 1, 0x8000_0001, 0x007f_ffff, 0x7f7f_ffff, 0x3f80_0001]);
            out
        }
    }
}

/// Every function with a fast path, on the special values (all pairs for
/// `pow` and `atan2`), through [`evaluate`] in every rounding mode and with
/// DAZ and FTZ: the first tiers on and off give the same outcomes. Returns
/// how many outcomes were compared.
fn specials_agree() -> usize {
    let environments = [
        Environment::NEAREST,
        Environment { rounding: Rounding::Up, ..Environment::NEAREST },
        Environment { rounding: Rounding::Down, ..Environment::NEAREST },
        Environment { rounding: Rounding::TowardZero, ..Environment::NEAREST },
        Environment { daz: true, ftz: true, ..Environment::NEAREST },
    ];
    let mut count = 0;
    for f in FORMATS {
        let values = specials(f);
        for (fun, _, _) in FUNCTIONS {
            let pairs: Vec<(u64, u64)> = if matches!(fun, Function::Pow | Function::Atan2) {
                values.iter().flat_map(|&x| values.iter().map(move |&y| (x, y))).collect()
            } else {
                values.iter().map(|&x| (x, 0)).collect()
            };
            for (x, y) in pairs {
                for env in environments {
                    let on = evaluate(f, fun, [x, y, 0], 0, env, &Unused);
                    first_tier(f, false);
                    let off = evaluate(f, fun, [x, y, 0], 0, env, &Unused);
                    first_tier(f, true);
                    assert_eq!(on, off, "{} {f:?} {x:#x} {y:#x} {env:?}", fun.name());
                    count += 1;
                }
            }
        }
    }
    count
}

#[test]
fn special_values_agree() {
    assert!(specials_agree() > 40_000);
}

/// The first tier's answer for `fun` at `(x, y)` within `window` (`pow`:
/// the magnitude's bits), binary64.
fn first_answer(fun: Function, x: u64, y: u64, window: u32) -> Option<u64> {
    let f = Format::Binary64;
    match fun {
        Function::Log | Function::Log2 | Function::Log10 => double::log_nearest(fun, x, window),
        Function::Pow => double::pow_nearest(f.magnitude(x), y, window),
        Function::Exp2 => double::exp2_nearest(x, window),
        Function::Exp => double::exp_nearest(x, window),
        Function::Sin | Function::Cos | Function::Tan => {
            reduce(x).and_then(|(q, r, err, negative)| double::circular_nearest(fun, q, r, err, negative, window))
        }
        Function::Atan => double::atan_nearest(x, window),
        Function::Atan2 => double::atan2_nearest(x, y, window),
        _ => double::inverse_sine_nearest(fun, x, window),
    }
}

/// The binary64 first tier's own close calls: with its window narrowed to
/// 2^-56 (from 2^-100), about one value in ten falls inside it and goes on
/// to the Q124 tier. Every public outcome is still the existing path's, and
/// every first-tier answer given at 2^-56 is the existing bits.
#[test]
fn first_tier_close_calls_take_the_next_tier() {
    let f = Format::Binary64;
    for (fun, inputs, salt) in FUNCTIONS {
        let (mut declined, mut decided) = (0, 0);
        for (x, y) in inputs(f, 1_500, 0x5EED ^ salt) {
            let slow = outcome(f, fun, x, y, NEAREST, false);
            DOUBLE_WINDOW.with(|w| w.set(56));
            let public = outcome(f, fun, x, y, NEAREST, true);
            DOUBLE_WINDOW.with(|w| w.set(0));
            assert_eq!(public, slow, "{} {x:#x} {y:#x}", fun.name());
            // Exact powers never reach the fast paths.
            if fun == Function::Pow && slow.flags & super::super::INEXACT == 0 {
                continue;
            }
            match first_answer(fun, x, y, 56) {
                Some(bits) => {
                    decided += 1;
                    assert_eq!(bits, if fun == Function::Pow { f.magnitude(slow.bits) } else { slow.bits });
                }
                None if first_answer(fun, x, y, WINDOW).is_some() => declined += 1,
                None => {}
            }
        }
        assert!(declined >= 20 && decided >= 500, "{}: {declined} declined, {decided} decided", fun.name());
    }
}

/// Directed rounding never takes a fast path: binary64 outcomes with the
/// fast paths on are the existing ones in all three directed modes.
#[test]
fn directed_modes_skip_the_first_tier() {
    let f = Format::Binary64;
    for (fun, inputs, salt) in FUNCTIONS {
        for (x, y) in inputs(f, 400, 0xD1EC ^ salt) {
            for mode in DIRECTED {
                let fast = outcome(f, fun, x, y, mode, true);
                assert_eq!(fast, outcome(f, fun, x, y, mode, false), "{} {x:#x} {y:#x} {mode:?}", fun.name());
            }
        }
    }
}

/// The first tier's helpers within their stated bounds, against exact
/// integer arithmetic or the existing wide evaluations: `quotient` within 3
/// units, `root` within 4 units of its 64-bit mantissa (2.25 for the root
/// and one for the comparison's floor), `exp_core` within `ERR_CORE`,
/// `ln_parts` within its `err`.
#[test]
fn first_tier_bounds() {
    let mut rng = Rng(0x0DD5_EED5);
    let random = |rng: &mut Rng, drop: u64| (u128::from(rng.next()) << 64 | u128::from(rng.next())) >> rng.below(drop);
    for _ in 0..20_000 {
        let (n, d) = (random(&mut rng, 127), random(&mut rng, 127));
        if n == 0 || d == 0 {
            continue;
        }
        let (q, e) = double::quotient(n, d);
        assert!(q >= 1 << 63);
        // n / d 2^-e = (nn / dd) 2^k for the normalized nn, dd.
        let (nn, dd) = (n << n.leading_zeros(), d << d.leading_zeros());
        let k = -e + d.leading_zeros() as i32 - n.leading_zeros() as i32;
        assert!((62..=64).contains(&k), "{k}");
        let exact = long_quotient(nn, k as u32, dd);
        assert!(u128::from(q).abs_diff(exact) <= 3, "{n:#x}/{d:#x}: {q:#x} vs {exact:#x}");
    }
    for _ in 0..20_000 {
        let v = random(&mut rng, 126) >> 2;
        if v == 0 {
            continue;
        }
        let ve = -(rng.below(250) as i32);
        let r = double::root(v, ve);
        assert!(r.m >= 1 << 63);
        // m^2 2^(2e) against v 2^ve: m against floor(sqrt(v 2^(ve - 2e))).
        let shift = ve - 2 * r.e;
        assert!((1..=255).contains(&shift), "{shift}");
        let exact = big_isqrt(v, shift as u32);
        assert!(u128::from(r.m).abs_diff(exact) <= 4, "sqrt {v:#x} 2^{ve}: {:#x} vs {exact:#x}", r.m);
    }
    for _ in 0..20_000 {
        let j = rng.below(64) as usize;
        // |r| < 0.00542: below 2^126.48 in Q134.
        let bound = (1i128 << 126) + (1i128 << 125) - (1i128 << 122);
        let r134 = (i128::from(rng.next() as i64) << 63) % bound;
        let p = double::exp_core(j, r134);
        let wide = exp2_wide(Wide::new(j as u128, 120 - 6, false)).mul(exp_wide(Wide::fixed(r134 >> 14)));
        let expected = wide.to_scaled(124) as u128;
        assert!(p.abs_diff(expected) <= double::ERR_CORE, "2^({j}/64) e^{r134:#x}: {p:#x} vs {expected:#x}");
    }
    for _ in 0..20_000 {
        let x = rng.next() & 0x7fff_ffff_ffff_ffff;
        if x == 0 || x >= 0x7ff0_0000_0000_0000 {
            continue;
        }
        let (_, s, err) = double::ln_parts(x);
        let (m, _) = Format::Binary64.normalized(x);
        let expected = log_wide(Wide::new(u128::from(m), 120 - 52, false)).to_scaled(124);
        assert!(s.abs_diff(expected) <= err + (1 << 10), "ln {x:#x}: {s:#x} vs {expected:#x} ({err})");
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
    // The binary64 first tier's tables: 2^(j/64) against exp2_wide, and the
    // reciprocal square root seeds over their whole intervals.
    for (j, &t) in EXP2_Q124.iter().enumerate() {
        let expected = to_q124(exp2_wide(Wide::new(j as u128, 120 - 6, false)));
        assert!(t.abs_diff(expected) < 1 << 10, "2^({j}/64)");
    }
    for (k, &s) in RSQRT_SEED.iter().enumerate() {
        let (i, s) = (k as u64 + 128, u64::from(s));
        for v in [i, i + 1] {
            assert!((s * s * v).abs_diff(1 << 39) < (1 << 31) + (1 << 28), "seed {i}");
        }
    }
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
    // The bench_math_* inputs: bench_math.h's generator over each range.
    let mut seed = 0x2545_f491u32;
    let mut uniform = |lo: f64, hi: f64| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        lo + (hi - lo) * f64::from(seed >> 8) / 16_777_216.0
    };
    let mut range = |lo: f64, hi: f64| (0..1024).map(|_| uniform(lo, hi)).collect::<Vec<f64>>();
    let cases: [(Function, Vec<f64>, Vec<f64>); 13] = [
        (Function::Log, range(0.001, 1000.0), Vec::new()),
        (Function::Log2, range(0.001, 1000.0), Vec::new()),
        (Function::Log10, range(0.001, 1000.0), Vec::new()),
        (Function::Pow, range(0.01, 4.0), range(-3.0, 3.0)),
        (Function::Exp, range(-20.0, 20.0), Vec::new()),
        (Function::Exp2, range(-20.0, 20.0), Vec::new()),
        (Function::Sin, range(-10.0, 10.0), Vec::new()),
        (Function::Cos, range(-10.0, 10.0), Vec::new()),
        (Function::Tan, range(-1.5, 1.5), Vec::new()),
        (Function::Atan, range(-10.0, 10.0), Vec::new()),
        (Function::Atan2, range(-10.0, 10.0), range(-10.0, 10.0)),
        (Function::Asin, range(-0.99, 0.99), Vec::new()),
        (Function::Acos, range(-0.99, 0.99), Vec::new()),
    ];
    for f in [Format::Binary64, Format::Binary32] {
        for (fun, xs, ys) in &cases {
            let bits = |v: f64| match f {
                Format::Binary64 => v.to_bits(),
                Format::Binary32 => u64::from((v as f32).to_bits()),
            };
            let xs: Vec<u64> = xs.iter().map(|&v| bits(v)).collect();
            let ys: Vec<u64> = if ys.is_empty() { std::vec![0; 1024] } else { ys.iter().map(|&v| bits(v)).collect() };
            for on in [true, false] {
                first_tier(f, on);
                let label = std::format!("{} {f:?}{}", fun.name(), if on { "" } else { " (Q124)" });
                time(&label, &|i| evaluate(f, *fun, [xs[i], ys[i], 0], 0, env, &Unused).bits);
            }
            first_tier(f, true);
            if f == Format::Binary64 {
                // The first tier alone, without evaluate's dispatch.
                let label = std::format!("{} first tier alone", fun.name());
                time(&label, &|i| first_answer(*fun, xs[i], ys[i], WINDOW).unwrap_or(0));
            }
        }
    }
    time("divide", &|i| divide(u128::from(i as u64 + 1) << 70, u128::from(i as u64 + 7) << 40).0 as u64);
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
