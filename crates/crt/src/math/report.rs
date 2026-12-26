//! What the Windows C runtimes report about a result, where it is not what the
//! mathematics say: `errno` (and the `_matherr` report that goes with it), and
//! a few results of the 32-bit msvcrt.dll.
//!
//! All of it is from native run r1 (51923981536), section `math`, which called
//! `exp`, `atan`, `tanh`, `sinh`, `cosh`, `log`, `log10`, `sqrt`, `sin`, `cos`,
//! `tan`, `asin`, `acos`, `floor`, `ceil`, `fabs`, `pow`, `fmod` and `atan2`;
//! the test below reads its output. That the `float` forms and msvcrt's other
//! functions do the same is inferred.

use super::{Error, Format, Function, Outcome};

/// A C runtime.
#[derive(Clone, Copy, Debug)]
pub struct Runtime {
    /// msvcrt.dll, else ucrtbase.dll.
    pub msvcrt: bool,
    pub x86: bool,
}

/// Turn the outcome `out` of `function` of `args` into the one of `runtime`.
#[inline]
pub fn settle(runtime: Runtime, f: Format, function: Function, args: [u64; 3], out: &mut Outcome) {
    // The usual result in ucrtbase needs nothing.
    if runtime.msvcrt || runtime.x86 || out.error != Error::None {
        settle_rest(runtime, f, function, args, out);
    }
}

fn settle_rest(runtime: Runtime, f: Format, function: Function, args: [u64; 3], out: &mut Outcome) {
    use Function::*;
    let Runtime { msvcrt, x86 } = runtime;
    let two = matches!(function, Pow | Fmod | Atan2 | Hypot);
    let nan = f.is_nan(args[0]) || two && f.is_nan(args[1]);

    if x86 && matches!(function, Sinh | Cosh | Tanh) || x86 && msvcrt && function == Exp {
        // A signalling NaN comes back quiet and without the low half of its
        // payload.
        if f == Format::Binary64 && f.is_nan(args[0]) && args[0] & f.quiet() == 0 {
            out.bits = (args[0] | f.quiet()) >> 32 << 32;
        }
    }
    if x86 && msvcrt && !nan {
        let magnitude = [f.magnitude(args[0]), f.magnitude(args[1])];
        if function == Fmod && magnitude[1] == f.infinity() {
            out.bits = f.sign() | f.infinity() | f.quiet();
            out.error = Error::Domain;
        } else if function == Fmod && magnitude[0] == 0 && out.error == Error::None {
            out.bits = 0;
        }
    }
    if nan && msvcrt && !matches!(function, Nextafter | Ldexp) {
        // `pow(1, NaN)` and `pow(NaN, 0)` are 1 on x64 only.
        if x86 && function == Pow {
            let which = if f.is_nan(args[0]) { args[0] } else { args[1] };
            out.bits = which | f.quiet();
        }
        if f.is_nan(out.bits) {
            out.error = Error::Domain;
        }
    }
    if out.error == Error::Underflow {
        let silent = match function {
            Exp | Atan | Tanh | Sinh | Sin | Tan | Asin => true,
            Pow => x86,
            _ => false,
        };
        if msvcrt || silent {
            out.error = Error::None;
        }
    }
    if function == Fmod && !nan && !msvcrt && !x86 && out.error == Error::Domain {
        out.bits &= !f.sign();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Sse2;
    use super::super::{Environment, evaluate};
    use super::*;

    fn check(run: &str, x86: bool) {
        const INF: f64 = f64::INFINITY;
        let snan = f64::from_bits(0x7ff4_0000_0000_0001);
        let nan = f64::from_bits(0x7ff8_0000_0000_0000);
        let one = [INF, -INF, nan, snan, 0.0, -0.0, -1.0, 2.0, 1000.0, -1000.0, 1e-310].map(|x| [x, 0.0]);
        let two = [
            [0.0, -1.0],
            [-0.0, -3.0],
            [-1.0, 0.5],
            [10.0, 400.0],
            [10.0, -400.0],
            [1.0, nan],
            [nan, 0.0],
            [-1.0, INF],
            [1.0, 0.0],
            [INF, 1.0],
            [1.0, INF],
            [0.0, 0.0],
        ];
        let section = run.split("[math]").nth(1).unwrap().split('[').next().unwrap();
        let mut checked = 0;
        for line in section.lines().filter(|l| !l.trim().is_empty()) {
            let (name, results) = line.trim_end().split_once(": ").unwrap();
            let (dll, name) = name.split_once(' ').unwrap();
            let (function, args) = match name {
                "exp" => (Function::Exp, &one[..]),
                "atan" => (Function::Atan, &one[..]),
                "tanh" => (Function::Tanh, &one[..]),
                "sinh" => (Function::Sinh, &one[..]),
                "cosh" => (Function::Cosh, &one[..]),
                "log" => (Function::Log, &one[..]),
                "log10" => (Function::Log10, &one[..]),
                "sqrt" => (Function::Sqrt, &one[..]),
                "sin" => (Function::Sin, &one[..]),
                "cos" => (Function::Cos, &one[..]),
                "tan" => (Function::Tan, &one[..]),
                "asin" => (Function::Asin, &one[..]),
                "acos" => (Function::Acos, &one[..]),
                "floor" => (Function::Floor, &one[..]),
                "ceil" => (Function::Ceil, &one[..]),
                "fabs" => (Function::Fabs, &one[..]),
                "pow" => (Function::Pow, &two[..]),
                "fmod" => (Function::Fmod, &two[..]),
                "atan2" => (Function::Atan2, &two[..]),
                other => panic!("{other}"),
            };
            let runtime = Runtime { msvcrt: dll == "msvcrt", x86 };
            for (i, (&[x, y], want)) in args.iter().zip(results.split(' ')).enumerate() {
                let bits = [x.to_bits(), y.to_bits(), 0];
                let mut out = evaluate(Format::Binary64, function, bits, 0, Environment::NEAREST, &Sse2);
                settle(runtime, Format::Binary64, function, bits, &mut out);
                // The x87 register an x86 function returns in makes it quiet.
                if x86 && Format::Binary64.is_nan(out.bits) {
                    out.bits |= Format::Binary64.quiet();
                }
                let errno = match out.error {
                    Error::None => 0,
                    Error::Domain => 33,
                    _ => 34,
                };
                let (value, e) = want.split_once('/').unwrap();
                let value = u64::from_str_radix(value, 16).unwrap();
                assert_eq!((out.bits, errno), (value, e.parse().unwrap()), "{dll} {name} #{i}, {x} {y}, x86 {x86}");
                checked += 1;
            }
        }
        assert_eq!(checked, 2 * (16 * one.len() + 3 * two.len()));
    }

    #[test]
    fn the_native_run() {
        check(
            include_str!("../../../../docs/m11-evidence/base-api-waves/r1/probes/m11_waves_crt_probe-stdout.txt"),
            false,
        );
        check(
            include_str!("../../../../docs/m11-evidence/base-api-waves/r1/probes/m11_wow64_waves_crt_probe-stdout.txt"),
            true,
        );
    }
}
