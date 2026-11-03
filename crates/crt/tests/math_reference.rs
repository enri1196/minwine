//! D122 full-bit references. Every run uses the complete sampling budget.
//! MINWINE_MATH_REPORT selects an evidence file, never the sample count.

use crt::math::{self, Environment, Format, Function, Operations, Outcome, Rounding};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use sys::{fp, math_reference as reference};

const FUNCTIONS: [Function; 61] = [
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
    Function::Scalbn,
    Function::Scalbln,
    Function::Logb,
    Function::Log,
    Function::Log2,
    Function::Log10,
    Function::Log1p,
    Function::Exp,
    Function::Exp2,
    Function::Expm1,
    Function::Atan,
    Function::Atan2,
    Function::Asin,
    Function::Acos,
    Function::Cbrt,
    Function::Hypot,
    Function::Sinh,
    Function::Cosh,
    Function::Tanh,
    Function::Asinh,
    Function::Acosh,
    Function::Atanh,
    Function::Pow,
    Function::Sin,
    Function::Cos,
    Function::Tan,
    Function::Remquo,
    Function::Ilogb,
    Function::Lrint,
    Function::Llrint,
    Function::Lround,
    Function::Llround,
    Function::Erf,
    Function::Erfc,
    Function::Tgamma,
    Function::Lgamma,
    Function::J0,
    Function::J1,
    Function::Jn,
    Function::Y0,
    Function::Y1,
    Function::Yn,
];
const MODES: [Rounding; 4] = [Rounding::NearestEven, Rounding::Down, Rounding::Up, Rounding::TowardZero];
const SEED64: u64 = 0x4d38_425f_4d41_5448;
const SEED32: u64 = 0x4d38_425f_4633_3221;
const BOUNDARY_SEED: u64 = 0x424f_554e_4441_5259;
const COUNT: usize = 100_000;

// D142 mandatory mathematical acceptance uses the exact existing sample stream.
// The native libm comparison is retained as a diagnostic. Every child is reaped.
struct CertifiedCapture {
    children: Vec<Child>,
    input: Option<Fanout>,
    logs: Vec<PathBuf>,
    log: PathBuf,
    latest: PathBuf,
    tuples: usize,
}
/// Every tuple is independent, so the stream is dealt round-robin to several
/// reference processes whose summaries are merged afterwards.
struct Fanout {
    writers: Vec<BufWriter<ChildStdin>>,
    line: Vec<u8>,
    next: usize,
}
impl Write for Fanout {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        for &byte in bytes {
            self.line.push(byte);
            if byte == b'\n' {
                // D163: an order tuple's four rounding modes share one contour
                // enclosure, which only that shard's cache can reuse.
                let shard = if self.line.starts_with(b"jn ") || self.line.starts_with(b"yn ") {
                    let key = self.line.split(|&b| b == b' ').skip(3).take(2);
                    let hash = key.flatten().fold(0xcbf2_9ce4_8422_2325u64, |hash, &byte| {
                        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
                    });
                    (hash % self.writers.len() as u64) as usize
                } else {
                    self.next % self.writers.len()
                };
                self.next += 1;
                self.writers[shard].write_all(&self.line)?;
                self.line.clear();
            }
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.writers.iter_mut().try_for_each(Write::flush)
    }
}
impl Drop for CertifiedCapture {
    fn drop(&mut self) {
        self.input.take();
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
/// Sum every counter except the two maxima; a shard that saw no tuples reports zero.
fn merged_summary(texts: &[String]) -> String {
    let mut keys: Vec<(String, u64)> = Vec::new();
    for text in texts {
        let Some(line) = text.lines().rev().find(|l| l.starts_with("SUMMARY ")) else { continue };
        for (index, pair) in line["SUMMARY ".len()..].split_whitespace().enumerate() {
            let (key, value) = pair.split_once('=').unwrap();
            let value: u64 = value.parse().unwrap();
            if keys.len() <= index {
                keys.push((key.to_string(), value));
            } else if matches!(key, "worst_ulp" | "max_precision") {
                keys[index].1 = keys[index].1.max(value);
            } else {
                keys[index].1 += value;
            }
        }
    }
    let body: Vec<String> = keys.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("SUMMARY {}", body.join(" "))
}
std::thread_local! {
    static CERTIFIED_CAPTURE: std::cell::RefCell<Option<CertifiedCapture>> = const { std::cell::RefCell::new(None) };
}

fn build_certified_tool(root: &std::path::Path, folder: &std::path::Path, family: &str) -> PathBuf {
    let executable = folder.join(format!("{family}-reference"));
    let mut command = Command::new("cc");
    command.args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]).arg(
        root.join("tools/math").join(if family == "analytic" {
            "certified-complex-reference.c"
        } else {
            "certified-reference.c"
        }),
    );
    if family == "analytic" {
        command.arg("-lmpc");
    }
    command.args(["-lmpfr", "-lgmp", "-ldl", "-o"]).arg(&executable);
    let description = format!("{command:?}");
    let output = command.output().unwrap();
    fs::write(
        folder.join(format!("{family}-compile.log")),
        format!(
            "{description}\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    )
    .unwrap();
    assert!(output.status.success(), "required MPFR/MPC reference tool: {}", String::from_utf8_lossy(&output.stderr));
    executable
}

fn start_certified_capture(family: &str, profile: &str) {
    if matches!(family, "exact" | "remquo") {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folder = std::env::var_os("MINWINE_MATH_CERTIFIED_DIR").map(PathBuf::from).unwrap_or_else(|| {
        root.join("target/m8b/math").join(format!(
            "{}-{}-{family}-{profile}-certified",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
            std::process::id()
        ))
    });
    fs::create_dir_all(&folder).unwrap();
    let tool = std::env::var_os(if family == "analytic" {
        "MINWINE_MATH_COMPLEX_CERTIFIED_REFERENCE"
    } else {
        "MINWINE_MATH_CERTIFIED_REFERENCE"
    })
    .map(PathBuf::from)
    .unwrap_or_else(|| build_certified_tool(&root, &folder, family));
    let mut identity = File::create(folder.join(format!("{family}-identity.log"))).unwrap();
    command(&mut identity, "cc", &["--version"]);
    command(&mut identity, "sha256sum", &[tool.to_str().unwrap()]);
    command(&mut identity, "ldd", &[tool.to_str().unwrap()]);
    let dependencies = Command::new("ldd").arg(&tool).output().unwrap();
    assert!(dependencies.status.success(), "reference linkage unavailable");
    for library in String::from_utf8_lossy(&dependencies.stdout)
        .lines()
        .filter_map(|line| line.split("=>").nth(1))
        .filter_map(|line| line.split_whitespace().next())
    {
        if library.starts_with('/') && ["libmpfr", "libmpc", "libgmp"].iter().any(|name| library.contains(name)) {
            command(&mut identity, "sha256sum", &[library]);
        }
    }
    let log = folder.join(format!("{family}-{profile}.log"));
    let shards = std::env::var("MINWINE_MATH_REFERENCE_SHARDS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).max(1)));
    let mut children = Vec::new();
    let mut writers = Vec::new();
    let mut logs = Vec::new();
    for shard in 0..shards {
        let shard_log = folder.join(format!("{family}-{profile}.shard{shard}.log"));
        let output = File::options().write(true).create_new(true).open(&shard_log).unwrap();
        let mut child = Command::new(&tool)
            .arg("--accept")
            .stdin(Stdio::piped())
            .stdout(Stdio::from(output.try_clone().unwrap()))
            .stderr(Stdio::from(output))
            .spawn()
            .expect("required compiled mathematical reference tool");
        writers.push(BufWriter::new(child.stdin.take().unwrap()));
        children.push(child);
        logs.push(shard_log);
    }
    CERTIFIED_CAPTURE.with_borrow_mut(|capture| {
        assert!(capture.is_none());
        *capture = Some(CertifiedCapture {
            children,
            input: Some(Fanout { writers, line: Vec::new(), next: 0 }),
            logs,
            log,
            latest: root.join(format!("target/m8b/math/certified-{family}-{profile}.log")),
            tuples: 0,
        });
    });
}

fn finish_certified_capture() -> bool {
    CERTIFIED_CAPTURE.with_borrow_mut(|capture| {
        if let Some(mut capture) = capture.take() {
            if let Some(mut input) = capture.input.take() {
                input.flush().unwrap();
            }
            let statuses: Vec<_> = capture.children.iter_mut().map(|child| child.wait().unwrap()).collect();
            let texts: Vec<String> = capture.logs.iter().map(|l| fs::read_to_string(l).unwrap()).collect();
            let mut merged = String::new();
            for (index, text) in texts.iter().enumerate() {
                merged.push_str(&format!("# shard {index} exit {}\n", statuses[index]));
                merged.push_str(&text.lines().filter(|l| !l.starts_with("SUMMARY ")).collect::<Vec<_>>().join("\n"));
                merged.push('\n');
            }
            let summary = merged_summary(&texts);
            merged.push_str(&summary);
            merged.push('\n');
            fs::write(&capture.log, &merged).unwrap();
            fs::copy(&capture.log, &capture.latest).unwrap();
            assert!(
                statuses.iter().all(|s| s.success()),
                "certified numeric/class/effect acceptance failed: {statuses:?}; see {}",
                capture.log.display()
            );
            let count = summary
                .strip_prefix("SUMMARY count=")
                .and_then(|s| s.split_whitespace().next())
                .and_then(|s| s.parse::<usize>().ok())
                .expect("certified count record required");
            assert_ne!(count, 0, "empty mathematical reference stream");
            assert_eq!(count, capture.tuples, "mathematical reference dropped inputs");
            eprintln!("certified acceptance: {count} tuples; {}", capture.log.display());
            true
        } else {
            false
        }
    })
}

#[test]
fn circular_reduction_interval_vectors() {
    fn wide(text: &str) -> [u64; 4] {
        core::array::from_fn(|i| u64::from_str_radix(&text[48 - 16 * i..64 - 16 * i], 16).unwrap())
    }
    fn key(value: &[u64; 4]) -> [u64; 4] {
        [value[3], value[2], value[1], value[0]]
    }
    fn successor(mut value: [u64; 4]) -> [u64; 4] {
        for limb in &mut value {
            let (next, carry) = limb.overflowing_add(1);
            *limb = next;
            if !carry {
                break;
            }
        }
        value
    }
    let mut count = 0;
    for line in include_str!("../../../tools/math/reduction-vectors.txt").lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<_> = line.split_whitespace().collect();
        let bits = u64::from_str_radix(fields[0], 16).unwrap();
        let got = math::reduce_pi_2(bits).expect(line);
        assert_eq!(got.quadrant, fields[1].parse::<u8>().unwrap(), "{line}");
        assert_eq!(got.negative, fields[2] == "1", "{line}");
        let lower = wide(fields[3]);
        let upper = wide(fields[4]);
        // The DUT uses a lower reciprocal and truncates magnitude. Its
        // 256-bit fraction must be within one unit of the certified interval.
        assert!(key(&successor(got.fraction)) >= key(&lower), "{line}: {got:?}");
        assert!(key(&got.fraction) <= key(&successor(upper)), "{line}: {got:?}");
        count += 1;
    }
    assert_eq!(count, 4980);
    for bits in [0x7ff0_0000_0000_0000, 0xfff0_0000_0000_0000, 0x7ff8_0000_0000_0001, 0x7ff0_0000_0000_0001] {
        assert_eq!(math::reduce_pi_2(bits), Err(math::ReductionError::NonFinite));
    }
}

#[test]
fn circular_reduction_seeded_invariants() {
    // This verifies integer/state invariants, not the unimplemented sin/cos
    // accuracy bound. Raw and stratified streams use the D122 seeds unchanged.
    for rounding in MODES {
        let mut raw = Random(SEED64);
        let mut stratified = Random(BOUNDARY_SEED);
        let guard = fp::TestEnvironment::new(mode(rounding), false, false, 0x21);
        let before = fp::mxcsr();
        let x87 = fp::x87_status();
        for i in 0..COUNT {
            let random = stratified.next();
            let stratified_bits = (random & 0x800f_ffff_ffff_ffff) | (((i % 2047) as u64) << 52);
            for bits in [raw.next(), stratified_bits] {
                if (bits >> 52) & 2047 == 2047 {
                    assert_eq!(math::reduce_pi_2(bits), Err(math::ReductionError::NonFinite));
                    continue;
                }
                let reduced =
                    math::reduce_pi_2(bits).unwrap_or_else(|e| panic!("bits={bits:016x} mode={rounding:?}: {e:?}"));
                assert!(reduced.quadrant < 4, "bits={bits:016x} mode={rounding:?}");
                assert!(reduced.fraction[3] <= 1 << 63, "bits={bits:016x} mode={rounding:?}");
                if reduced.fraction[3] == 1 << 63 {
                    assert_eq!(reduced.fraction[..3], [0, 0, 0]);
                }
                let opposite = math::reduce_pi_2(bits ^ (1 << 63)).unwrap();
                assert_eq!(opposite.quadrant, (4 - reduced.quadrant) & 3);
                assert_eq!(opposite.fraction, reduced.fraction, "bits={bits:016x} mode={rounding:?}");
                assert_ne!(opposite.negative, reduced.negative);
            }
        }
        assert_eq!(fp::mxcsr(), before);
        assert_eq!(fp::x87_status(), x87);
        drop(guard);
    }
}

#[test]
fn exponent_and_representation_independent_models() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m8b/math");
    fs::create_dir_all(&root).unwrap();
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let mut report = File::create(root.join(format!("auxiliary-{profile}.tsv"))).unwrap();
    writeln!(report, "# exact bit/category model; no same-named host reference required\nfunction\tprecision\tmode\tseed\traw\tstratified\tboundary\tmetric\twitness").unwrap();
    for f in [Format::Binary64, Format::Binary32] {
        for rounding in MODES {
            let seed = if f == Format::Binary64 { SEED64 } else { SEED32 };
            let _guard = fp::TestEnvironment::new(mode(rounding), false, false, 0x21);
            let incoming = fp::mxcsr();
            let x87 = fp::x87_status();
            let mut raw = Random(seed);
            let mut strat = Random(BOUNDARY_SEED);
            let boundary = anchors(f);
            for i in 0..2 * COUNT + boundary.len() {
                let bits = if i < COUNT {
                    let value = raw.next();
                    if f == Format::Binary32 { value & 0xffff_ffff } else { value }
                } else if i < 2 * COUNT {
                    let value = strat.next();
                    let limit = if f == Format::Binary64 { 2047 } else { 255 };
                    (if value >> 63 != 0 { f.sign() } else { 0 })
                        | ((((i - COUNT) % limit) as u64) << f.fraction())
                        | (value & f.fraction_mask())
                } else {
                    boundary[i - 2 * COUNT]
                };
                // Classification model uses a numeric exponent interval and a
                // fraction remainder, independently of Format::is_nan.
                let magnitude = bits & (f.sign() - 1);
                let field = magnitude >> f.fraction();
                let nonfinite = field == (2 * f.bias() + 1) as u64;
                let fraction = magnitude % (1 << f.fraction());
                let finite = math::is_finite(f, bits);
                let nan = f.is_nan(bits);
                let reversed = math::change_sign(f, bits);
                assert_eq!(finite, !nonfinite, "finite {f:?} {bits:016x}");
                assert_eq!(nan, nonfinite && fraction != 0, "NaN {f:?} {bits:016x}");
                assert_eq!(reversed & (f.sign() - 1), magnitude);
                assert_ne!(reversed & f.sign(), bits & f.sign());
                assert_eq!(math::change_sign(f, reversed), bits);
                let out = math::evaluate(
                    f,
                    Function::Logb,
                    [bits, 0, 0],
                    0,
                    Environment { rounding, ..Environment::NEAREST },
                    &Sse2,
                );
                if !nonfinite && magnitude != 0 {
                    let mut exponent = if field != 0 { field as i32 - f.bias() } else { 1 - f.bias() };
                    if field == 0 {
                        let mut significand = fraction;
                        while significand < 1 << f.fraction() {
                            significand *= 2;
                            exponent -= 1;
                        }
                    }
                    let expected = if f == Format::Binary64 {
                        (exponent as f64).to_bits()
                    } else {
                        u64::from((exponent as f32).to_bits())
                    };
                    assert_eq!(out, Outcome::exact(expected), "exponent {f:?} {bits:016x}");
                } else if magnitude == 0 {
                    assert_eq!(
                        (out.bits, out.flags, out.error),
                        (f.sign() | f.infinity(), math::DIVZERO, math::Error::Pole)
                    );
                }
            }
            for name in ["_chgsign", "_finite", "_isnan", "logb-independent"] {
                writeln!(
                    report,
                    "{name}\t{f:?}\t{rounding:?}\t{seed:016x}\t{COUNT}\t{COUNT}\t{}\texact-model\t0000000000000001",
                    boundary.len()
                )
                .unwrap();
            }
            assert_eq!(fp::mxcsr(), incoming, "representation model changed MXCSR");
            assert_eq!(fp::x87_status(), x87, "representation model changed x87 status");
        }
    }
}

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
    bound_failures: usize,
    special_failures: usize,
    effect_failures: usize,
    first_failure: Option<String>,
    witness: Option<([u64; 3], i32, Outcome, reference::Observation)>,
}

const NATIVE_ORDER_DIAGNOSTIC_LIMIT: u32 = 1 << 16;
static NATIVE_ORDER_DIAGNOSTICS_SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn check(f: Format, fun: Function, args: [u64; 3], n: i32, rounding: Rounding, record: &mut Record) {
    if fun.integer_width().is_some() {
        check_integer(f, fun, args[0], rounding);
        record.calls += 1;
        return;
    }
    // D163: glibc's jn/yn work is proportional to |n|, so the retained native
    // diagnostic stops at this order. The certified reference still sees the tuple.
    let native_diagnostic = !fun.takes_order() || n.unsigned_abs() <= NATIVE_ORDER_DIAGNOSTIC_LIMIT;
    let want = native_diagnostic.then(|| {
        let _environment = fp::TestEnvironment::new(mode(rounding), false, false, 0);
        reference::reference_call(fun.name(), f == Format::Binary32, args, n)
    });
    let got = {
        let _environment = fp::TestEnvironment::new(mode(rounding), false, false, 0);
        let before = fp::mxcsr();
        let x87_before = fp::x87_status();
        let out = math::evaluate(f, fun, args, n, Environment { rounding, ..Environment::NEAREST }, &Sse2);
        assert_eq!(fp::mxcsr(), before, "DUT changed environment: {fun:?}");
        assert_eq!(fp::x87_status(), x87_before, "DUT changed x87 status: {fun:?}");
        out
    };
    if fun.approximate() {
        CERTIFIED_CAPTURE.with_borrow_mut(|capture| {
            if let Some(capture) = capture {
                writeln!(
                    capture.input.as_mut().unwrap(),
                    "{} {} {} {:x} {:x} {:x} {:x} {}",
                    fun.name(),
                    if f == Format::Binary64 { 64 } else { 32 },
                    mode(rounding),
                    args[0],
                    if fun.takes_order() { u64::from(n as u32) } else { args[1] },
                    got.bits,
                    got.flags,
                    got.error as u8
                )
                .unwrap();
                capture.tuples += 1;
            }
        });
    }
    let Some(want) = want else {
        NATIVE_ORDER_DIAGNOSTICS_SKIPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _environment = fp::TestEnvironment::new(mode(rounding), false, false, 0x21);
        let sticky_out = math::evaluate(f, fun, args, n, Environment { rounding, ..Environment::NEAREST }, &Sse2);
        assert_eq!(sticky_out, got, "old flags changed DUT outcome: {fun:?}");
        record.calls += 1;
        record.finite += usize::from(f.magnitude(got.bits) < f.infinity());
        record.special += usize::from(f.magnitude(got.bits) >= f.infinity());
        record.subnormal += usize::from(f.is_subnormal(got.bits));
        return;
    };
    if fun.approximate() {
        let sticky_reference = {
            let _environment = fp::TestEnvironment::new(mode(rounding), false, false, 0x21);
            reference::reference_call(fun.name(), f == Format::Binary32, args, n)
        };
        assert_eq!(sticky_reference.bits, want.bits, "old flags changed reference value: {fun:?}");
        assert_eq!(sticky_reference.flags, want.flags | 0x21, "reference lost old flags: {fun:?}");
        assert_eq!(sticky_reference.errno, want.errno, "old flags changed reference errno: {fun:?}");
        let _environment = fp::TestEnvironment::new(mode(rounding), false, false, 0x21);
        let before = fp::mxcsr();
        let x87_before = fp::x87_status();
        let sticky_out = math::evaluate(f, fun, args, n, Environment { rounding, ..Environment::NEAREST }, &Sse2);
        assert_eq!(sticky_out, got, "old flags changed DUT outcome: {fun:?}");
        assert_eq!(fp::mxcsr(), before, "DUT lost old flags: {fun:?}");
        assert_eq!(fp::x87_status(), x87_before, "DUT changed old x87 status: {fun:?}");
    }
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
    let distance = match compare(f, got.bits, expected) {
        Ok(distance) => distance,
        Err(why) => {
            if !fun.approximate() {
                panic!("{why}: {}", detail());
            }
            if record.special_failures < 4 {
                eprintln!("FAILED {why}: {}", detail());
            }
            record.special_failures += 1;
            record.first_failure.get_or_insert_with(|| format!("{why}: {}", detail()));
            None
        }
    };
    if matches!(fun, Function::Fabs | Function::Copysign) {
        assert_eq!(got.bits, expected, "bit/payload preservation: {}", detail());
    } else if f.is_nan(got.bits) {
        assert_ne!(got.bits & f.quiet(), 0, "quiet NaN: {}", detail());
    }
    if let Some(distance) = distance {
        if distance > u64::from(fun.approximate()) {
            if !fun.approximate() {
                panic!("finite exactness: {}", detail());
            }
            if record.bound_failures < 4 {
                eprintln!("FAILED 1-ULP bound: {}", detail());
            }
            record.bound_failures += 1;
            record.first_failure.get_or_insert_with(detail);
        }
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
    if fun.approximate()
        && f.is_subnormal(got.bits) != f.is_subnormal(want.bits)
        && !(fun == Function::Log1p && f.is_subnormal(args[0]))
    {
        record.special_failures += 1;
        record.first_failure.get_or_insert_with(|| format!("subnormal transition: {}", detail()));
    }
    if fun == Function::Modf {
        assert!(
            compare(f, got.extra, want.extra).is_ok_and(|d| d.is_none_or(|d| d == 0)),
            "secondary output: {}",
            detail()
        );
    }
    if fun == Function::Remquo && f.magnitude(args[0]) < f.infinity() && f.magnitude(args[1]) != 0 && !f.is_nan(args[1])
    {
        assert_eq!(
            got.integer.unsigned_abs() & 7,
            want.integer.unsigned_abs() & 7,
            "remquo quotient low bits: {}",
            detail()
        );
        if got.integer != 0 {
            assert_eq!(got.integer.signum(), want.integer.signum(), "remquo quotient sign: {}", detail());
        }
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
    if matches!(fun, Function::Fmod | Function::Remainder | Function::Remquo)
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
    if (fun.takes_exponent() || matches!(fun, Function::Fma | Function::Fdim))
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
    if matches!(fun, Function::Log | Function::Log2 | Function::Log10 | Function::Log1p) {
        // C leaves finite transcendental inexact unspecified. Required
        // domain/pole/range deltas and semantic outcomes remain independent.
        mask &= !math::INEXACT;
        let one = (f.bias() as u64) << f.fraction();
        let magnitude = f.magnitude(args[0]);
        let neg = args[0] & f.sign() != 0;
        let pole = if fun == Function::Log1p { args[0] == (f.sign() | one) } else { magnitude == 0 };
        let domain = neg && if fun == Function::Log1p { magnitude > one } else { magnitude != 0 };
        let error = if f.is_nan(args[0]) {
            math::Error::None
        } else if pole {
            math::Error::Pole
        } else if domain {
            math::Error::Domain
        } else if fun == Function::Log1p && f.is_subnormal(args[0]) {
            assert_eq!(got.bits, args[0], "Windows log1p subnormal identity: {}", detail());
            assert_eq!(got.flags, math::UNDERFLOW | math::INEXACT, "Windows log1p subnormal effects: {}", detail());
            // Public Microsoft contract has no errno report for this identity.
            mask &= !math::UNDERFLOW;
            record.policy_cases += 1;
            math::Error::None
        } else if got.flags & math::UNDERFLOW != 0 {
            math::Error::Underflow
        } else {
            math::Error::None
        };
        assert_eq!(got.error, error, "logarithm semantic error: {}", detail());
        if !f.is_nan(args[0]) && !pole && !domain && fun == Function::Log2 {
            let fraction = magnitude & f.fraction_mask();
            let field = magnitude >> f.fraction();
            if (field != 0 && fraction == 0) || (field == 0 && fraction.is_power_of_two()) {
                assert_eq!(got.flags, 0, "exact log2 power flags: {}", detail());
            }
        }
    }
    if matches!(fun, Function::Erf | Function::Erfc) {
        // D133 semantic descriptor, independent of the native errno number.
        // The adapter suppresses erf errno, while the core retains IEEE range.
        let finite_nonzero = f.magnitude(args[0]) != 0 && f.magnitude(args[0]) < f.infinity();
        let tiny = f.magnitude(got.bits) < 1 << f.fraction();
        let underflow = finite_nonzero && tiny;
        assert_eq!(
            got.error,
            if underflow { math::Error::Underflow } else { math::Error::None },
            "erf/erfc semantic error: {}",
            detail()
        );
        if !f.is_nan(args[0]) {
            assert_eq!(
                got.flags & (math::INVALID | math::DIVZERO | math::OVERFLOW),
                0,
                "erf/erfc forbidden effects: {}",
                detail()
            );
            assert_eq!(got.flags & math::UNDERFLOW != 0, underflow, "erf/erfc after-rounding tininess: {}", detail());
        }
    }
    if matches!(fun, Function::Tgamma | Function::Lgamma) {
        let magnitude = f.magnitude(args[0]);
        let exponent = (magnitude >> f.fraction()) as i32 - f.bias();
        let integral = magnitude == 0
            || exponent >= f.fraction() as i32
            || (exponent >= 0 && magnitude & ((1u64 << (f.fraction() as i32 - exponent)) - 1) == 0);
        let pole = magnitude == 0
            || (fun == Function::Lgamma && (args[0] & f.sign() != 0) && integral && magnitude < f.infinity());
        let domain = fun == Function::Tgamma
            && (args[0] & f.sign() != 0)
            && magnitude != 0
            && (integral || magnitude == f.infinity());
        let error = if f.is_nan(args[0]) {
            math::Error::None
        } else if pole {
            math::Error::Pole
        } else if domain {
            math::Error::Domain
        } else if got.flags & math::OVERFLOW != 0 {
            math::Error::Overflow
        } else if got.flags & math::UNDERFLOW != 0 {
            math::Error::Underflow
        } else {
            math::Error::None
        };
        assert_eq!(got.error, error, "gamma semantic error: {}", detail());
        if !f.is_nan(args[0]) {
            assert_eq!(got.flags & math::INVALID != 0, domain, "gamma domain flags: {}", detail());
            assert_eq!(got.flags & math::DIVZERO != 0, pole, "gamma pole flags: {}", detail());
        }
    }
    if fun.approximate() {
        mask &= !math::INEXACT;
    }
    if got.flags & mask != want.flags & mask {
        if !fun.approximate() {
            panic!("exception deltas: {}", detail());
        }
        if record.effect_failures < 4 {
            eprintln!("FAILED exception deltas: {}", detail());
        }
        record.effect_failures += 1;
        record.first_failure.get_or_insert_with(|| format!("exception deltas: {}", detail()));
    }
    if fun.takes_exponent() {
        let error = if got.flags & math::OVERFLOW != 0 {
            math::Error::Overflow
        } else if got.flags & math::UNDERFLOW != 0 {
            math::Error::Underflow
        } else {
            math::Error::None
        };
        assert_eq!(got.error, error, "scaling semantic error: {}", detail());
    }
    if fun == Function::Logb {
        let error = if f.magnitude(args[0]) == 0 { math::Error::Pole } else { math::Error::None };
        assert_eq!(got.error, error, "exponent semantic error: {}", detail());
    }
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
    run_references(&FUNCTIONS[..22], "exact");
}

#[test]
fn logarithm_mathematical_acceptance() {
    run_references(&FUNCTIONS[22..26], "logarithms");
}

#[test]
fn extended_mathematical_acceptance() {
    run_references(&FUNCTIONS[26..45], "extended");
}

#[test]
fn remquo_against_glibc() {
    run_references(&FUNCTIONS[45..46], "remquo");
}

#[test]
fn error_function_mathematical_acceptance() {
    run_references(&FUNCTIONS[51..53], "error-functions");
}

#[test]
fn gamma_mathematical_acceptance() {
    run_references(&FUNCTIONS[53..55], "gamma");
}

fn binary_transition_samples(f: Format, fun: Function) -> Vec<[u64; 3]> {
    let mut inputs = Vec::new();
    if !matches!(fun, Function::Hypot | Function::Pow) {
        return inputs;
    }
    for line in include_str!("../../../tools/math/binary-boundaries.txt").lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields[0] != fun.name() || fields[1] != if f == Format::Binary64 { "64" } else { "32" } {
            continue;
        }
        let args = [u64::from_str_radix(fields[2], 16).unwrap(), u64::from_str_radix(fields[3], 16).unwrap(), 0];
        let radius: i64 = fields[4].parse().unwrap();
        for axis in 0..2 {
            for delta in -radius..=radius {
                if let Some(value) = f.magnitude(args[axis]).checked_add_signed(delta)
                    && value < f.infinity()
                {
                    let mut tuple = args;
                    tuple[axis] = value | (args[axis] & f.sign());
                    inputs.push(tuple);
                }
            }
        }
    }
    inputs
}

fn run_references(functions: &[Function], family: &str) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m8b/math");
    fs::create_dir_all(&root).unwrap();
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    start_certified_capture(family, profile);
    let run = format!(
        "{}-{}-{profile}-{family}",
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
    writeln!(
        report,
        "# glibc {}\n# software FMA; SSE2 sqrt; FTZ=0 DAZ=0; exact threshold=0; approximate threshold=1",
        reference::version()
    )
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
    writeln!(report, "function\tprecision\tmode\tseed\traw\tstratified\tboundary\tvalid_extra\tfinite\tspecial\tsubnormal\tseparate_policy_cases\tbound_failures\tspecial_failures\teffect_failures\tworst_ulp\twitness\tfirst_failure").unwrap();
    let mut bound_failures = 0;
    let mut special_failures = 0;
    let mut effect_failures = 0;
    for f in [Format::Binary64, Format::Binary32] {
        let seed = if f == Format::Binary64 { SEED64 } else { SEED32 };
        let boundary = anchors(f);
        let mut log_boundary = Vec::new();
        let family_boundaries = if family.starts_with("bessel") {
            include_str!("../../../tools/math/bessel-boundaries.txt")
        } else if family == "gamma" {
            include_str!("../../../tools/math/gamma-boundaries.txt")
        } else if family == "error-functions" {
            include_str!("../../../tools/math/error-boundaries.txt")
        } else if family == "extended" {
            include_str!("../../../tools/math/elementary-boundaries.txt")
        } else {
            include_str!("../../../tools/math/logarithm-boundaries.txt")
        };
        for line in family_boundaries.lines().filter(|l| !l.starts_with('#')) {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields[0] != if f == Format::Binary64 { "64" } else { "32" } {
                continue;
            }
            let anchor = u64::from_str_radix(fields[1], 16).unwrap();
            let radius: i64 = fields[2].parse().unwrap();
            let magnitude = f.magnitude(anchor);
            for delta in -radius..=radius {
                if let Some(value) = magnitude.checked_add_signed(delta)
                    && (radius == 0 || value < f.infinity())
                {
                    log_boundary.push(value | (anchor & f.sign()));
                }
            }
        }
        log_boundary.sort_unstable();
        log_boundary.dedup();
        for &fun in functions {
            for rounding in MODES {
                let mut record = Record::default();
                let one = (f.bias() as u64) << f.fraction();
                check(f, fun, [one, one, one], 1, rounding, &mut record);
                let before_boundary = record.calls;
                for &x in &boundary {
                    if fun.arity() == 1 {
                        for n in if fun.takes_order() {
                            &[-2147483648, -4097, -4096, -64, -3, -2, -1, 0, 1, 2, 3, 64, 4096, 4097, 2147483647][..]
                        } else if fun.takes_exponent() {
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
                if fun.approximate() {
                    for &x in &log_boundary {
                        check(f, fun, [x, 0, 0], 0, rounding, &mut record);
                    }
                }
                for args in binary_transition_samples(f, fun) {
                    check(f, fun, args, 0, rounding, &mut record);
                }
                if fun.takes_exponent() {
                    // Every exact power of two and both range endpoints, with
                    // +/-16 input neighbors of one, under all active modes.
                    for n in -f.bias() - f.fraction() as i32..=f.bias() + 1 {
                        for delta in -16..=16 {
                            let x = one.checked_add_signed(delta).unwrap();
                            for sign in [0, f.sign()] {
                                check(f, fun, [x | sign, 0, 0], n, rounding, &mut record);
                            }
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
                        let n = if fun.takes_exponent() || fun.takes_order() {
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
                            let field = if matches!(fun, Function::Asin | Function::Acos | Function::Atanh) {
                                f.bias() - 1
                            } else {
                                f.bias()
                            };
                            *v = ((field as u64) << f.fraction()) | (b & f.fraction_mask());
                        }
                        let n =
                            if fun.takes_exponent() || fun.takes_order() { (raw.next() % 65) as i32 - 32 } else { 0 };
                        check(f, fun, args, n, rounding, &mut record);
                        extra += 1;
                    }
                }
                assert!(record.finite >= COUNT, "insufficient finite sample: {fun:?}");
                writeln!(report, "{}\t{f:?}\t{rounding:?}\t{seed:016x}\t{COUNT}\t{COUNT}\t{boundaries}\t{extra}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:x?}\t{:?}",
                    fun.name(), record.finite, record.special, record.subnormal, record.policy_cases, record.bound_failures, record.special_failures, record.effect_failures, record.worst, record.witness, record.first_failure).unwrap();
                bound_failures += record.bound_failures;
                special_failures += record.special_failures;
                effect_failures += record.effect_failures;
                report.flush().unwrap();
                eprintln!("{} {f:?} {rounding:?}: {} calls, worst {} ULP", fun.name(), record.calls, record.worst);
            }
        }
    }
    writeln!(
        report,
        "# native diagnostics skipped above |n|={NATIVE_ORDER_DIAGNOSTIC_LIMIT}: {}",
        NATIVE_ORDER_DIAGNOSTICS_SKIPPED.load(std::sync::atomic::Ordering::Relaxed)
    )
    .unwrap();
    report.flush().unwrap();
    fs::copy(&path, root.join(format!("{family}-{profile}.tsv"))).unwrap();
    let certified = finish_certified_capture();
    if functions.iter().any(|fun| fun.approximate()) {
        assert!(certified, "mandatory mathematical acceptance missing");
        eprintln!(
            "retained glibc diagnostics {family}: bound/class/effects={bound_failures}/{special_failures}/{effect_failures}; {}",
            path.display()
        );
    } else {
        assert_eq!(
            (bound_failures, special_failures, effect_failures),
            (0, 0, 0),
            "{family}: exact reference failure; {}",
            path.display()
        );
    }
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
    let mut record = Record::default();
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
        check(f, fun, args, n, rounding, &mut record);
    } else {
        check(Format::Binary64, Function::Round, [0x3fe0_0000_0000_0000, 0, 0], 0, Rounding::Down, &mut record);
        check(
            Format::Binary32,
            Function::Remainder,
            [0x7f07_3f82, 0xfede_4e2d, 0],
            0,
            Rounding::NearestEven,
            &mut record,
        );
        check(Format::Binary64, Function::Ldexp, [0x001f_ffff_ffff_ffff, 0, 0], -1, Rounding::NearestEven, &mut record);
    }
    assert_eq!(
        (record.bound_failures, record.special_failures, record.effect_failures),
        (0, 0, 0),
        "failed replay: {:?}",
        record.first_failure
    );
}

// These fingerprints replay the host core through the actual Win64 DLL ABI.
// They are NOT numeric accuracy references; logarithms_against_glibc remains
// an independent, mandatory and currently failing gate for some candidates.
#[test]
fn logarithm_exposure_fingerprints() {
    fn mix(hash: &mut u64, word: u64) {
        *hash = (*hash ^ word).wrapping_mul(0x100_0000_01b3);
    }
    let mut header = String::from(
        "// Host-core ABI fingerprints, not accuracy goldens. D126.\n// Regenerate with MINWINE_MATH_GENERATE_LOG_REPLAY=1 cargo test -p crt --features math-reference --test math_reference logarithm_exposure_fingerprints -- --exact\nstatic const struct { uint64_t hash; unsigned count; } log_replay[] = {\n",
    );
    for fun in &FUNCTIONS[22..26] {
        for f in [Format::Binary64, Format::Binary32] {
            for rounding in MODES {
                let mut random = Random(if f == Format::Binary64 { SEED64 } else { SEED32 });
                let mut inputs = Vec::new();
                for _ in 0..COUNT {
                    let bits = random.next();
                    inputs.push(if f == Format::Binary32 { bits & 0xffff_ffff } else { bits });
                }
                for line in
                    include_str!("../../../tools/math/logarithm-boundaries.txt").lines().filter(|l| !l.starts_with('#'))
                {
                    let fields: Vec<_> = line.split_whitespace().collect();
                    if fields[0] != if f == Format::Binary64 { "64" } else { "32" } {
                        continue;
                    }
                    let anchor = u64::from_str_radix(fields[1], 16).unwrap();
                    let radius: i64 = fields[2].parse().unwrap();
                    for delta in -radius..=radius {
                        if let Some(value) = f.magnitude(anchor).checked_add_signed(delta)
                            && (radius == 0 || value < f.infinity())
                        {
                            inputs.push(value | (anchor & f.sign()));
                        }
                    }
                }
                let mut hash = 0xcbf2_9ce4_8422_2325;
                for (i, &bits) in inputs.iter().enumerate() {
                    let out = math::evaluate(
                        f,
                        *fun,
                        [bits, 0, 0],
                        0,
                        Environment { rounding, ..Environment::NEAREST },
                        &Sse2,
                    );
                    mix(&mut hash, out.bits);
                    mix(&mut hash, u64::from((out.flags | if i % 2 != 0 { 4 } else { 0 }) & 0x3d));
                }
                use std::fmt::Write as _;
                writeln!(
                    header,
                    "    {{UINT64_C(0x{hash:016x}), {}}}, // {} {f:?} {rounding:?}",
                    inputs.len(),
                    fun.name()
                )
                .unwrap();
            }
        }
    }
    header.push_str("};\n");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/guest-progs/math_log_replay.h");
    if std::env::var_os("MINWINE_MATH_GENERATE_LOG_REPLAY").is_some() {
        fs::write(&path, &header).unwrap();
    } else {
        assert_eq!(fs::read_to_string(path).unwrap(), header, "regenerate logarithm ABI fingerprints");
    }
}

fn check_integer(f: Format, fun: Function, bits: u64, rounding: Rounding) {
    let reference = {
        let _guard = fp::TestEnvironment::new(mode(rounding), false, false, 0);
        reference::reference_call(fun.name(), f == Format::Binary32, [bits, 0, 0], 0)
    };
    let _guard = fp::TestEnvironment::new(mode(rounding), false, false, 0x21);
    let before = fp::mxcsr();
    let x87 = fp::x87_status();
    let out = math::evaluate(f, fun, [bits, 0, 0], 0, Environment { rounding, ..Environment::NEAREST }, &Sse2);
    let detail = || format!("{fun:?} {f:?} {rounding:?} {bits:016x}: {out:?}, native={reference:?}");
    assert_eq!(fp::mxcsr(), before, "integer operation changed incoming state");
    assert_eq!(fp::x87_status(), x87, "integer operation changed x87 state");
    let magnitude = f.magnitude(bits);
    if fun == Function::Ilogb {
        let (expected, flags) = if magnitude == 0 {
            (i32::MIN, math::INVALID)
        } else if magnitude >= f.infinity() {
            (i32::MAX, math::INVALID)
        } else {
            let field = magnitude >> f.fraction();
            let mut exponent = if field == 0 { 1 - f.bias() } else { field as i32 - f.bias() };
            if field == 0 {
                let mut fraction = magnitude;
                while fraction < (1 << f.fraction()) {
                    fraction *= 2;
                    exponent -= 1;
                }
            }
            assert_eq!(reference.bits, exponent as i64 as u64, "native exponent model: {}", detail());
            (exponent, 0)
        };
        assert_eq!(out.bits, expected as i64 as u64, "integer exponent: {}", detail());
        assert_eq!(out.flags, flags, "integer exponent flags: {}", detail());
        assert_eq!(out.error, if flags == 0 { math::Error::None } else { math::Error::Domain });
    } else {
        let width = fun.integer_width().unwrap();
        let value = reference.bits as i64;
        let limit = 1i128 << (width - 1);
        let valid = magnitude < f.infinity()
            && reference.flags & math::INVALID == 0
            && i128::from(value) >= -limit
            && i128::from(value) < limit;
        if valid {
            assert_eq!(out.bits, reference.bits, "integer reference: {}", detail());
            assert_eq!(
                out.flags,
                if matches!(fun, Function::Lrint | Function::Llrint) { reference.flags & math::INEXACT } else { 0 },
                "integer rounding effects: {}",
                detail()
            );
            assert_eq!(out.error, math::Error::None, "integer semantic error: {}", detail());
        } else {
            // Microsoft-documented zero for invalid lrint/llrint. Invalid
            // lround sentinel remains a separately recorded project policy.
            assert_eq!(
                (out.bits, out.flags, out.error),
                (0, math::INVALID, math::Error::Domain),
                "invalid integer result: {}",
                detail()
            );
        }
    }
    let field = magnitude >> f.fraction();
    let fraction = magnitude & f.fraction_mask();
    let negative = bits & f.sign() != 0;
    let expected = if field == (2 * f.bias() + 1) as u64 {
        if fraction != 0 {
            if fraction & (1 << (f.fraction() - 1)) != 0 { 2 } else { 1 }
        } else if negative {
            4
        } else {
            0x200
        }
    } else if field == 0 {
        if fraction == 0 {
            if negative { 0x20 } else { 0x40 }
        } else if negative {
            0x10
        } else {
            0x80
        }
    } else if negative {
        8
    } else {
        0x100
    };
    assert_eq!(math::fpclass(f, bits), expected, "Windows category model {f:?} {bits:016x}");
}

#[test]
fn integer_returns_and_category_models() {
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m8b/math");
    fs::create_dir_all(&root).unwrap();
    let mut report = File::create(root.join(format!("integers-{profile}.tsv"))).unwrap();
    writeln!(report, "dll\texport\tbase\tprecision\tmode\tseed\traw\tstratified\tboundary\tmetric\twitness").unwrap();
    for fun in &FUNCTIONS[46..51] {
        for f in [Format::Binary64, Format::Binary32] {
            let seed = if f == Format::Binary64 { SEED64 } else { SEED32 };
            for rounding in MODES {
                let one = (f.bias() as u64) << f.fraction();
                check_integer(f, *fun, one, rounding);
                let mut boundaries = anchors(f);
                for exponent in [31, 63] {
                    let anchor = ((f.bias() + exponent) as u64) << f.fraction();
                    for delta in -16..=16 {
                        for sign in [0, f.sign()] {
                            boundaries.push(anchor.checked_add_signed(delta).unwrap() | sign);
                        }
                    }
                }
                for x in &boundaries {
                    check_integer(f, *fun, *x, rounding);
                }
                let mut raw = Random(seed);
                let mut strat = Random(BOUNDARY_SEED);
                for i in 0..COUNT {
                    let random = raw.next();
                    let bits = if f == Format::Binary32 { random & 0xffff_ffff } else { random };
                    check_integer(f, *fun, bits, rounding);
                    let s = strat.next();
                    let exponents = if f == Format::Binary64 { 2047 } else { 255 };
                    let bits = ((i % exponents) as u64) << f.fraction()
                        | (s & f.fraction_mask())
                        | if s >> 63 != 0 { f.sign() } else { 0 };
                    check_integer(f, *fun, bits, rounding);
                }
                writeln!(report,"ucrtbase.dll\t{}{}\t{}\t{f:?}\t{rounding:?}\t{seed:016x}\t{COUNT}\t{COUNT}\t{}\texact-integer-and-category-no-ULP\t{one:016x}",fun.name(),if f==Format::Binary32 { "f" } else { "" },fun.name(),boundaries.len()).unwrap();
                report.flush().unwrap();
            }
        }
    }
}

fn extended_exposure_samples(f: Format, fun: Function) -> Vec<[u64; 3]> {
    let mut inputs = Vec::new();
    let mut random = Random(if f == Format::Binary64 { SEED64 } else { SEED32 });
    for _ in 0..COUNT {
        let mut tuple = [0; 3];
        for value in &mut tuple[..fun.arity()] {
            let b = random.next();
            *value = if f == Format::Binary32 { b & 0xffff_ffff } else { b };
        }
        inputs.push(tuple);
    }
    let common = anchors(f);
    for &x in &common {
        if fun.arity() == 1 {
            inputs.push([x, 0, 0]);
        } else {
            for &y in &common {
                inputs.push([x, y, 0]);
            }
        }
    }
    // The additional integer endpoints are a separate required boundary set.
    if fun.integer_width().is_some() {
        for exponent in [31, 63] {
            let anchor = ((f.bias() + exponent) as u64) << f.fraction();
            for delta in -16..=16 {
                for sign in [0, f.sign()] {
                    inputs.push([anchor.checked_add_signed(delta).unwrap() | sign, 0, 0]);
                }
            }
        }
    }
    if fun.approximate() {
        let boundaries = if matches!(fun, Function::Tgamma | Function::Lgamma) {
            include_str!("../../../tools/math/gamma-boundaries.txt")
        } else if matches!(fun, Function::Erf | Function::Erfc) {
            include_str!("../../../tools/math/error-boundaries.txt")
        } else {
            include_str!("../../../tools/math/elementary-boundaries.txt")
        };
        for line in boundaries.lines().filter(|l| !l.starts_with('#')) {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields[0] != if f == Format::Binary64 { "64" } else { "32" } {
                continue;
            }
            let anchor = u64::from_str_radix(fields[1], 16).unwrap();
            let radius: i64 = fields[2].parse().unwrap();
            for delta in -radius..=radius {
                if let Some(value) = f.magnitude(anchor).checked_add_signed(delta)
                    && (radius == 0 || value < f.infinity())
                {
                    inputs.push([value | (anchor & f.sign()), 0, 0]);
                }
            }
        }
    }
    inputs.extend(binary_transition_samples(f, fun));
    inputs
}

#[test]
fn extended_exposure_fingerprints() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/guest-progs");
    for (functions, identifier, file) in [
        (&FUNCTIONS[26..45], "transcendental_replay", "math_transcendental_replay.h"),
        (&FUNCTIONS[45..51], "integer_replay", "math_integer_replay.h"),
        (&FUNCTIONS[51..53], "error_replay", "math_error_replay.h"),
        (&FUNCTIONS[53..55], "gamma_replay", "math_gamma_replay.h"),
    ] {
        let mut text =
            String::from("// Generated host-core ABI fingerprints, not numerical accuracy references. D127-D130.\n");
        use std::fmt::Write as _;
        writeln!(text, "static const struct {{ uint64_t hash; unsigned count; }} {identifier}[] = {{").unwrap();
        for &fun in functions {
            for f in [Format::Binary64, Format::Binary32] {
                let samples = extended_exposure_samples(f, fun);
                for rounding in MODES {
                    let mut hash = 0xcbf2_9ce4_8422_2325u64;
                    for (index, args) in samples.iter().enumerate() {
                        let out =
                            math::evaluate(f, fun, *args, 0, Environment { rounding, ..Environment::NEAREST }, &Sse2);
                        let windows_flags = if fun == Function::Exp && f.magnitude(args[0]) == f.infinity() {
                            math::INVALID
                        } else {
                            0
                        };
                        hash = (hash ^ out.bits).wrapping_mul(0x100_0000_01b3);
                        hash = (hash
                            ^ u64::from((out.flags | windows_flags | if index % 2 != 0 { 4 } else { 0 }) & 0x3d))
                        .wrapping_mul(0x100_0000_01b3);
                        if fun == Function::Remquo {
                            hash = (hash ^ out.integer as i64 as u64).wrapping_mul(0x100_0000_01b3);
                        }
                    }
                    writeln!(
                        text,
                        "    {{UINT64_C(0x{hash:016x}), {}}}, // {} {f:?} {rounding:?}",
                        samples.len(),
                        fun.name()
                    )
                    .unwrap();
                }
            }
        }
        text.push_str("};\n");
        if std::env::var_os("MINWINE_MATH_GENERATE_EXTENDED_REPLAY").is_some() {
            fs::write(folder.join(file), text).unwrap();
        } else {
            assert_eq!(fs::read_to_string(folder.join(file)).unwrap(), text, "stale {identifier}");
        }
    }
}

#[test]
fn math_generation_outputs_are_fresh() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in [
        "generate.py",
        "logarithms.py",
        "elementary.py",
        "circular.py",
        "abi_headers.py",
        "error_functions.py",
        "binary_boundaries.py",
        "gamma.py",
        "quarter.py",
        "bessel.py",
        "bessel_order.py",
        "analytic_constants.py",
        "os_replay.py",
        "private-replay.py",
    ] {
        let result = Command::new("python3").arg(root.join("tools/math").join(file)).arg("--check").output().unwrap();
        assert!(result.status.success(), "generator {file}: {}", String::from_utf8_lossy(&result.stderr));
    }
}

/// Independent D131 rational stream; a child is always reaped, including on panic.
struct ComplexModel(std::process::Child);
impl Drop for ComplexModel {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn complex_exact_rational_model() {
    fn mode_number(r: Rounding) -> u32 {
        match r {
            Rounding::NearestEven | Rounding::NearestAway => 0,
            Rounding::Down => 1,
            Rounding::Up => 2,
            Rounding::TowardZero => 3,
        }
    }
    use std::io::{BufReader, Read};
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut child = ComplexModel(
        Command::new("python3")
            .arg(root.join("tools/math/complex_model.py"))
            .arg("--stream")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut stream = BufReader::new(child.0.stdout.take().unwrap());
    let mut magic = [0; 8];
    stream.read_exact(&mut magic).unwrap();
    assert_eq!(&magic, b"MWCX1\0\0\0");
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let mut report = File::create(root.join(format!("target/m8b/math/complex-{profile}.tsv"))).unwrap();
    writeln!(report, "operation\tvariant\tmode\traw\tstratified\tboundary\tmax_ulp\tfailures\twitness").unwrap();
    let mut counts = [[0usize; 3]; 36];
    let mut hashes = [0xcbf2_9ce4_8422_2325u64; 36];
    let mut replay_counts = [0usize; 36];
    let mut failures = [0usize; 36];
    let mut witnesses = [const { String::new() }; 36];
    loop {
        let mut record = [0; 64];
        if stream.read(&mut record[..1]).unwrap() == 0 {
            break;
        }
        stream.read_exact(&mut record[1..]).unwrap();
        let op = record[0] as usize;
        let f = if record[1] == 64 { Format::Binary64 } else { Format::Binary32 };
        let mode = record[2] as usize;
        let variant = record[3] as usize;
        let set = record[4] as usize;
        assert!(op < 3 && mode < 4 && variant < 3 && set < 3);
        let row = op * 12 + variant * 4 + mode;
        counts[row][set] += 1;
        let word = |i| u64::from_le_bytes(record[i..i + 8].try_into().unwrap());
        let args = [word(8), word(16), word(24), word(32)];
        let expected = [word(40), word(48)];
        let flags = u32::from_le_bytes(record[56..60].try_into().unwrap());
        let error = record[60];
        let fun =
            [math::ComplexFunction::Norm, math::ComplexFunction::Multiply, math::ComplexFunction::MultiplyReal][op];
        for old in [0, 0x21] {
            let _guard = fp::TestEnvironment::new(mode_number(MODES[mode]), false, false, old);
            let incoming = fp::mxcsr();
            let out = math::complex_evaluate(
                f,
                fun,
                [args[0], args[1]],
                [args[2], args[3]],
                Environment { rounding: MODES[mode], ..Environment::NEAREST },
            );
            assert_eq!(fp::mxcsr(), incoming, "pure complex core modified native state");
            if [out.bits, out.extra] != expected || out.flags != flags || out.error as u8 != error {
                failures[row] += 1;
                if witnesses[row].is_empty() {
                    witnesses[row] = format!(
                        "set={set} args={args:x?} expected={expected:x?}/{flags:x}/{error} actual={out:x?} old={old:x}"
                    );
                }
            }
        }
        if set != 1 {
            let old = if replay_counts[row] % 2 != 0 { 4 } else { 0 };
            for value in [expected[0], expected[1], u64::from(flags | old)] {
                hashes[row] = (hashes[row] ^ value).wrapping_mul(0x100_0000_01b3);
            }
            replay_counts[row] += 1;
        }
    }
    assert!(child.0.wait().unwrap().success(), "complex rational model failed");
    let mut text = String::from(
        "// D131 independent Fraction-model replay, exact components and effects.\nstatic const struct { uint64_t hash; unsigned count; } complex_replay[] = {\n",
    );
    use std::fmt::Write as _;
    for row in 0..36 {
        assert_eq!(counts[row][0], COUNT);
        assert_eq!(counts[row][1], COUNT);
        assert!(counts[row][2] > 0);
        writeln!(
            report,
            "{}\t{}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}",
            row / 12,
            (row / 4) % 3,
            MODES[row % 4],
            counts[row][0],
            counts[row][1],
            counts[row][2],
            if failures[row] == 0 { "0" } else { "FAIL" },
            failures[row],
            witnesses[row]
        )
        .unwrap();
        writeln!(text, "    {{UINT64_C(0x{:016x}), {}}},", hashes[row], replay_counts[row]).unwrap();
    }
    report.flush().unwrap();
    assert_eq!(failures.iter().sum::<usize>(), 0, "complex exact component failures; see complex-{profile}.tsv");
    text.push_str("};\n");
    let header = root.join("tests/guest-progs/math_complex_replay.h");
    if std::env::var_os("MINWINE_MATH_GENERATE_COMPLEX_REPLAY").is_some() {
        fs::write(header, text).unwrap();
    } else {
        assert_eq!(fs::read_to_string(header).unwrap(), text, "stale complex ABI replay");
    }
}

#[path = "math_reference/analytic.rs"]
mod analytic;

#[test]
fn mathematical_acceptance_rejects_corrupted_values_classes_and_effects() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folder = root.join("target/m8b/math").join(format!(
        "{}-{}-reference-selfcheck",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
        std::process::id()
    ));
    fs::create_dir_all(&folder).unwrap();
    let executable = build_certified_tool(&root, &folder, "scalar");
    for (name, input, code) in [
        ("valid_exact", "cbrt 64 2 3ff0000000000000 0 3ff0000000000000 0 0\n", 0),
        ("valid_tiny_exact", "hypot 32 0 3 4 5 0 0\n", 0),
        ("two_ulp_error", "cbrt 64 2 3ff0000000000000 0 3ff0000000000002 0 0\n", 7),
        ("wrong_zero_class", "exp2 64 0 c090c80000000000 0 0 0 0\n", 7),
        ("wrong_flag", "log 64 0 3ff0000000000000 0 0 1 0\n", 7),
        ("wrong_error", "log 64 0 3ff0000000000000 0 0 0 1\n", 7),
        ("lost_signaling_nan", "pow 64 0 7ff0000000000001 0 3ff0000000000000 1 0\n", 8),
    ] {
        let mut child = ComplexModel(
            Command::new(&executable)
                .arg("--accept")
                .stdin(Stdio::piped())
                .stdout(Stdio::from(File::create(folder.join(format!("{name}.log"))).unwrap()))
                .stderr(Stdio::from(File::create(folder.join(format!("{name}-identity.log"))).unwrap()))
                .spawn()
                .unwrap(),
        );
        let mut writer = child.0.stdin.take().unwrap();
        writer.write_all(input.as_bytes()).unwrap();
        drop(writer);
        assert_eq!(child.0.wait().unwrap().code(), Some(code), "reference gate did not enforce {name}");
    }
    let executable = build_certified_tool(&root, &folder, "analytic");
    for (name, input, code) in [
        ("valid_complex", "2 64 0 4008000000000000 4010000000000000 4000000000000000 3ff0000000000000 0 0\n", 0),
        (
            "corrupt_complex_component",
            "2 64 0 4008000000000000 4010000000000000 4000000000000002 3ff0000000000000 0 0\n",
            7,
        ),
        ("corrupt_complex_tiny_class", "2 64 1 3ff0000000000000 2 3ff0000000000000 1 30 4\n", 7),
        (
            "corrupt_complex_flags",
            "2 64 0 4008000000000000 4010000000000000 4000000000000000 3ff0000000000000 10 4\n",
            7,
        ),
    ] {
        let mut child = ComplexModel(
            Command::new(&executable)
                .arg("--accept")
                .stdin(Stdio::piped())
                .stdout(Stdio::from(File::create(folder.join(format!("{name}.log"))).unwrap()))
                .stderr(Stdio::from(File::create(folder.join(format!("{name}-identity.log"))).unwrap()))
                .spawn()
                .unwrap(),
        );
        let mut writer = child.0.stdin.take().unwrap();
        writer.write_all(input.as_bytes()).unwrap();
        drop(writer);
        assert_eq!(child.0.wait().unwrap().code(), Some(code), "complex reference gate did not enforce {name}");
    }
}

#[path = "math_reference/bessel.rs"]
mod bessel;

#[path = "math_reference/private_helpers.rs"]
mod private_helpers;

#[path = "math_reference/private_scale.rs"]
mod private_scale_helpers;

#[path = "math_reference/polynomial.rs"]
mod polynomial_helpers;
