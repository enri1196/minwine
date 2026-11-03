use super::*;

#[test]
fn independent_bessel_bases() {
    run_references(&[Function::J0, Function::J1, Function::Y0, Function::Y1], "bessel-base");
}

#[test]
#[ignore = "D163 full certified order run takes hours; evidence recorded per run, not part of the routine gate"]
fn independent_bessel_orders() {
    run_references(&[Function::Jn, Function::Yn], "bessel-order");
}

#[test]
fn bessel_base_exposure_fingerprints() {
    use std::fmt::Write as _;
    fn mix(hash: &mut u64, value: u64) {
        *hash = (*hash ^ value).wrapping_mul(0x100000001b3);
    }
    let functions = [Function::J0, Function::J1, Function::Y0, Function::Y1];
    let mut header = String::from(
        "// D147 host-core ABI fingerprints, not accuracy goldens.\n// Regenerate: MINWINE_MATH_GENERATE_BESSEL_REPLAY=1 cargo test -p crt --features math-reference --test math_reference bessel_base_exposure_fingerprints --release -- --exact\nstatic const struct { uint64_t hash; unsigned count; } bessel_replay[] = {\n",
    );
    let mut inputs = Vec::new();
    let mut random = Random(SEED64);
    for _ in 0..COUNT {
        inputs.push(random.next());
    }
    for line in include_str!("../../../../tools/math/bessel-boundaries.txt").lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields[0] != "64" {
            continue;
        }
        let anchor = u64::from_str_radix(fields[1], 16).unwrap();
        let radius: i64 = fields[2].parse().unwrap();
        for delta in -radius..=radius {
            if let Some(bits) = (anchor & 0x7fff_ffff_ffff_ffff).checked_add_signed(delta)
                && bits < 0x7ff0_0000_0000_0000
            {
                inputs.push(bits | (anchor & 0x8000_0000_0000_0000));
            }
        }
    }
    for function in functions {
        for rounding in MODES {
            for control in 0..4 {
                let environment = Environment { rounding, ftz: control & 1 != 0, daz: control & 2 != 0 };
                let mut hash = 0xcbf2_9ce4_8422_2325;
                for (index, &bits) in inputs.iter().enumerate() {
                    let out = math::evaluate(Format::Binary64, function, [bits, 0, 0], 0, environment, &Sse2);
                    mix(&mut hash, out.bits);
                    mix(&mut hash, u64::from((out.flags | if index & 1 != 0 { 4 } else { 0 }) & 0x3d));
                    let errno = match out.error {
                        math::Error::None => 71,
                        math::Error::Domain => 33,
                        _ => 34,
                    };
                    mix(&mut hash, errno);
                }
                writeln!(
                    header,
                    "    {{UINT64_C(0x{hash:016x}), {}}}, // {} {rounding:?} FTZ={} DAZ={}",
                    inputs.len(),
                    function.name(),
                    environment.ftz,
                    environment.daz
                )
                .unwrap();
            }
        }
    }
    header.push_str("};\n");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/guest-progs/math_bessel_replay.h");
    if std::env::var_os("MINWINE_MATH_GENERATE_BESSEL_REPLAY").is_some() {
        fs::write(path, header).unwrap();
    } else {
        assert_eq!(fs::read_to_string(path).unwrap(), header, "regenerate Bessel ABI fingerprints");
    }
}
