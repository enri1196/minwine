use super::*;

#[derive(Clone, Copy)]
struct Exposure {
    name: &'static str,
    format: Format,
    logarithm: bool,
}

fn reversed(rounding: Rounding) -> Rounding {
    match rounding {
        Rounding::Down => Rounding::Up,
        Rounding::Up => Rounding::Down,
        other => other,
    }
}

fn evaluate_private(exposure: Exposure, bits: u64, selector: u32, environment: Environment) -> Outcome {
    if exposure.logarithm {
        math::private_transcendental::logarithm(exposure.format, bits, selector as i32, environment)
    } else {
        math::private_transcendental::sine(exposure.format, bits, selector, environment)
    }
}

fn check_private(exposure: Exposure, bits: u64, selector: u32, rounding: Rounding, record: &mut Record) {
    let f = exposure.format;
    let environment = Environment { rounding, ..Environment::NEAREST };
    let got = {
        let _guard = fp::TestEnvironment::new(mode(rounding), false, false, 0);
        let before = fp::mxcsr();
        let x87 = fp::x87_status();
        let outcome = evaluate_private(exposure, bits, selector, environment);
        assert_eq!(fp::mxcsr(), before, "{} changed hardware environment", exposure.name);
        assert_eq!(fp::x87_status(), x87, "{} changed x87", exposure.name);
        outcome
    };
    {
        let _guard = fp::TestEnvironment::new(mode(rounding), false, false, 0x21);
        let before = fp::mxcsr();
        assert_eq!(evaluate_private(exposure, bits, selector, environment), got, "old flags changed private outcome");
        assert_eq!(fp::mxcsr(), before, "private core lost old flags");
    }
    // The independent reference evaluates the selected mathematical function
    // directly. Negative phases reverse directed rounding BEFORE negation.
    let negative = !exposure.logarithm && selector & 2 != 0;
    let function = if exposure.logarithm {
        if selector == 0 { Function::Log } else { Function::Log10 }
    } else if selector & 1 == 0 {
        Function::Sin
    } else {
        Function::Cos
    };
    let reference_rounding = if negative { reversed(rounding) } else { rounding };
    let mut normalized = got;
    if negative && !f.is_nan(normalized.bits) {
        normalized.bits ^= f.sign();
    }
    CERTIFIED_CAPTURE.with_borrow_mut(|capture| {
        let capture = capture.as_mut().expect("mandatory MPFR capture");
        writeln!(
            capture.input.as_mut().unwrap(),
            "{} {} {} {:x} 0 {:x} {:x} {}",
            function.name(),
            if f == Format::Binary64 { 64 } else { 32 },
            mode(reference_rounding),
            bits,
            normalized.bits,
            normalized.flags,
            normalized.error as u8,
        )
        .unwrap();
        capture.tuples += 1;
    });
    let native = {
        let _guard = fp::TestEnvironment::new(mode(reference_rounding), false, false, 0);
        reference::reference_call(function.name(), f == Format::Binary32, [bits, 0, 0], 0)
    };
    match compare(f, normalized.bits, native.bits) {
        Ok(Some(distance)) => {
            record.finite += 1;
            if distance > record.worst {
                record.worst = distance;
                record.witness = Some(([bits, u64::from(selector), 0], mode(rounding) as i32, got, native));
            }
            record.bound_failures += usize::from(distance > 1);
        }
        Ok(None) => record.special += 1,
        Err(_) => record.special_failures += 1,
    }
    record.calls += 1;
}

fn private_boundaries(format: Format) -> Vec<u64> {
    let mut values = anchors(format);
    for contents in [
        include_str!("../../../../tools/math/logarithm-boundaries.txt"),
        include_str!("../../../../tools/math/elementary-boundaries.txt"),
    ] {
        for line in contents.lines().filter(|line| !line.starts_with('#') && !line.is_empty()) {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields[0] != if format == Format::Binary64 { "64" } else { "32" } {
                continue;
            }
            let anchor = u64::from_str_radix(fields[1], 16).unwrap();
            let radius: i64 = fields[2].parse().unwrap();
            for delta in -radius..=radius {
                if let Some(value) = format.magnitude(anchor).checked_add_signed(delta)
                    && (radius == 0 || value < format.infinity())
                {
                    values.push(value | (anchor & format.sign()));
                }
            }
        }
    }
    if format == Format::Binary64 {
        for line in
            include_str!("../../../../tools/math/reduction-vectors.txt").lines().filter(|line| !line.starts_with('#'))
        {
            let bits = u64::from_str_radix(line.split_whitespace().next().unwrap(), 16).unwrap();
            for delta in -16..=16 {
                if let Some(value) = format.magnitude(bits).checked_add_signed(delta)
                    && value < format.infinity()
                {
                    values.push(value | (bits & format.sign()));
                }
            }
        }
    }
    values.sort_unstable();
    values.dedup();
    values
}

#[test]
fn private_log_and_quadrant_mathematical_acceptance() {
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    start_certified_capture("private-transcendental", profile);
    let folder = std::env::var_os("MINWINE_MATH_PRIVATE_DIR").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/m8b/task11/private-numeric/{}-{}-{profile}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
            std::process::id()
        ))
    });
    fs::create_dir_all(&folder).unwrap();
    let mut report = File::create(folder.join("glibc-diagnostics.tsv")).unwrap();
    writeln!(
        report,
        "# D153 <=1 ULP MPFR acceptance; glibc diagnostics retained separately\n# glibc {}",
        reference::version()
    )
    .unwrap();
    command(&mut report, "rustc", &["-Vv"]);
    command(&mut report, "cc", &["--version"]);
    for (symbol, library, address) in reference::reference_symbols() {
        writeln!(report, "# reference {symbol} {library} {address:x}").unwrap();
    }
    writeln!(report,"export\tprecision\tmode\tseed\traw\tstratified\tdomain_valid\tboundary\tglibc_bound_disagreements\tglibc_class_disagreements\tglibc_worst_ulp\tglibc_witness").unwrap();
    for exposure in [
        Exposure { name: "_dlog", format: Format::Binary64, logarithm: true },
        Exposure { name: "_ldlog", format: Format::Binary64, logarithm: true },
        Exposure { name: "_fdlog", format: Format::Binary32, logarithm: true },
        Exposure { name: "_dsin", format: Format::Binary64, logarithm: false },
        Exposure { name: "_ldsin", format: Format::Binary64, logarithm: false },
        Exposure { name: "_fdsin", format: Format::Binary32, logarithm: false },
    ] {
        let f = exposure.format;
        let seed = if f == Format::Binary64 { SEED64 } else { SEED32 };
        let boundaries = private_boundaries(f);
        for rounding in MODES {
            let mut record = Record::default();
            let mut raw = Random(seed);
            let mut stratified = Random(BOUNDARY_SEED);
            let selectors = if exposure.logarithm {
                &[0, 1, u32::MAX, 0x8000_0000][..]
            } else {
                &[0, 1, 2, 3, u32::MAX, 0x8000_0002][..]
            };
            for i in 0..COUNT {
                let selector = selectors[i % selectors.len()];
                let raw_bits = raw.next() & ((f.sign() - 1) | f.sign());
                let random = stratified.next();
                let bits = (random & (f.sign() | f.fraction_mask()))
                    | (((i as u64) % ((2 * f.bias() + 2) as u64)) << f.fraction());
                check_private(exposure, raw_bits, selector, rounding, &mut record);
                check_private(exposure, bits, selector, rounding, &mut record);
                if exposure.logarithm {
                    check_private(
                        exposure,
                        (f.magnitude(raw_bits) % (f.infinity() - 1)) + 1,
                        selector,
                        rounding,
                        &mut record,
                    );
                }
            }
            let before = record.calls;
            for &bits in &boundaries {
                for &selector in selectors {
                    check_private(exposure, bits, selector, rounding, &mut record);
                }
            }
            writeln!(
                report,
                "{}\t{}\t{rounding:?}\t{seed:016x}\t{COUNT}\t{COUNT}\t{}\t{}\t{}\t{}\t{}\t{:?}",
                exposure.name,
                if f == Format::Binary64 { 64 } else { 32 },
                if exposure.logarithm { COUNT } else { 0 },
                record.calls - before,
                record.bound_failures,
                record.special_failures,
                record.worst,
                record.witness
            )
            .unwrap();
            report.flush().unwrap();
        }
    }
    assert!(finish_certified_capture());
}
