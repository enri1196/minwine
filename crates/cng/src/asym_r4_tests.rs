//! Host tests of the points native run r4 of `m9_bcrypt_asym_probe` settles
//! (M9 Task 38 slice 3c, D628), each against r4's `case1` lines (read from
//! the filed stdout): PSS verification's salt bound, the ECC key blobs of
//! the curves whose order is a byte longer than the field, and DH private
//! keys on RFC 7919's groups.

use crate::asym::rsa::{self, Scheme};
use crate::asym::{Blob, Family, Hash, Rng, Stage, dh, ecc, ffdhe};
use crate::curves::{self, MODELLED};
use crate::hash::HashAlg;
use crate::status::*;
use std::string::String;
use std::vec::Vec;

const R4: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r4-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

fn r4(key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    R4.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("r4 has no {key}"))
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn st(r: Result<(), u32>) -> String {
    std::format!("{:#x}", r.err().unwrap_or(0))
}

fn fill() -> impl FnMut(&mut [u8]) -> u32 {
    let mut n = 0u8;
    move |d: &mut [u8]| {
        for b in d {
            n = n.wrapping_mul(31).wrapping_add(7);
            *b = n;
        }
        0
    }
}

/// Item 1: every status of r4's `case1-pss-verify-*` lines, recomputed over
/// r4's fixtures: a salt up to the modulus' length that does not match is
/// `STATUS_INVALID_SIGNATURE`, a longer one `STATUS_INVALID_PARAMETER`,
/// before the signature's length is looked at.
#[test]
fn pss_verification_statuses_are_r4s() {
    let mut f = fill();
    let mut rng = Rng::new(&mut f);
    for (tag, fx, h, hlen) in [
        ("rsa1024-sha256", "fixture-rsa1024", HashAlg::Sha256, 32),
        ("rsa1024-sha512", "fixture-rsa1024", HashAlg::Sha512, 64),
        ("rsa2048-sha256", "fixture-rsa2048", HashAlg::Sha256, 32),
        ("rsa512-sha256", "fixture-rsa512", HashAlg::Sha256, 32),
    ] {
        let l = r4(&std::format!("case1-pss-verify-{tag}"));
        let m = rsa::import(rsa::Form::Full, &unhex(field(r4(fx), "blob")), true).unwrap().2;
        let h = Hash::Plain(h);
        let salt: u32 = field(l, "salt").parse().unwrap();
        let input: Vec<u8> = (0..hlen as u8).collect();
        let long: Vec<u8> = (0..=hlen as u8).collect();
        let sig = rsa::sign(&m, Scheme::Pss(h, salt), &input, &mut rng).unwrap();
        let mut sig_long = sig.clone();
        sig_long.push(0);
        let pkcs1 = rsa::sign(&m, Scheme::Pkcs1(Some(h)), &input, &mut rng).unwrap();
        let mut n = 0;
        for w in l.split(' ').skip(2) {
            let Some((k, v)) = w.split_once('=') else { continue };
            let got = if let Some(s) = k.strip_prefix("salt-") {
                st(rsa::verify(&m, Scheme::Pss(h, s.parse().unwrap()), &input, &sig))
            } else if let Some(s) = k.strip_prefix("pkcs1-sig-salt-") {
                st(rsa::verify(&m, Scheme::Pss(h, s.parse().unwrap()), &input, &pkcs1))
            } else {
                match k {
                    "flags0" => st(rsa::verify(&m, Scheme::Pss(h, salt), &input, &sig)),
                    "flags0-salt-1073741824" => st(rsa::verify(&m, Scheme::Pss(h, 1 << 30), &input, &sig)),
                    "sig-long-salt-1073741824" => st(rsa::verify(&m, Scheme::Pss(h, 1 << 30), &input, &sig_long)),
                    "hash-long-salt-1073741824" => st(rsa::verify(&m, Scheme::Pss(h, 1 << 30), &long, &sig)),
                    _ => continue,
                }
            };
            assert_eq!(got, v, "{tag} {k}");
            n += 1;
        }
        assert!(n >= 12, "{tag}: {n} fields");
    }
}

/// Item 2: Windows' key blobs on secP160k1/r1/r2, wtls7, wtls9 and
/// secP224k1 (and the controls) import, give back Windows' bytes on export,
/// and their d gives their point; the same values with each coordinate
/// right-aligned in its slot (minwine's slice 2b blob, which case r1 saw
/// Windows refuse) are not a point on the curve.
#[test]
fn ecc_key_blobs_are_r4s() {
    for name in ["secP160k1", "secP160r1", "secP160r2", "wtls7", "wtls9", "secP224k1", "brainpoolP160r1", "nistP192"] {
        let curve = curves::by_name(name).unwrap();
        let id = MODELLED[curve].id;
        let (k, f) = (ecc::field_len(id), ecc::prime_len(id));
        for (fam, family) in [("ecdsa", Family::Ecdsa), ("ecdh", Family::Ecdh)] {
            let key = std::format!("case1-{fam}-{name}");
            let l = r4(&key);
            assert_eq!(field(l, "public-cbkey"), std::format!("{k}"), "{key}");
            for (tag, blob, form, private) in [
                ("public", Blob::EccPublic, ecc::Form::Public, false),
                ("private", Blob::EccPrivate, ecc::Form::Private, true),
            ] {
                let w = unhex(field(l, tag));
                let (c, stage, m, _) = ecc::import(family, Some(curve), false, blob, &w, true).unwrap();
                assert_eq!((c, stage), (curve, if private { Stage::Private } else { Stage::Public }), "{key} {tag}");
                assert_eq!(ecc::export(family, curve, &m, form).unwrap(), w, "{key} {tag}");
                if k != f {
                    // Each coordinate is followed by a zero byte.
                    assert!(w[8 + f] == 0 && w[8 + k + f] == 0, "{key} {tag}");
                    let mut right = w.clone();
                    for i in 0..2 {
                        let s = 8 + i * k;
                        right[s..s + k].rotate_right(k - f);
                    }
                    assert_eq!(
                        ecc::import(family, Some(curve), false, blob, &right, true).err(),
                        Some(INVALID_PARAMETER),
                        "{key} {tag} right-aligned"
                    );
                }
            }
        }
    }
}

fn ffdhe_q(p: &[u8]) -> Vec<u8> {
    let mut q = std::vec![0u8; p.len()];
    let mut carry = 0u8;
    for (i, &b) in p.iter().enumerate() {
        q[i] = (b >> 1) | carry;
        carry = (b & 1) << 7;
    }
    q
}

fn bits_of(b: &[u8]) -> usize {
    b.iter().position(|&v| v != 0).map_or(0, |i| (b.len() - i) * 8 - b[i].leading_zeros() as usize)
}

/// Item 3: on RFC 7919's groups x is drawn below 2^256 (ffdhe2048,
/// ffdhe3072) or 2^384 (ffdhe4096), as r4's `xbits-*`; the private blob's
/// import takes any x below q with y = g^x, refuses x ≥ q with
/// `STATUS_INVALID_PARAMETER` and a y that is not g^x with
/// `STATUS_UNSUCCESSFUL`, and without validation takes them all (r4
/// `case1-dh-default bits=2048`).
#[test]
fn dh_named_group_private_keys_are_r4s() {
    for (bits, n) in [(2048u32, 256usize), (3072, 256), (4096, 384)] {
        let mut f = fill();
        let mut rng = Rng::new(&mut f);
        for _ in 0..8 {
            let m = dh::generate(bits, None, &mut rng).unwrap();
            let cb = bits as usize / 8;
            let x = &m[8 + 3 * cb..];
            assert!(bits_of(x) <= n && bits_of(x) > n - 16, "{bits}: {} bits", bits_of(x));
        }
    }
    // r4's widths are within those bounds.
    for line in R4.lines().filter(|l| l.starts_with("observe case1-dh-default ")) {
        let bits: usize = field(line, "bits").parse().unwrap();
        let n = if bits == 4096 { 384 } else { 256 };
        for w in line.split(' ').filter_map(|w| w.strip_prefix("xbits-")) {
            let v: usize = w.split_once('=').unwrap().1.parse().unwrap();
            assert!(v <= n, "{bits}: {v}");
        }
    }
    // Imports at 2048 bits: Windows' key, then x replaced.
    let l = R4.lines().find(|l| l.starts_with("observe case1-dh-default bits=2048 ")).unwrap();
    let cb = 256;
    let p = &ffdhe::FFDHE2048[..];
    let q = ffdhe_q(p);
    let mut g = std::vec![0u8; cb];
    g[cb - 1] = 2;
    let x0 = unhex(field(l, "x-0"));
    let pm = crate::asym::fips186::modulus(p).unwrap();
    let blob = |x: &[u8], y: &[u8]| {
        let mut b = Vec::new();
        b.extend_from_slice(&dh::DHPV.to_le_bytes());
        b.extend_from_slice(&(cb as u32).to_le_bytes());
        b.extend_from_slice(p);
        b.extend_from_slice(&g);
        b.extend_from_slice(y);
        b.extend_from_slice(x);
        b
    };
    let y_of = |x: &[u8]| crate::asym::fips186::be(&crate::asym::fips186::pow_mod(&g, x, &pm), cb);
    let y0 = y_of(&x0);
    let pow2 = |e: usize, ones: bool| {
        let mut b = std::vec![0u8; cb];
        if ones {
            for i in 0..e {
                b[cb - 1 - i / 8] |= 1 << (i % 8);
            }
        } else {
            b[cb - 1 - e / 8] = 1 << (e % 8);
        }
        b
    };
    // v + d, big-endian (|d| small).
    let add = |v: &[u8], d: i32| {
        let mut b = v.to_vec();
        for _ in 0..d.unsigned_abs() {
            for i in (0..cb).rev() {
                let (r, over) = if d < 0 { b[i].overflowing_sub(1) } else { b[i].overflowing_add(1) };
                b[i] = r;
                if !over {
                    break;
                }
            }
        }
        b
    };
    let mut changed = x0.clone();
    changed[cb - 1] ^= 1;
    let mut one = std::vec![0u8; cb];
    one[cb - 1] = 1;
    let mut two = one.clone();
    two[cb - 1] = 2;
    let xs: Vec<(&str, Vec<u8>)> = std::vec![
        ("own", x0.clone()),
        ("x-changed", changed),
        ("x1", one),
        ("x2", two),
        ("x-2e224m1", pow2(224, true)),
        ("x-2e225m1", pow2(225, true)),
        ("x-2e226m1", pow2(226, true)),
        ("x-2e255", pow2(255, false)),
        ("x-2e256m1", pow2(256, true)),
        ("x-2e320", pow2(320, false)),
        ("x-2e1023", pow2(1023, false)),
        ("x-2e2046", pow2(2046, false)),
        ("x-q-minus-1", add(&q, -1)),
        ("x-q", q.clone()),
        ("x-q-plus-1", add(&q, 1)),
        ("x-p-minus-2", add(p, -2)),
        ("x-p-minus-1", add(p, -1)),
    ];
    let code = |r: Result<(u32, Stage, Vec<u8>), u32>| std::format!("{:#x}", r.err().unwrap_or(0));
    for (t, x) in xs {
        assert_eq!(code(dh::import(true, &blob(&x, &y0), true)), field(l, t), "{t}");
        assert_eq!(code(dh::import(true, &blob(&x, &y0), false)), field(l, &std::format!("{t}-nv")), "{t}-nv");
        assert_eq!(code(dh::import(true, &blob(&x, &y_of(&x)), true)), field(l, &std::format!("{t}-pair")), "{t}-pair");
    }
}
