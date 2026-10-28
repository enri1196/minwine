//! D122 full-bit references. Every run uses the complete sampling budget.
//! MINWINE_MATH_REPORT selects an evidence file, never the sample count.

use crt::math::{self, Environment, Format, Function, Operations, Outcome, Rounding};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use sys::{fp, math_reference as reference};

const FUNCTIONS: [Function; 19] = [
    Function::Sqrt,
    Function::Floor,
    Function::Ceil,
    Function::Trunc,
    Function::Round,
    Function::Nearbyint,
    Function::Rint,
    Function::Fmod,
    Function::Remainder,
    Function::Frexp,
    Function::Ldexp,
    Function::Modf,
    Function::Fmin,
    Function::Fmax,
    Function::Fdim,
    Function::Copysign,
    Function::Nextafter,
    Function::Fabs,
    Function::Fma,
];
const MODES: [Rounding; 4] = [Rounding::NearestEven, Rounding::Down, Rounding::Up, Rounding::TowardZero];
const SEED64: u64 = 0x4d38_425f_4d41_5448;
const SEED32: u64 = 0x4d38_425f_4633_3221;
const BOUNDARY_SEED: u64 = 0x424f_554e_4441_5259;
const COUNT: usize = 100_000;

fn mode(r: Rounding) -> u32 {
    match r {
        Rounding::Down => 1,
        Rounding::Up => 2,
        Rounding::TowardZero => 3,
        _ => 0,
    }
}

struct Sse2;
impl Operations for Sse2 {
    fn sqrt(&self, format: Format, bits: u64, rounding: Rounding) -> Outcome {
        let (bits, flags) = fp::sqrt(bits, format == Format::Binary32, mode(rounding));
        Outcome { flags, ..Outcome::exact(bits) }
    }
}

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn ordered(f: Format, b: u64) -> u64 {
    if b & f.sign() != 0 { (!b) & (2 * (f.sign() - 1) + 1) } else { b | f.sign() }
}

fn compare(f: Format, got: u64, want: u64) -> Result<Option<u64>, &'static str> {
    if f.is_nan(want) {
        return if f.is_nan(got) { Ok(None) } else { Err("NaN classification") };
    }
    if f.is_nan(got) {
        return Err("unexpected NaN");
    }
    if f.magnitude(want) == 0 || f.magnitude(got) == 0 {
        return if got == want { Ok(None) } else { Err("zero classification/sign") };
    }
    if f.magnitude(want) == f.infinity() || f.magnitude(got) == f.infinity() {
        return if got == want { Ok(None) } else { Err("infinity classification/sign") };
    }
    Ok(Some(ordered(f, got).abs_diff(ordered(f, want))))
}

#[derive(Default)]
struct Record {
    calls: usize,
    finite: usize,
    special: usize,
    subnormal: usize,
    worst: u64,
    policy_cases: usize,
    witness: Option<([u64; 3], i32, Outcome, reference::Observation)>,
}

fn check(f: Format, fun: Function, args: [u64; 3], n: i32, rounding: Rounding, record: &mut Record) {
    let want = {
        let _environment = fp::TestEnvironment::new(mode(rounding), false, false, 0);
        reference::reference_call(fun.name(), f == Format::Binary32, args, n)
    };
    let got = {
        let _environment = fp::TestEnvironment::new(mode(rounding), false, false, 0);
        let before = fp::mxcsr();
        let out = math::evaluate(f, fun, args, n, Environment { rounding, ..Environment::NEAREST }, &Sse2);
        assert_eq!(fp::mxcsr(), before, "DUT changed environment: {fun:?}");
        out
    };
    let detail = || format!("{f:?} {fun:?} {rounding:?} args={args:016x?} n={n} DUT={got:?} reference={want:?}");
    let mut expected = want.bits;
    // Windows selection rules have their own independent special checks.
    if matches!(fun, Function::Fmin | Function::Fmax) {
        if f.is_nan(args[0]) {
            expected = if f.is_nan(args[1]) { args[0] | f.quiet() } else { args[1] };
        } else if f.is_nan(args[1]) {
            expected = args[0];
        } else if f.magnitude(args[0]) == 0 && f.magnitude(args[1]) == 0 {
            expected = if fun == Function::Fmin { args[0] | args[1] } else { args[0] & args[1] };
        }
        assert_eq!(got.flags, 0, "{}", detail());
        assert_eq!(got.error, math::Error::None, "{}", detail());
    }
    let distance = compare(f, got.bits, expected).unwrap_or_else(|why| panic!("{why}: {}", detail()));
    if matches!(fun, Function::Fabs | Function::Copysign) {
        assert_eq!(got.bits, expected, "bit/payload preservation: {}", detail());
    } else if f.is_nan(got.bits) {
        assert_ne!(got.bits & f.quiet(), 0, "quiet NaN: {}", detail());
    }
    if let Some(distance) = distance {
        assert_eq!(distance, 0, "finite exactness: {}", detail());
        record.finite += 1;
        if record.witness.is_none() || distance > record.worst {
            record.worst = distance;
            record.witness = Some((args, n, got, want));
        }
    } else {
        record.special += 1;
    }
    if f.is_subnormal(got.bits) {
        record.subnormal += 1;
    }
    if fun == Function::Modf {
        assert!(
            compare(f, got.extra, want.extra).is_ok_and(|d| d.is_none_or(|d| d == 0)),
            "secondary output: {}",
            detail()
        );
    }
    if fun == Function::Frexp && f.magnitude(args[0]) < f.infinity() {
        assert_eq!(got.integer, want.integer, "exponent output: {}", detail());
    }
    let mut mask = 0x3d;
    if matches!(fun, Function::Floor | Function::Ceil | Function::Trunc | Function::Round) {
        mask &= !math::INEXACT;
    }
    if matches!(fun, Function::Fmin | Function::Fmax) {
        mask = 0;
    }
    if matches!(fun, Function::Fmod | Function::Remainder)
        && f.magnitude(args[0]) < f.infinity()
        && f.magnitude(args[1]) != 0
        && f.magnitude(args[1]) <= f.infinity()
    {
        // Finite IEEE residuals are exactly representable. A reference
        // implementation's intermediate overflow is not an exported effect.
        assert_eq!(got.flags & 0x3d, 0, "exact residual effects: {}", detail());
        if want.flags & 0x3d != 0 {
            record.policy_cases += 1;
        }
        mask = 0;
    }
    if args[..fun.arity()].iter().any(|&b| f.is_nan(b)) {
        // NaN propagation is the explicit D122 project contract. Some glibc
        // integer-based floor/decomposition paths preserve an sNaN without
        // invalid, while our arithmetic contract quiets it. Check the chosen
        // observable rule independently rather than copying glibc's effect.
        if !matches!(fun, Function::Fmin | Function::Fmax | Function::Fabs | Function::Copysign) {
            let signaling = args[..fun.arity()].iter().any(|&b| f.is_nan(b) && b & f.quiet() == 0);
            let invalid_product = fun == Function::Fma
                && ((f.magnitude(args[0]) == 0 && f.magnitude(args[1]) == f.infinity())
                    || (f.magnitude(args[1]) == 0 && f.magnitude(args[0]) == f.infinity()));
            assert_eq!(
                got.flags,
                if signaling || invalid_product { math::INVALID } else { 0 },
                "NaN effects: {}",
                detail()
            );
        }
        mask = 0;
        record.policy_cases += 1;
    }
    if matches!(fun, Function::Ldexp | Function::Fma | Function::Fdim)
        && f.magnitude(got.bits) == 1 << f.fraction()
        && got.flags & math::INEXACT != 0
        && want.flags & math::UNDERFLOW != 0
    {
        // x86/glibc can detect tininess before final rounding here; D122
        // explicitly selects after-rounding tininess. Verify that rule.
        assert_eq!(got.flags & math::UNDERFLOW, 0, "after-rounding tininess: {}", detail());
        mask &= !math::UNDERFLOW;
        record.policy_cases += 1;
    }
    assert_eq!(got.flags & mask, want.flags & mask, "exception deltas: {}", detail());
    record.calls += 1;
}

fn anchors(f: Format) -> Vec<u64> {
    let positive = if f == Format::Binary64 {
        vec![
            0,
            1,
            0x000f_ffff_ffff_ffff,
            0x0010_0000_0000_0000,
            0x001f_ffff_ffff_ffff,
            0x3fe0_0000_0000_0000,
            0x3ff0_0000_0000_0000,
            0x3ff8_0000_0000_0000,
            0x4000_0000_0000_0000,
            0x4014_0000_0000_0000,
            0x401c_0000_0000_0000,
            0x4330_0000_0000_0000,
            0x4340_0000_0000_0000,
            f.infinity() - 1,
            f.infinity(),
            f.infinity() | 1,
            f.infinity() | f.quiet() | 123,
        ]
    } else {
        vec![
            0,
            1,
            0x007f_ffff,
            0x0080_0000,
            0x00ff_ffff,
            0x3f00_0000,
            0x3f80_0000,
            0x3fc0_0000,
            0x4000_0000,
            0x40a0_0000,
            0x40e0_0000,
            0x4b00_0000,
            0x4b80_0000,
            f.infinity() - 1,
            f.infinity(),
            f.infinity() | 1,
            f.infinity() | f.quiet() | 123,
        ]
    };
    let mut out = Vec::new();
    for p in positive {
        for neg in [0, f.sign()] {
            if p < f.infinity() {
                for delta in -16i64..=16 {
                    if let Some(v) = p.checked_add_signed(delta)
                        && v < f.infinity()
                    {
                        out.push(v | neg);
                    }
                }
            } else {
                out.push(p | neg);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn command(report: &mut File, program: &str, args: &[&str]) {
    let output =
        Command::new(program).args(args).output().unwrap_or_else(|e| panic!("reference preflight {program}: {e}"));
    assert!(output.status.success(), "reference preflight {program} failed");
    writeln!(
        report,
        "# {program} {args:?}\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .unwrap();
}

#[test]
fn exact_math_against_glibc() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m8b/math");
    fs::create_dir_all(&root).unwrap();
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let run = format!(
        "{}-{}-{profile}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
        std::process::id()
    );
    let path = std::env::var_os("MINWINE_MATH_REPORT")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(run).join("results.tsv"));
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).unwrap();
    }
    let mut report = File::create(&path).unwrap();
    writeln!(report, "# glibc {}\n# software FMA; SSE2 sqrt; FTZ=0 DAZ=0; exact threshold=0", reference::version())
        .unwrap();
    command(&mut report, "rustc", &["-Vv"]);
    command(&mut report, "cargo", &["-V"]);
    command(&mut report, "ldd", &["--version"]);
    command(&mut report, "cc", &["--version"]);
    for (symbol, library, address) in reference::reference_symbols() {
        writeln!(report, "# reference {symbol} {library} {address:x}").unwrap();
    }
    let maps = fs::read_to_string("/proc/self/maps").unwrap();
    let mut libraries: Vec<_> = maps
        .lines()
        .filter_map(|l| l.split_whitespace().last())
        .filter(|p| p.starts_with('/') && (p.contains("/libm.so") || p.contains("/libc.so")))
        .collect();
    libraries.sort_unstable();
    libraries.dedup();
    assert!(!libraries.is_empty());
    for lib in libraries {
        command(&mut report, "sha256sum", &[lib]);
        command(&mut report, "readelf", &["-n", lib]);
    }
    writeln!(report, "function\tprecision\tmode\tseed\traw\tstratified\tboundary\tvalid_extra\tfinite\tspecial\tsubnormal\tseparate_policy_cases\tworst_ulp\twitness").unwrap();
    for f in [Format::Binary64, Format::Binary32] {
        let seed = if f == Format::Binary64 { SEED64 } else { SEED32 };
        let boundary = anchors(f);
        for fun in FUNCTIONS {
            for rounding in MODES {
                let mut record = Record::default();
                let one = (f.bias() as u64) << f.fraction();
                check(f, fun, [one, one, one], 1, rounding, &mut record);
                let before_boundary = record.calls;
                for &x in &boundary {
                    if fun.arity() == 1 {
                        for n in if fun == Function::Ldexp {
                            &[-2147483648, -2099, -1075, -150, -1, 0, 1, 128, 1024, 2099, 2147483647][..]
                        } else {
                            &[0][..]
                        } {
                            check(f, fun, [x, 0, 0], *n, rounding, &mut record);
                        }
                    } else {
                        for &y in &boundary {
                            check(
                                f,
                                fun,
                                [x, y, if fun == Function::Fma { x ^ f.sign() } else { 0 }],
                                0,
                                rounding,
                                &mut record,
                            );
                        }
                    }
                }
                let boundaries = record.calls - before_boundary;
                let mut raw = Random(seed);
                let mut strat = Random(BOUNDARY_SEED);
                for stratified in [false, true] {
                    for i in 0..COUNT {
                        let mut args = [0; 3];
                        for (j, v) in args[..fun.arity()].iter_mut().enumerate() {
                            let bits = if stratified { strat.next() } else { raw.next() };
                            *v = if stratified {
                                let (exponents, stride) = if f == Format::Binary64 { (2047, 683) } else { (255, 85) };
                                let e = (i + stride * j) % exponents;
                                let sign = if bits >> 63 != 0 { f.sign() } else { 0 };
                                sign | ((e as u64) << f.fraction()) | (bits & f.fraction_mask())
                            } else if f == Format::Binary32 {
                                bits & 0xffff_ffff
                            } else {
                                bits
                            };
                        }
                        let n = if fun == Function::Ldexp {
                            if stratified { strat.next() as i32 } else { raw.next() as i32 }
                        } else {
                            0
                        };
                        check(f, fun, args, n, rounding, &mut record);
                    }
                }
                let mut extra = 0;
                if record.finite < COUNT {
                    for _ in 0..COUNT {
                        let mut args = [0; 3];
                        for v in &mut args[..fun.arity()] {
                            let b = raw.next();
                            *v = ((f.bias() as u64) << f.fraction()) | (b & f.fraction_mask());
                        }
                        let n = if fun == Function::Ldexp { (raw.next() % 65) as i32 - 32 } else { 0 };
                        check(f, fun, args, n, rounding, &mut record);
                        extra += 1;
                    }
                }
                assert!(record.finite >= COUNT, "insufficient finite sample: {fun:?}");
                writeln!(report, "{}\t{f:?}\t{rounding:?}\t{seed:016x}\t{COUNT}\t{COUNT}\t{boundaries}\t{extra}\t{}\t{}\t{}\t{}\t{}\t{:x?}",
                    fun.name(), record.finite, record.special, record.subnormal, record.policy_cases, record.worst, record.witness).unwrap();
                report.flush().unwrap();
                eprintln!("{} {f:?} {rounding:?}: {} calls, worst {} ULP", fun.name(), record.calls, record.worst);
            }
        }
    }
    report.flush().unwrap();
    fs::copy(&path, root.join(format!("exact-{profile}.tsv"))).unwrap();
}

#[test]
fn comparator_rejects_corrupted_results_and_special_mismatches() {
    let f = Format::Binary64;
    assert_eq!(compare(f, 1.0f64.to_bits() + 1, 1.0f64.to_bits()), Ok(Some(1)));
    assert!(compare(f, 0, f.sign()).is_err());
    assert!(compare(f, 0, 1).is_err());
    assert!(compare(f, f.infinity() - 1, f.infinity()).is_err());
    assert!(compare(f, 1.0f64.to_bits(), f.infinity() | f.quiet()).is_err());
}

#[test]
fn replay_exact_math_case() {
    if let Ok(spec) = std::env::var("MINWINE_MATH_REPLAY") {
        let fields: Vec<_> = spec.split(',').collect();
        assert_eq!(fields.len(), 7, "replay: name,32|64,mode(0..3),hex_x,hex_y,hex_z,decimal_exponent");
        let fun = FUNCTIONS.into_iter().find(|f| f.name() == fields[0]).expect("replay function");
        let f = match fields[1] {
            "32" => Format::Binary32,
            "64" => Format::Binary64,
            _ => panic!("replay precision"),
        };
        let rounding = *MODES.get(fields[2].parse::<usize>().expect("replay mode")).expect("replay mode 0..3");
        let args = core::array::from_fn(|i| {
            u64::from_str_radix(fields[3 + i].strip_prefix("0x").unwrap_or(fields[3 + i]), 16).expect("replay hex bits")
        });
        let n = fields[6].parse::<i32>().expect("replay signed exponent");
        check(f, fun, args, n, rounding, &mut Record::default());
    } else {
        check(
            Format::Binary64,
            Function::Round,
            [0x3fe0_0000_0000_0000, 0, 0],
            0,
            Rounding::Down,
            &mut Record::default(),
        );
        check(
            Format::Binary32,
            Function::Remainder,
            [0x7f07_3f82, 0xfede_4e2d, 0],
            0,
            Rounding::NearestEven,
            &mut Record::default(),
        );
        check(
            Format::Binary64,
            Function::Ldexp,
            [0x001f_ffff_ffff_ffff, 0, 0],
            -1,
            Rounding::NearestEven,
            &mut Record::default(),
        );
    }
}
