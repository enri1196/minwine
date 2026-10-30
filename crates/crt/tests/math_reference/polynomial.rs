use super::*;

#[test]
fn private_polynomial_exact_fraction_acceptance() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
    let folder = root.join("target/m8b/task11/polynomial").join(format!(
        "{}-{}-{profile}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),
        std::process::id()
    ));
    fs::create_dir_all(&folder).unwrap();
    let log = File::create(folder.join("fraction.log")).unwrap();
    let mut model = ComplexModel(
        Command::new("python3")
            .arg(root.join("tools/math/polynomial-model.py"))
            .stdin(Stdio::piped())
            .stdout(Stdio::from(log.try_clone().unwrap()))
            .stderr(Stdio::from(log))
            .spawn()
            .unwrap(),
    );
    let mut input = BufWriter::new(model.0.stdin.take().unwrap());
    let mut report = File::create(folder.join("samples.tsv")).unwrap();
    writeln!(report, "precision\tmode\traw\tstratified\tvalid_extra\tboundary\tfinite\ttotal").unwrap();
    let mut total = 0;
    for f in [Format::Binary64, Format::Binary32] {
        for rounding in MODES {
            let mut check = |bits: u64, coefficients: &[u64], index: usize| {
                let environment = Environment { rounding, daz: index & 1 != 0, ftz: index & 2 != 0 };
                let mut storage =
                    vec![0; math::polynomial::required_words(f, bits, coefficients.len() as i32 - 1).unwrap()];
                let _guard = fp::TestEnvironment::new(
                    mode(rounding),
                    environment.ftz,
                    environment.daz,
                    (index as u32 >> 2) & 63,
                );
                let before = fp::mxcsr();
                let x87 = fp::x87_status();
                let out = math::polynomial::evaluate(
                    f,
                    bits,
                    coefficients.len() as i32 - 1,
                    |i| coefficients[i],
                    environment,
                    storage.as_mut_slice(),
                )
                .unwrap();
                assert_eq!(fp::mxcsr(), before, "polynomial changed MXCSR");
                assert_eq!(fp::x87_status(), x87, "polynomial changed x87");
                write!(
                    input,
                    "{} {} {} {} {} {bits:x}",
                    if f == Format::Binary64 { 64 } else { 32 },
                    mode(rounding),
                    u8::from(environment.ftz),
                    u8::from(environment.daz),
                    coefficients.len() - 1
                )
                .unwrap();
                for c in coefficients {
                    write!(input, " {c:x}").unwrap();
                }
                writeln!(input, " {:x} {:x} {}", out.bits, out.flags, out.error as u8).unwrap();
                total += 1;
                f.magnitude(out.bits) > 0 && f.magnitude(out.bits) < f.infinity()
            };
            let mut finite = 0;
            let mut index = 0;
            let mut raw = Random(if f == Format::Binary64 { SEED64 } else { SEED32 });
            let mut strat = Random(BOUNDARY_SEED);
            for stratified in [false, true] {
                for i in 0..COUNT {
                    let degree = i % 33;
                    let mut values = [0; 34];
                    for (j, value) in values[..degree + 2].iter_mut().enumerate() {
                        let b = if stratified { strat.next() } else { raw.next() };
                        *value = if stratified {
                            let (fields, stride) = if f == Format::Binary64 { (2047, 683) } else { (255, 85) };
                            (((i + j * stride) % fields) as u64) << f.fraction()
                                | (b & f.fraction_mask())
                                | if b >> 63 != 0 { f.sign() } else { 0 }
                        } else if f == Format::Binary32 {
                            b & 0xffff_ffff
                        } else {
                            b
                        };
                    }
                    finite += usize::from(check(values[0], &values[1..degree + 2], index));
                    index += 1;
                }
            }
            let mut extra = 0;
            if finite < COUNT {
                for i in 0..COUNT {
                    let degree = i % 33;
                    let x = (((f.bias() - 1) as u64) << f.fraction()) | (raw.next() & f.fraction_mask());
                    let mut coefficients = [0; 33];
                    for c in &mut coefficients[..degree + 1] {
                        let b = raw.next();
                        *c = (((f.bias() - 16 + (b % 33) as i32) as u64) << f.fraction())
                            | (b & f.fraction_mask())
                            | if b >> 63 != 0 { f.sign() } else { 0 };
                    }
                    finite += usize::from(check(x, &coefficients[..degree + 1], index));
                    index += 1;
                    extra += 1;
                }
            }
            let before = index;
            let one = (f.bias() as u64) << f.fraction();
            for x in anchors(f) {
                for degree in [0, 1, 2, 3, 16, 32] {
                    let mut coefficients = [one; 33];
                    for (i, c) in coefficients[..degree + 1].iter_mut().enumerate() {
                        if i % 2 != 0 {
                            *c |= f.sign();
                        }
                    }
                    finite += usize::from(check(x, &coefficients[..degree + 1], index));
                    index += 1;
                    coefficients[..degree + 1].fill(f.infinity() - 1);
                    finite += usize::from(check(x, &coefficients[..degree + 1], index));
                    index += 1;
                }
            }
            assert!(finite >= COUNT, "polynomial finite budget");
            writeln!(report, "{f:?}\t{rounding:?}\t{COUNT}\t{COUNT}\t{extra}\t{}\t{finite}\t{index}", index - before)
                .unwrap();
            report.flush().unwrap();
        }
    }
    drop(input);
    assert!(model.0.wait().unwrap().success(), "exact Fraction polynomial acceptance; {}", folder.display());
    let text = fs::read_to_string(folder.join("fraction.log")).unwrap();
    let count = text
        .lines()
        .find(|r| r.starts_with("SUMMARY "))
        .unwrap()
        .split_whitespace()
        .find_map(|s| s.strip_prefix("count="))
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert_eq!(count, total, "polynomial reference dropped inputs");
    eprintln!("exact polynomial acceptance: {total} tuples; {}", folder.display());
}
