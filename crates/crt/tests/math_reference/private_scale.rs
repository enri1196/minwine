use super::*;

struct FractionModel(Child);
impl Drop for FractionModel {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn check_scale(
    input: &mut BufWriter<ChildStdin>,
    format: Format,
    kind: &str,
    bits: u64,
    exponent: i32,
    environment: Environment,
    old_flags: u32,
) {
    let _guard = fp::TestEnvironment::new(mode(environment.rounding), environment.ftz, environment.daz, old_flags);
    let before = fp::mxcsr();
    let x87 = fp::x87_status();
    let outcome = match kind {
        "scale" => math::private_scale::scale(format, bits, exponent, environment),
        "integer" => math::private_scale::integer(format, bits, exponent as i16),
        _ => math::private_scale::unscale(format, bits),
    };
    assert_eq!(fp::mxcsr(), before, "private scale changed hardware state");
    assert_eq!(fp::x87_status(), x87, "private scale changed x87");
    let class = math::private_class::classify(format, outcome.bits);
    writeln!(
        input,
        "{} {} {} {bits:x} {exponent} {} {} {:x} {} {} {class} {}",
        kind,
        if format == Format::Binary64 { 64 } else { 32 },
        mode(environment.rounding),
        u8::from(environment.ftz),
        u8::from(environment.daz),
        outcome.bits,
        outcome.flags,
        outcome.error as u8,
        outcome.integer,
    )
    .unwrap();
}

#[test]
fn private_scale_and_unscale_exact_fraction_models() {
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folder = std::env::var_os("MINWINE_MATH_SCALE_DIR").map(PathBuf::from).unwrap_or_else(|| {
        root.join(format!(
            "target/m8b/task11/private-scale/{}-{}-{profile}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
            std::process::id()
        ))
    });
    fs::create_dir_all(&folder).unwrap();
    let log = folder.join(format!("fraction-{profile}.log"));
    let output = File::create(&log).unwrap();
    let child = Command::new("python3")
        .arg(root.join("tools/math/private-scale-model.py"))
        .stdin(Stdio::piped())
        .stdout(Stdio::from(output.try_clone().unwrap()))
        .stderr(Stdio::from(output))
        .spawn()
        .unwrap();
    let mut model = FractionModel(child);
    let mut input = BufWriter::new(model.0.stdin.take().unwrap());
    let mut report = File::create(folder.join(format!("samples-{profile}.tsv"))).unwrap();
    writeln!(report, "export\tprecision\tmode\tseed\traw\tstratified\tboundary\tmetric").unwrap();
    let exponents = [
        i32::MIN,
        i32::MAX,
        -4096,
        -2099,
        -1075,
        -1074,
        -1022,
        -150,
        -149,
        -126,
        -1,
        0,
        1,
        127,
        128,
        1023,
        1024,
        2099,
        4096,
    ];
    let mut total = 0;
    for (name, format, scale) in [
        ("_dscale", Format::Binary64, true),
        ("_ldscale", Format::Binary64, true),
        ("_fdscale", Format::Binary32, true),
        ("_dunscale", Format::Binary64, false),
        ("_ldunscale", Format::Binary64, false),
        ("_fdunscale", Format::Binary32, false),
        ("_o__dscale", Format::Binary64, true),
        ("_o__ldscale", Format::Binary64, true),
        ("_o__fdscale", Format::Binary32, true),
        ("_o__dunscale", Format::Binary64, false),
        ("_o__ldunscale", Format::Binary64, false),
    ] {
        let seed = if format == Format::Binary64 { SEED64 } else { SEED32 };
        for rounding in MODES {
            let mut raw = Random(seed);
            let mut stratified = Random(BOUNDARY_SEED);
            let mut state = Random(0x454e_565f_4142_4921);
            for i in 0..COUNT {
                let bits = raw.next() & ((format.sign() - 1) | format.sign());
                let random = stratified.next();
                let strat = (random & (format.sign() | format.fraction_mask()))
                    | (((i as u64) % ((2 * format.bias() + 2) as u64)) << format.fraction());
                let sample = state.next();
                let exponent = if i % 4 == 0 { sample as i32 } else { exponents[(i / 4) % exponents.len()] };
                let environment = Environment { rounding, ftz: sample & 0x40 != 0, daz: sample & 0x80 != 0 };
                for value in [bits, strat] {
                    check_scale(
                        &mut input,
                        format,
                        if scale { "scale" } else { "unscale" },
                        value,
                        exponent,
                        environment,
                        (sample & 63) as u32,
                    );
                    total += 1;
                }
            }
            let mut boundary = 0;
            for bits in anchors(format) {
                for &exponent in &exponents {
                    for (ftz, daz) in [(false, false), (true, true), (true, false), (false, true)] {
                        check_scale(
                            &mut input,
                            format,
                            if scale { "scale" } else { "unscale" },
                            bits,
                            exponent,
                            Environment { rounding, ftz, daz },
                            0x21,
                        );
                        boundary += 1;
                        total += 1;
                    }
                }
            }
            writeln!(
                report,
                "{name}\t{}\t{rounding:?}\t{seed:016x}\t{COUNT}\t{COUNT}\t{boundary}\texact_fraction",
                if format == Format::Binary64 { 64 } else { 32 }
            )
            .unwrap();
            report.flush().unwrap();
        }
    }
    drop(input);
    let status = model.0.wait().unwrap();
    let text = fs::read_to_string(&log).unwrap();
    assert!(status.success(), "exact private scale model failed: {status}; {}", log.display());
    assert!(text.contains(&format!("SUMMARY count={total} failures=0 ")), "model dropped observations: {text}");
    eprintln!("exact private scale acceptance: {total} tuples; {}", log.display());
}

#[test]
fn private_integer_exact_fraction_models() {
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let folder = std::env::var_os("MINWINE_MATH_INTEGER_DIR").map(PathBuf::from).unwrap_or_else(|| {
        root.join(format!(
            "target/m8b/task11/private-integer/{}-{}-{profile}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
            std::process::id()
        ))
    });
    fs::create_dir_all(&folder).unwrap();
    let log = folder.join(format!("fraction-{profile}.log"));
    let output = File::create(&log).unwrap();
    let child = Command::new("python3")
        .arg(root.join("tools/math/private-scale-model.py"))
        .stdin(Stdio::piped())
        .stdout(Stdio::from(output.try_clone().unwrap()))
        .stderr(Stdio::from(output))
        .spawn()
        .unwrap();
    let mut model = FractionModel(child);
    let mut input = BufWriter::new(model.0.stdin.take().unwrap());
    let mut report = File::create(folder.join(format!("samples-{profile}.tsv"))).unwrap();
    writeln!(report, "export\tprecision\tmode\tseed\traw\tstratified\tboundary\tmetric").unwrap();
    let exponents =
        [i16::MIN, -1074, -1022, -150, -149, -126, -53, -52, -24, -23, -1, 0, 1, 23, 24, 52, 53, 1024, i16::MAX];
    let mut total = 0;
    for (name, format) in [
        ("_d_int", Format::Binary64),
        ("_ld_int", Format::Binary64),
        ("_fd_int", Format::Binary32),
        ("_o__d_int", Format::Binary64),
        ("_o__ld_int", Format::Binary64),
        ("_o__fd_int", Format::Binary32),
    ] {
        let seed = if format == Format::Binary64 { SEED64 } else { SEED32 };
        for rounding in MODES {
            let mut raw = Random(seed);
            let mut stratified = Random(BOUNDARY_SEED);
            let mut state = Random(0x454e_565f_4142_4921);
            for i in 0..COUNT {
                let bits = raw.next() & ((format.sign() - 1) | format.sign());
                let random = stratified.next();
                let strat = (random & (format.sign() | format.fraction_mask()))
                    | (((i as u64) % ((2 * format.bias() + 2) as u64)) << format.fraction());
                let sample = state.next();
                let exponent = if i % 4 == 0 { sample as i16 } else { exponents[(i / 4) % exponents.len()] };
                let environment = Environment { rounding, ftz: sample & 0x40 != 0, daz: sample & 0x80 != 0 };
                for value in [bits, strat] {
                    check_scale(
                        &mut input,
                        format,
                        "integer",
                        value,
                        i32::from(exponent),
                        environment,
                        (sample & 63) as u32,
                    );
                    total += 1;
                }
            }
            let mut boundary = 0;
            for bits in anchors(format) {
                for &exponent in &exponents {
                    for (ftz, daz) in [(false, false), (true, true), (true, false), (false, true)] {
                        check_scale(
                            &mut input,
                            format,
                            "integer",
                            bits,
                            i32::from(exponent),
                            Environment { rounding, ftz, daz },
                            0x21,
                        );
                        boundary += 1;
                        total += 1;
                    }
                }
            }
            writeln!(
                report,
                "{name}\t{}\t{rounding:?}\t{seed:016x}\t{COUNT}\t{COUNT}\t{boundary}\texact_fraction",
                if format == Format::Binary64 { 64 } else { 32 }
            )
            .unwrap();
            report.flush().unwrap();
        }
    }
    drop(input);
    let status = model.0.wait().unwrap();
    let text = fs::read_to_string(&log).unwrap();
    assert!(status.success(), "exact private integer model failed: {status}; {}", log.display());
    assert!(text.contains(&format!("SUMMARY count={total} failures=0 ")), "model dropped observations: {text}");
    eprintln!("exact private integer acceptance: {total} tuples; {}", log.display());
}
