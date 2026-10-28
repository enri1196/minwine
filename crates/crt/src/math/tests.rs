use super::*;
extern crate std;

struct Sse2;
impl Operations for Sse2 {
    fn sqrt(&self, f: Format, bits: u64, rounding: Rounding) -> Outcome {
        let mode = match rounding {
            Rounding::Down => 1,
            Rounding::Up => 2,
            Rounding::TowardZero => 3,
            _ => 0,
        };
        let (bits, flags) = sys::fp::sqrt(bits, f == Format::Binary32, mode);
        Outcome::flags(bits, flags, Error::None)
    }
}

fn run(fun: Function, args: [u64; 3], n: i32, mode: Rounding) -> Outcome {
    evaluate(Format::Binary64, fun, args, n, Environment { rounding: mode, ..Environment::NEAREST }, &Sse2)
}

#[test]
fn rounding_ties_and_signed_zero_are_distinct_contracts() {
    let r = |f, x: f64, m| run(f, [x.to_bits(), 0, 0], 0, m);
    assert_eq!(r(Function::Round, 0.5, Rounding::NearestEven).bits, 1.0f64.to_bits());
    assert_eq!(r(Function::Nearbyint, 0.5, Rounding::NearestEven).bits, 0);
    assert_eq!(r(Function::Round, -0.5, Rounding::Up).bits, (-1.0f64).to_bits());
    assert_eq!(r(Function::Nearbyint, -0.5, Rounding::Up).bits, 1 << 63);
    assert_eq!(r(Function::Floor, -f64::from_bits(1), Rounding::NearestEven).bits, (-1.0f64).to_bits());
    assert_eq!(r(Function::Rint, 1.5, Rounding::Down).flags, INEXACT);
    assert_eq!(r(Function::Nearbyint, 1.5, Rounding::Down).flags, 0);
    assert_eq!(r(Function::Rint, 2.0, Rounding::Up).flags, 0);
}

#[test]
fn exact_fma_survives_overflow_and_cancellation() {
    let fma = |x: f64, y: f64, z: f64, mode| run(Function::Fma, [x.to_bits(), y.to_bits(), z.to_bits()], 0, mode);
    // (1 + 2^-52) (1 - 2^-52) - 1 is exactly -2^-104.
    let r =
        fma(f64::from_bits(0x3ff0_0000_0000_0001), f64::from_bits(0x3fef_ffff_ffff_fffe), -1.0, Rounding::NearestEven);
    assert_eq!(r.bits, 0xb970_0000_0000_0000);
    assert_eq!(r.flags, 0);
    assert_eq!(fma(f64::MAX, 2.0, -f64::MAX, Rounding::NearestEven).bits, f64::MAX.to_bits());
    assert_eq!(fma(f64::MAX, 2.0, -f64::MAX, Rounding::NearestEven).flags, 0);
    assert_eq!(fma(1.0, 1.0, -1.0, Rounding::Down).bits, 1 << 63);
    assert_eq!(fma(1.0, 1.0, -1.0, Rounding::Up).bits, 0);
    assert_eq!(fma(0.0, f64::INFINITY, 1.0, Rounding::NearestEven).flags, INVALID);
}

#[test]
fn subnormal_rounding_has_guard_sticky_and_tininess_after_rounding() {
    let half = |bits, mode| run(Function::Ldexp, [bits, 0, 0], -1, mode);
    assert_eq!(half(1, Rounding::NearestEven).bits, 0);
    assert_eq!(half(1, Rounding::Up).bits, 1);
    assert_eq!(half(3, Rounding::NearestEven).bits, 2);
    assert_eq!(half(3, Rounding::NearestEven).flags, UNDERFLOW | INEXACT);
    assert_eq!(half(2, Rounding::NearestEven).flags, 0);
    assert_eq!(half(0x001f_ffff_ffff_ffff, Rounding::NearestEven).bits, 0x0010_0000_0000_0000);
    assert_eq!(half(0x001f_ffff_ffff_ffff, Rounding::NearestEven).flags, INEXACT);
    let huge = run(Function::Ldexp, [1.0f64.to_bits(), 0, 0], i32::MAX, Rounding::TowardZero);
    assert_eq!(huge.bits, f64::MAX.to_bits());
    assert_eq!(huge.flags, OVERFLOW | INEXACT);
    assert_eq!(run(Function::Ldexp, [1.0f64.to_bits(), 0, 0], i32::MIN, Rounding::Up).bits, 1);
}

#[test]
fn quotient_rules_decomposition_and_steps() {
    let binary = |fun, x: f64, y: f64| run(fun, [x.to_bits(), y.to_bits(), 0], 0, Rounding::NearestEven);
    assert_eq!(binary(Function::Fmod, 7.0, 2.0).bits, 1.0f64.to_bits());
    assert_eq!(binary(Function::Remainder, 7.0, 2.0).bits, (-1.0f64).to_bits());
    assert_eq!(binary(Function::Remainder, 5.0, 2.0).bits, 1.0f64.to_bits());
    assert_eq!(binary(Function::Remainder, 1.5, 2.0).bits, (-0.5f64).to_bits());
    assert_eq!(binary(Function::Fmod, -6.0, 2.0).bits, 1 << 63);
    assert_eq!(binary(Function::Fmod, f64::MAX, f64::from_bits(1)).bits, 0);
    let split = run(Function::Frexp, [1, 0, 0], 0, Rounding::NearestEven);
    assert_eq!((split.bits, split.integer), (0.5f64.to_bits(), -1073));
    let split = run(Function::Modf, [(-1.75f64).to_bits(), 0, 0], 0, Rounding::NearestEven);
    assert_eq!((split.bits, split.extra), ((-0.75f64).to_bits(), (-1.0f64).to_bits()));
    assert_eq!(binary(Function::Nextafter, 0.0, -0.0).bits, 1 << 63);
    assert_eq!(binary(Function::Nextafter, 0.0, -1.0).bits, (1 << 63) | 1);
    assert_eq!(binary(Function::Nextafter, f64::MIN_POSITIVE, 0.0).flags, UNDERFLOW | INEXACT);
}

#[test]
fn bit_operations_and_nan_selection_do_not_raise_flags() {
    let snan = 0x7ff0_0000_0000_0123;
    let qnan = 0x7ff8_0000_0000_0123;
    assert_eq!(run(Function::Fabs, [snan | (1 << 63), 0, 0], 0, Rounding::NearestEven), Outcome::exact(snan));
    assert_eq!(run(Function::Copysign, [snan, 1 << 63, 0], 0, Rounding::NearestEven), Outcome::exact(snan | (1 << 63)));
    assert_eq!(
        run(Function::Fmin, [snan, 1.0f64.to_bits(), 0], 0, Rounding::NearestEven),
        Outcome::exact(1.0f64.to_bits())
    );
    assert_eq!(run(Function::Fmax, [snan, qnan, 0], 0, Rounding::NearestEven), Outcome::exact(qnan));
    assert_eq!(run(Function::Fmin, [0, 1 << 63, 0], 0, Rounding::NearestEven).bits, 1 << 63);
    assert_eq!(run(Function::Fmax, [1 << 63, 0, 0], 0, Rounding::NearestEven).bits, 0);
}

#[test]
fn arithmetic_nan_policy_preserves_first_payload_and_quiets_signaling_inputs() {
    let first = 0xfff8_0000_0000_0123;
    let signaling = 0x7ff0_0000_0000_0456;
    let out = run(Function::Fma, [first, signaling, 1.0f64.to_bits()], 0, Rounding::NearestEven);
    assert_eq!(out.bits, first);
    assert_eq!(out.flags, INVALID);
    let out = run(Function::Modf, [signaling, 0, 0], 0, Rounding::NearestEven);
    assert_eq!((out.bits, out.extra, out.flags), (signaling | (1 << 51), signaling | (1 << 51), INVALID));
    let out = run(Function::Sqrt, [first, 0, 0], 0, Rounding::NearestEven);
    assert_eq!((out.bits, out.flags), (first, 0));
}

#[test]
fn callback_format_conversion_is_explicit_and_has_no_hidden_cpu_effects() {
    let before = sys::fp::mxcsr();
    assert_eq!(
        convert(Format::Binary32, Format::Binary64, 1, Environment::NEAREST),
        Outcome::exact(0x36a0_0000_0000_0000)
    );
    let nan = convert(Format::Binary32, Format::Binary64, 0x7f80_0123, Environment::NEAREST);
    assert_eq!((nan.bits, nan.flags), (0x7ff8_0024_6000_0000, INVALID));
    for rounding in [Rounding::NearestEven, Rounding::Down, Rounding::Up, Rounding::TowardZero] {
        let out = convert(
            Format::Binary64,
            Format::Binary32,
            0x3ff0_0000_1000_0000,
            Environment { rounding, ..Environment::NEAREST },
        );
        assert_eq!(out.bits, if rounding == Rounding::Up { 0x3f80_0001 } else { 0x3f80_0000 });
        assert_eq!(out.flags, INEXACT);
    }
    assert_eq!(sys::fp::mxcsr(), before);
}

#[test]
fn binary32_and_explicit_flush_policy_do_not_depend_on_host_environment() {
    let fun = |function, args, n, environment| evaluate(Format::Binary32, function, args, n, environment, &Sse2);
    assert_eq!(fun(Function::Ldexp, [0x3f80_0000, 0, 0], -149, Environment::NEAREST).bits, 1);
    let flush = Environment { daz: true, ftz: true, ..Environment::NEAREST };
    assert_eq!(fun(Function::Ldexp, [1, 0, 0], 100, flush).bits, 0);
    assert_eq!(fun(Function::Ldexp, [0x3f80_0000, 0, 0], -149, flush).flags, UNDERFLOW | INEXACT);
    assert_eq!(fun(Function::Modf, [1, 0, 0], 0, flush).bits, 1);
    let before = sys::fp::mxcsr();
    let r = fun(Function::Sqrt, [0x4000_0000, 0, 0], 0, Environment::NEAREST);
    assert_eq!(r.bits, 0x3fb5_04f3);
    assert_eq!(sys::fp::mxcsr(), before);
}

#[test]
fn instruction_provider_preserves_controls_old_flags_and_x87_in_all_modes() {
    let saved = sys::fp::mxcsr();
    for rounding in [Rounding::NearestEven, Rounding::Down, Rounding::Up, Rounding::TowardZero] {
        let mode = match rounding {
            Rounding::Down => 1,
            Rounding::Up => 2,
            Rounding::TowardZero => 3,
            _ => 0,
        };
        for daz in [false, true] {
            if daz && !sys::fp::supports_daz() {
                continue;
            }
            for ftz in [false, true] {
                for old_flags in [0, INVALID, DIVZERO, INEXACT, 0x3f] {
                    let _guard = sys::fp::TestEnvironment::new(mode, daz, ftz, old_flags);
                    let x87 = sys::fp::x87_status();
                    for f in [Format::Binary32, Format::Binary64] {
                        let before = sys::fp::mxcsr();
                        let two = ((f.bias() + 1) as u64) << f.fraction();
                        let out = evaluate(f, Function::Sqrt, [two, 0, 0], 0, Environment::from_mxcsr(before), &Sse2);
                        assert_eq!(sys::fp::mxcsr(), before);
                        assert_eq!(sys::fp::x87_status(), x87);
                        sys::fp::publish(out.flags);
                        assert_eq!(sys::fp::mxcsr(), before | out.flags);
                    }
                }
            }
        }
    }
    assert_eq!(sys::fp::mxcsr(), saved);
}

#[test]
fn rounding_environments_are_thread_local_and_guards_restore_them() {
    let threads: std::vec::Vec<_> = (0..4)
        .map(|mode| {
            std::thread::spawn(move || {
                let before = sys::fp::mxcsr();
                {
                    let _guard = sys::fp::TestEnvironment::new(mode, false, false, 0);
                    for _ in 0..1000 {
                        let (bits, flags) = sys::fp::sqrt(2.0f64.to_bits(), false, mode);
                        assert_eq!(
                            bits,
                            if mode == 0 || mode == 2 { 0x3ff6_a09e_667f_3bcd } else { 0x3ff6_a09e_667f_3bcc }
                        );
                        assert_eq!(flags & INEXACT, INEXACT);
                        assert_eq!(sys::fp::mxcsr(), 0x1f80 | (mode << 13));
                    }
                }
                assert_eq!(sys::fp::mxcsr(), before);
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
}
