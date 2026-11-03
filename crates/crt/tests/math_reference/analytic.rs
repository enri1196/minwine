use super::*;

fn capture_analytic(index: usize, f: Format, mode: usize, a: [u64; 4], got: Outcome) {
    CERTIFIED_CAPTURE.with_borrow_mut(|capture| {
        let capture = capture.as_mut().unwrap();
        let precision = if f == Format::Binary64 { 64 } else { 32 };
        if index == 18 {
            writeln!(
                capture.input.as_mut().unwrap(),
                "{index} {precision} {mode} {:x} {:x} {:x} {:x} {:x} {:x} {:x} {}",
                a[0],
                a[1],
                a[2],
                a[3],
                got.bits,
                got.extra,
                got.flags,
                got.error as u8
            )
            .unwrap();
        } else {
            writeln!(
                capture.input.as_mut().unwrap(),
                "{index} {precision} {mode} {:x} {:x} {:x} {:x} {:x} {}",
                a[0],
                a[1],
                got.bits,
                got.extra,
                got.flags,
                got.error as u8
            )
            .unwrap();
        }
        capture.tuples += 1;
    });
}

#[test]
fn analytic_boundary_development_probe() {
    use math::ComplexFunction::*;
    start_certified_capture("analytic", "boundarydevelopment");
    for f in [Format::Binary64, Format::Binary32] {
        let critical = analytic_critical(f);
        let unit = (f.bias() as u64) << f.fraction();
        for (index, fun) in [
            Abs, Argument, Sqrt, Exp, Log, Log10, Sin, Cos, Tan, Sinh, Cosh, Tanh, Asin, Acos, Atan, Asinh, Acosh,
            Atanh, Pow,
        ]
        .into_iter()
        .enumerate()
        {
            for &x in &critical {
                for &y in &critical {
                    for coordinate in 0..if index == 18 { 4 } else { 1 } {
                        let mut a = if index == 18 {
                            [unit, 0, unit - (1 << f.fraction()), unit - (2 << f.fraction())]
                        } else {
                            [x, y, 0, 0]
                        };
                        if index == 18 {
                            a[coordinate] = x;
                            a[(coordinate + 1) % 4] = y;
                        }
                        for (mode, rounding) in MODES.into_iter().enumerate() {
                            let got = math::complex_evaluate(
                                f,
                                fun,
                                [a[0], a[1]],
                                [a[2], a[3]],
                                Environment { rounding, ..Environment::NEAREST },
                            );
                            capture_analytic(index, f, mode, a, got);
                        }
                    }
                }
            }
        }
    }
    assert!(finish_certified_capture());
}

/// D162: exact and signed-zero cpow operands. The coordinate sweeps above fix
/// two components, so they never reach a non-unit real base with an exponent
/// other than 0.5. A real exponent crosses every finite base; a nonreal exponent
/// crosses the axis bases, whose phase is an exact multiple of pi/2.
fn analytic_pow_grid(f: Format) -> Vec<[u64; 4]> {
    let sign = f.sign();
    let one = f.bias() as u64;
    let scale = |exponent: u64| exponent << f.fraction();
    let half = 1 << (f.fraction() - 1);
    let largest = f.infinity() - 1;
    let four = scale(one + 2);
    let magnitudes =
        [0, scale(one), scale(one + 1), scale(one - 1), scale(one + 1) | half, scale(one) | half, four, 1, largest];
    let values: Vec<u64> = magnitudes.into_iter().flat_map(|m| [m, sign | m]).collect();
    let mut grid = Vec::new();
    for &a in &values {
        for &b in &values {
            for &c in &values {
                for &d in &values {
                    // MPC 1.4.1 gives this exact zero different signs at native
                    // and certified precision, so it has no certified sign (D162).
                    let unstable = c == four
                        && f.magnitude(d) == 0
                        && f.magnitude(a) == largest
                        && f.magnitude(b) == largest
                        && (a ^ b) & sign != 0;
                    if !unstable && (f.magnitude(d) == 0 || f.magnitude(a) == 0 || f.magnitude(b) == 0) {
                        grid.push([a, b, c, d]);
                    }
                }
            }
        }
    }
    grid
}

/// D162: axis and binary diagonal bases with larger real exponents. A diagonal
/// base with other digits is left out: past MPC's working precision the sign of
/// its exact zero is rounding noise that differs between MPC's own precisions.
fn analytic_pow_phase_set(f: Format) -> Vec<[u64; 4]> {
    let sign = f.sign();
    let one = f.bias() as u64;
    let integer = |value: u64| {
        let top = 63 - value.leading_zeros() as u64;
        (one + top) << f.fraction() | ((value ^ (1 << top)) << f.fraction() >> top)
    };
    let half = (one + 60) << f.fraction() | (1 << (f.fraction() - 1));
    let exponents = [5, 6, 7, 8, 12, 16, 20, 24, 48, 49, 50, 51, 52, 64, 65, 66, 67, 100, 1024]
        .map(integer)
        .into_iter()
        .chain([integer(1 << 60), half])
        .flat_map(|e| [e, sign | e]);
    let mut set = Vec::new();
    for exponent in exponents {
        for (m, diagonal) in
            [(integer(1), true), (integer(2), true), ((one - 1) << f.fraction(), true), (integer(3), false)]
        {
            let axes = [(0, m), (sign, m), (0, sign | m), (sign, sign | m)];
            let corners = [(m, m), (sign | m, m), (m, sign | m), (sign | m, sign | m)];
            for (a, b) in axes.into_iter().chain(corners.into_iter().filter(|_| diagonal)) {
                set.push([a, b, exponent, 0]);
                set.push([a, b, exponent, sign]);
            }
        }
    }
    set
}

#[test]
fn analytic_pow_grid_probe() {
    use math::ComplexFunction::Pow;
    start_certified_capture("analytic", "powgrid");
    for f in [Format::Binary64, Format::Binary32] {
        let mut tuples = analytic_pow_grid(f);
        tuples.extend(analytic_pow_phase_set(f));
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        let results: Vec<Vec<[Outcome; 4]>> = std::thread::scope(|scope| {
            let handles: Vec<_> = tuples
                .chunks(tuples.len().div_ceil(workers))
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .map(|a| {
                                MODES.map(|rounding| {
                                    math::complex_evaluate(
                                        f,
                                        Pow,
                                        [a[0], a[1]],
                                        [a[2], a[3]],
                                        Environment { rounding, ..Environment::NEAREST },
                                    )
                                })
                            })
                            .collect()
                    })
                })
                .collect();
            handles.into_iter().map(|handle| handle.join().unwrap()).collect()
        });
        for (a, outcomes) in tuples.iter().zip(results.into_iter().flatten()) {
            for (mode, got) in outcomes.into_iter().enumerate() {
                capture_analytic(18, f, mode, *a, got);
            }
        }
    }
    assert!(finish_certified_capture());
}

#[test]
fn analytic_raw_development_probe() {
    use math::ComplexFunction::*;
    start_certified_capture("analytic", "rawdevelopment");
    for f in [Format::Binary64, Format::Binary32] {
        let mut random = Random(0x54ce_4d9b_a7fe_2013);
        for (index, fun) in [
            Abs, Argument, Sqrt, Exp, Log, Log10, Sin, Cos, Tan, Sinh, Cosh, Tanh, Asin, Acos, Atan, Asinh, Acosh,
            Atanh, Pow,
        ]
        .into_iter()
        .enumerate()
        {
            for sample in 0..512 {
                let mut values = [0; 4];
                for (coordinate, value) in values.iter_mut().enumerate() {
                    let bits = random.next();
                    *value = if sample < 256 {
                        if f == Format::Binary64 { bits } else { bits & 0xffff_ffff }
                    } else {
                        let exponents = if f == Format::Binary64 { 2047 } else { 255 };
                        ((bits >> 63) * f.sign())
                            | (((sample + coordinate * 683) % exponents) as u64) << f.fraction()
                            | (bits & f.fraction_mask())
                    };
                }
                for (mode, rounding) in MODES.into_iter().enumerate() {
                    let got = math::complex_evaluate(
                        f,
                        fun,
                        [values[0], values[1]],
                        [values[2], values[3]],
                        Environment { rounding, ..Environment::NEAREST },
                    );
                    CERTIFIED_CAPTURE.with_borrow_mut(|capture| {
                        let capture = capture.as_mut().unwrap();
                        let precision = if f == Format::Binary64 { 64 } else { 32 };
                        if index == 18 {
                            writeln!(
                                capture.input.as_mut().unwrap(),
                                "{index} {precision} {mode} {:x} {:x} {:x} {:x} {:x} {:x} {:x} {}",
                                values[0],
                                values[1],
                                values[2],
                                values[3],
                                got.bits,
                                got.extra,
                                got.flags,
                                got.error as u8
                            )
                            .unwrap();
                        } else {
                            writeln!(
                                capture.input.as_mut().unwrap(),
                                "{index} {precision} {mode} {:x} {:x} {:x} {:x} {:x} {}",
                                values[0],
                                values[1],
                                got.bits,
                                got.extra,
                                got.flags,
                                got.error as u8
                            )
                            .unwrap();
                        }
                        capture.tuples += 1;
                    });
                }
            }
        }
    }
    assert!(finish_certified_capture());
}

#[test]
fn analytic_development_probe() {
    use math::ComplexFunction::*;
    start_certified_capture("analytic", "development");
    for (index, fun) in [
        Abs, Argument, Sqrt, Exp, Log, Log10, Sin, Cos, Tan, Sinh, Cosh, Tanh, Asin, Acos, Atan, Asinh, Acosh, Atanh,
        Pow,
    ]
    .into_iter()
    .enumerate()
    {
        for (x, y) in [
            (0.5, 0.25),
            (2.0, 3.0),
            (-2.0, 3.0),
            (2.0, -3.0),
            (-2.0, -3.0),
            (1e100, 1e-100),
            (1e-100, 1e-100),
            (0., 0.),
            (-0., -0.),
            (1., 0.),
            (-1., -0.),
            (2., 0.),
            (-2., -0.),
            (0., 1.),
            (-0., -1.),
            (0., 2.),
            (-0., -2.),
            (f64::from_bits(1), f64::from_bits(1)),
            (1., f64::from_bits(1)),
            (f64::MAX, f64::from_bits(1)),
            (f64::INFINITY, 2.),
            (f64::NEG_INFINITY, 2.),
            (2., f64::INFINITY),
            (f64::INFINITY, f64::INFINITY),
            (f64::INFINITY, 0.),
            (f64::NEG_INFINITY, -0.),
            (0., f64::INFINITY),
            (f64::NAN, 0.),
            (f64::NAN, 2.),
            (f64::NAN, f64::INFINITY),
            (0., f64::NAN),
            (2., f64::NAN),
            (f64::INFINITY, f64::NAN),
            (f64::NEG_INFINITY, f64::NAN),
        ] {
            for (mode, rounding) in MODES.into_iter().enumerate() {
                let a = [f64::to_bits(x), f64::to_bits(y)];
                let b = [f64::to_bits(0.5), f64::to_bits(0.25)];
                let got = math::complex_evaluate(
                    Format::Binary64,
                    fun,
                    a,
                    b,
                    Environment { rounding, ..Environment::NEAREST },
                );
                CERTIFIED_CAPTURE.with_borrow_mut(|capture| {
                    let capture = capture.as_mut().unwrap();
                    if index == 18 {
                        writeln!(
                            capture.input.as_mut().unwrap(),
                            "{index} 64 {mode} {:x} {:x} {:x} {:x} {:x} {:x} {:x} {}",
                            a[0],
                            a[1],
                            b[0],
                            b[1],
                            got.bits,
                            got.extra,
                            got.flags,
                            got.error as u8
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            capture.input.as_mut().unwrap(),
                            "{index} 64 {mode} {:x} {:x} {:x} {:x} {:x} {}",
                            a[0],
                            a[1],
                            got.bits,
                            got.extra,
                            got.flags,
                            got.error as u8
                        )
                        .unwrap();
                    }
                    capture.tuples += 1;
                });
            }
        }
    }
    assert!(finish_certified_capture());
}

// D139: GNU C99 complex references stay behind a native-precision C shim.
fn analytic_critical(f: Format) -> Vec<u64> {
    let sign = f.sign();
    let unit = (f.bias() as u64) << f.fraction();
    let normal = 1 << f.fraction();
    let pi2 = if f == Format::Binary64 { 0x3ff9_21fb_5444_2d18 } else { 0x3fc9_0fdb };
    vec![
        0,
        sign,
        1,
        sign | 1,
        normal,
        sign | normal,
        unit - 1,
        unit,
        unit + 1,
        sign | unit,
        unit + (1 << f.fraction()),
        sign | (unit + (1 << f.fraction())),
        pi2 - 1,
        pi2,
        pi2 + 1,
        f.infinity() - 1,
        sign | (f.infinity() - 1),
        f.infinity(),
        sign | f.infinity(),
        f.infinity() | f.quiet() | 123,
        f.infinity() | 1,
    ]
}

fn analytic_complex_samples(f: Format, function: usize) -> (Vec<[u64; 4]>, usize) {
    let mut samples = Vec::new();
    let mut raw_count = 0;
    let mut raw = Random(if f == Format::Binary64 { SEED64 } else { SEED32 });
    let mut stratified = Random(BOUNDARY_SEED);
    for strat in [false, true] {
        let mut i = 0;
        let mut valid = 0;
        while i < COUNT || (!strat && valid < COUNT) {
            let mut tuple = [0; 4];
            let arity = if function == 18 { 4 } else { 2 };
            for (component, value) in tuple[..arity].iter_mut().enumerate() {
                let bits = if strat { stratified.next() } else { raw.next() };
                *value = if strat {
                    let (exponents, stride) = if f == Format::Binary64 { (2047, 683) } else { (255, 85) };
                    let exponent = (i + component * stride) % exponents;
                    (if bits >> 63 != 0 { f.sign() } else { 0 })
                        | ((exponent as u64) << f.fraction())
                        | (bits & f.fraction_mask())
                } else if f == Format::Binary32 {
                    bits & 0xffff_ffff
                } else {
                    bits
                };
            }
            samples.push(tuple);
            if tuple[..arity].iter().all(|&bits| f.magnitude(bits) < f.infinity()) {
                valid += 1;
            }
            i += 1;
        }
        if !strat {
            raw_count = i;
        }
    }
    let boundary = anchors(f);
    if function < 3 {
        for x in &boundary {
            for y in &boundary {
                samples.push([*x, *y, 0, 0]);
            }
        }
    } else {
        let critical = analytic_critical(f);
        let unit = (f.bias() as u64) << f.fraction();
        for &x in &boundary {
            for &c in &critical {
                if function == 18 {
                    for coordinate in 0..4 {
                        let mut tuple = [unit, 0, unit - (1 << f.fraction()), unit - (2 << f.fraction())];
                        tuple[coordinate] = x;
                        tuple[(coordinate + 1) % 4] = c;
                        samples.push(tuple);
                    }
                } else {
                    samples.push([x, c, 0, 0]);
                    samples.push([c, x, 0, 0]);
                }
            }
        }
    }
    (samples, raw_count)
}

#[test]
fn analytic_complex_mathematical_acceptance() {
    use math::ComplexFunction;
    use std::io::{BufRead, BufReader};
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    start_certified_capture("analytic", profile);
    let folder = root.join("target/m8b/math").join(format!(
        "{}-{}-{profile}-analytic",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
        std::process::id()
    ));
    fs::create_dir_all(&folder).unwrap();
    let mut report = File::create(folder.join("results.tsv")).unwrap();
    command(&mut report, "cc", &["--version"]);
    command(&mut report, "rustc", &["-Vv"]);
    command(&mut report, "ldd", &["--version"]);
    let executable = folder.join("native-complex-reference");
    let compile = Command::new("cc")
        .args(["-std=c11", "-O0", "-Wall", "-Wextra", "-Werror", "-fno-builtin", "-fno-fast-math", "-frounding-math"])
        .arg(root.join("tools/math/complex-reference.c"))
        .args(["-ldl", "-lm", "-o"])
        .arg(&executable)
        .output()
        .unwrap();
    assert!(compile.status.success(), "native complex shim: {}", String::from_utf8_lossy(&compile.stderr));
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, OnceLock};
    let mut hashes = [0u64; 152];
    let mut counts = [0usize; 152];
    let mut all_failures = 0;
    writeln!(report,"function\tprecision\tmode\traw\tstratified\tboundary\ttuples\tworst_ulp\tbound_failures\tspecial_failures\teffect_failures\twitness").unwrap();
    let functions = [
        ComplexFunction::Abs,
        ComplexFunction::Argument,
        ComplexFunction::Sqrt,
        ComplexFunction::Exp,
        ComplexFunction::Log,
        ComplexFunction::Log10,
        ComplexFunction::Sin,
        ComplexFunction::Cos,
        ComplexFunction::Tan,
        ComplexFunction::Sinh,
        ComplexFunction::Cosh,
        ComplexFunction::Tanh,
        ComplexFunction::Asin,
        ComplexFunction::Acos,
        ComplexFunction::Atan,
        ComplexFunction::Asinh,
        ComplexFunction::Acosh,
        ComplexFunction::Atanh,
        ComplexFunction::Pow,
    ];
    struct UnitResult {
        hash: u64,
        worst: u64,
        bound_failures: usize,
        special_failures: usize,
        effect_failures: usize,
        witness: Option<String>,
        samples: usize,
        replay_count: usize,
        raw_count: usize,
    }
    // Each (precision, function, mode) unit is independent: it owns its native
    // diagnostic shim and floating-point environment, and the certified stream
    // is order-insensitive. Results are reported in fixed unit order.
    let formats = [Format::Binary64, Format::Binary32];
    let units: Vec<(usize, usize, usize)> = (0..2)
        .flat_map(|p| (0..functions.len()).flat_map(move |fi| (0..MODES.len()).map(move |m| (p, fi, m))))
        .collect();
    let sample_cache: Vec<OnceLock<(Vec<[u64; 4]>, usize)>> =
        (0..2 * functions.len()).map(|_| OnceLock::new()).collect();
    let results: Vec<Mutex<Option<UnitResult>>> = units.iter().map(|_| Mutex::new(None)).collect();
    let fan = Mutex::new(CERTIFIED_CAPTURE.with_borrow_mut(|capture| capture.as_mut().and_then(|c| c.input.take())));
    let captured = AtomicUsize::new(0);
    let next_unit = AtomicUsize::new(0);
    let workers = std::env::var("MINWINE_MATH_REFERENCE_THREADS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).max(1)));
    std::thread::scope(|scope| {
        for worker in 0..workers {
            let (executable, folder, units, sample_cache, results, fan, captured, next_unit, functions) =
                (&executable, &folder, &units, &sample_cache, &results, &fan, &captured, &next_unit, &functions);
            scope.spawn(move || {
                let mut child = ComplexModel(
                    Command::new(executable)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::from(File::create(folder.join(format!("native-symbols-{worker}.log"))).unwrap()))
                        .spawn()
                        .unwrap(),
                );
                let mut input = BufWriter::new(child.0.stdin.take().unwrap());
                let mut output = BufReader::new(child.0.stdout.take().unwrap());
                loop {
                    let unit = next_unit.fetch_add(1, Ordering::Relaxed);
                    let Some(&(precision_index, function_index, mode_index)) = units.get(unit) else { break };
                    let f = formats[precision_index];
                    let fun = functions[function_index];
                    let rounding = MODES[mode_index];
                    let (samples, raw_count) = sample_cache[precision_index * functions.len() + function_index]
                        .get_or_init(|| analytic_complex_samples(f, function_index));
                    let raw_count = *raw_count;
                    let mut hash = 0xcbf2_9ce4_8422_2325u64;
                    let mut worst = 0;
                    let mut bound_failures = 0;
                    let mut special_failures = 0;
                    let mut effect_failures = 0;
                    let mut witness = None;
                    let mut finite = 0;
                    let mut replay_count = 0usize;
                    let mut batch = String::new();
                    let mut batch_lines = 0;
                    let precision = if f == Format::Binary64 { 64 } else { 32 };
                    for (index, &args) in samples.iter().enumerate() {
                        if function_index == 18 {
                            writeln!(
                                input,
                                "{function_index} {precision} {mode_index} {:x} {:x} {:x} {:x}",
                                args[0], args[1], args[2], args[3]
                            )
                            .unwrap();
                        } else {
                            writeln!(input, "{function_index} {precision} {mode_index} {:x} {:x}", args[0], args[1])
                                .unwrap();
                        }
                        input.flush().unwrap();
                        let mut line = String::new();
                        assert_ne!(output.read_line(&mut line).unwrap(), 0, "native complex shim stopped");
                        let fields: Vec<_> = line.split_whitespace().collect();
                        assert_eq!(fields.len(), 4, "native complex record");
                        let want =
                            [u64::from_str_radix(fields[0], 16).unwrap(), u64::from_str_radix(fields[1], 16).unwrap()];
                        let flags = u32::from_str_radix(fields[2], 16).unwrap();
                        let errno: i32 = fields[3].parse().unwrap();
                        let env = Environment { rounding, ..Environment::NEAREST };
                        let mut got = Outcome::exact(0);
                        for old in [0, 0x21] {
                            let _guard = fp::TestEnvironment::new(mode_index as u32, false, false, old);
                            let before = fp::mxcsr();
                            let x87 = fp::x87_status();
                            let out = math::complex_evaluate(f, fun, [args[0], args[1]], [args[2], args[3]], env);
                            assert_eq!(fp::mxcsr(), before, "analytic core changed MXCSR");
                            assert_eq!(fp::x87_status(), x87, "analytic core changed x87");
                            if old == 0 {
                                got = out;
                            } else {
                                assert_eq!(out, got, "old state changed analytic result");
                            }
                        }
                        if function_index == 18 {
                            writeln!(
                                batch,
                                "{function_index} {precision} {mode_index} {:x} {:x} {:x} {:x} {:x} {:x} {:x} {}",
                                args[0], args[1], args[2], args[3], got.bits, got.extra, got.flags, got.error as u8
                            )
                            .unwrap();
                        } else {
                            writeln!(
                                batch,
                                "{function_index} {precision} {mode_index} {:x} {:x} {:x} {:x} {:x} {}",
                                args[0], args[1], got.bits, got.extra, got.flags, got.error as u8
                            )
                            .unwrap();
                        }
                        batch_lines += 1;
                        if batch.len() >= 1 << 20 {
                            if let Some(fan) = fan.lock().unwrap().as_mut() {
                                fan.write_all(batch.as_bytes()).unwrap();
                                captured.fetch_add(batch_lines, Ordering::Relaxed);
                            }
                            batch.clear();
                            batch_lines = 0;
                        }
                        let mut failed = false;
                        for (actual, expected) in [got.bits, got.extra].into_iter().zip(want) {
                            match compare(f, actual, expected) {
                                Ok(Some(distance)) => {
                                    worst = worst.max(distance);
                                    if distance > 1 {
                                        bound_failures += 1;
                                        failed = true;
                                    }
                                    if f.is_subnormal(actual) != f.is_subnormal(expected) {
                                        special_failures += 1;
                                        failed = true;
                                    }
                                }
                                Ok(None) => {}
                                Err(_) => {
                                    special_failures += 1;
                                    failed = true;
                                }
                            }
                        }
                        if got.flags & 0x1d != flags & 0x1d {
                            effect_failures += 1;
                            failed = true;
                        }
                        if failed && witness.is_none() {
                            witness = Some(format!(
                                "args={args:x?} DUT={got:x?} reference={want:x?} flags={flags:x} errno={errno}"
                            ));
                        }
                        if f.magnitude(got.bits) < f.infinity() {
                            finite += 1;
                        }
                        // Guest ABI replay: every 64th tuple of each random stream and every 16th boundary tuple.
                        let stream_index = if index < raw_count { index } else { index - raw_count };
                        if if index >= raw_count + COUNT {
                            (index - raw_count - COUNT).is_multiple_of(16)
                        } else {
                            stream_index % 64 == 0
                        } {
                            let old = if !replay_count.is_multiple_of(2) { 4 } else { 0 };
                            for value in [got.bits, got.extra, u64::from(got.flags | old)] {
                                hash = (hash ^ value).wrapping_mul(0x100_0000_01b3);
                            }
                            replay_count += 1;
                        }
                    }
                    if !batch.is_empty()
                        && let Some(fan) = fan.lock().unwrap().as_mut()
                    {
                        fan.write_all(batch.as_bytes()).unwrap();
                        captured.fetch_add(batch_lines, Ordering::Relaxed);
                    }
                    if function_index < 3 {
                        assert!(finite >= COUNT, "analytic finite budget");
                    }
                    *results[unit].lock().unwrap() = Some(UnitResult {
                        hash,
                        worst,
                        bound_failures,
                        special_failures,
                        effect_failures,
                        witness,
                        samples: samples.len(),
                        replay_count,
                        raw_count,
                    });
                }
                drop(input);
                assert!(child.0.wait().unwrap().success(), "native complex reference child failed");
            });
        }
    });
    let streamed_fan = fan.into_inner().unwrap();
    CERTIFIED_CAPTURE.with_borrow_mut(|capture| {
        if let Some(capture) = capture {
            capture.input = streamed_fan;
            capture.tuples += captured.load(Ordering::Relaxed);
        }
    });
    for (unit, &(precision_index, function_index, mode_index)) in units.iter().enumerate() {
        let r = results[unit].lock().unwrap().take().expect("analytic unit result");
        let (f, fun, rounding) = (formats[precision_index], functions[function_index], MODES[mode_index]);
        let row = function_index * 8 + precision_index * 4 + mode_index;
        hashes[row] = r.hash;
        counts[row] = r.replay_count;
        all_failures += r.bound_failures + r.special_failures + r.effect_failures;
        let (worst, bound_failures, special_failures, effect_failures) =
            (r.worst, r.bound_failures, r.special_failures, r.effect_failures);
        writeln!(report,"{fun:?}\t{f:?}\t{rounding:?}\t{}\t{COUNT}\t{}\t{}\t{worst}\t{bound_failures}\t{special_failures}\t{effect_failures}\t{:?}",r.raw_count,r.samples-r.raw_count-COUNT,r.samples,r.witness).unwrap();
        eprintln!(
            "{fun:?} {f:?} {rounding:?}: {} tuples, worst {worst} ULP, failures {bound_failures}/{special_failures}/{effect_failures}",
            r.samples
        );
    }
    report.flush().unwrap();
    assert!(finish_certified_capture(), "mandatory complex mathematical acceptance missing");
    let mut header = String::from(
        "// D139 host-core ABI fingerprints, NOT numerical references.\nstatic const struct { uint64_t hash; unsigned count; } analytic_replay[] = {\n",
    );
    use std::fmt::Write as _;
    for row in 0..152 {
        writeln!(header, "    {{UINT64_C(0x{:016x}), {}}},", hashes[row], counts[row]).unwrap();
    }
    header.push_str("};\n");
    let path = root.join("tests/guest-progs/math_analytic_replay.h");
    if std::env::var_os("MINWINE_MATH_GENERATE_ANALYTIC_REPLAY").is_some() {
        fs::write(path, header).unwrap();
    } else {
        assert_eq!(fs::read_to_string(path).unwrap(), header, "stale analytic ABI replay");
    }
    fs::copy(folder.join("results.tsv"), root.join(format!("target/m8b/math/analytic-{profile}.tsv"))).unwrap();
    eprintln!(
        "retained glibc analytic diagnostics: {all_failures} numeric/class/effect comparisons; {}",
        folder.display()
    );
}
