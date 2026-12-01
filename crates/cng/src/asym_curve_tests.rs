//! Host tests of Task 38 slice 2b's curves: the 23 short-Weierstrass names
//! of `ECCCurveNameList` that `asym::ecc::weier` builds over `primefield`
//! and `primeorder`. Their parameter blobs against native runs r1 and r2
//! byte for byte, the length rules (`cbKey`, `cbFieldLength`,
//! `cbSubgroupOrder`, `KeyLength`) against every modelled curve's blob, the
//! crates' arithmetic (1·G is G, (n-1)·G is -G, n is no key), ECDSA and
//! ECDH round trips, FIPS 186-5's leftmost-bits rule for hashes longer than
//! an order whose bit length is not a multiple of 8, blob round trips, and
//! primefield's own field-constant tests on every field and scalar field.

use crate::asym::{self, Blob, Family, INVALID_SIGNATURE, Rng, Stage, ecc};
use crate::curves::{self, Id, MODELLED};
use crate::prop::Prop;
use crate::status::*;
use elliptic_curve::bigint::U512;
use std::string::String;
use std::vec::Vec;

const R1: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r1-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);
const R2: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r2-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

/// Slice 2b's names (wtls7 shares secP160r2's curve, as Windows does).
const NEW: [&str; 23] = [
    "secP160k1",
    "secP160r1",
    "secP160r2",
    "wtls7",
    "wtls9",
    "secP192k1",
    "secP224k1",
    "brainpoolP160r1",
    "brainpoolP160t1",
    "brainpoolP192r1",
    "brainpoolP192t1",
    "brainpoolP224r1",
    "brainpoolP224t1",
    "brainpoolP320r1",
    "brainpoolP320t1",
    "brainpoolP512r1",
    "brainpoolP512t1",
    "x962P192v2",
    "x962P192v3",
    "x962P239v1",
    "x962P239v2",
    "x962P239v3",
    "ec192wapi",
];

fn line(run: &'static str, key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    run.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("no {key}"))
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

fn test_fill() -> impl FnMut(&mut [u8]) -> u32 {
    use digest::Digest;
    let mut ctr = 0u64;
    move |dst: &mut [u8]| {
        for chunk in dst.chunks_mut(32) {
            let h = sha2::Sha256::digest(ctr.to_le_bytes());
            ctr += 1;
            chunk.copy_from_slice(&h[..chunk.len()]);
        }
        0
    }
}

fn index(name: &str) -> usize {
    curves::by_name(name).unwrap_or_else(|| panic!("{name} is not modelled"))
}

/// The curves of [`NEW`], once each.
fn new_ids() -> Vec<Id> {
    let mut ids: Vec<Id> = NEW.iter().map(|n| MODELLED[index(n)].id).collect();
    ids.dedup();
    assert_eq!(ids.len(), 22);
    ids
}

fn word(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()) as usize
}

/// p, Gx, Gy and n of a curve's parameter blob.
struct Params {
    p: Vec<u8>,
    gx: Vec<u8>,
    gy: Vec<u8>,
    n: Vec<u8>,
}

fn params(id: Id) -> Params {
    let c = MODELLED.iter().find(|c| c.id == id).unwrap();
    let b = c.params.unwrap();
    let (f, o) = (word(b, 3), word(b, 4));
    let at = |i: usize| 28 + i * f;
    Params {
        p: b[at(0)..at(1)].to_vec(),
        gx: b[at(3)..at(4)].to_vec(),
        gy: b[at(4)..at(5)].to_vec(),
        n: b[at(5)..at(5) + o].to_vec(),
    }
}

fn bit_len(b: &[u8]) -> u32 {
    let i = b.iter().position(|&x| x != 0).unwrap();
    8 * (b.len() - i) as u32 - b[i].leading_zeros()
}

fn pad(b: &[u8], width: usize) -> Vec<u8> {
    let mut v = std::vec![0u8; width - b.len()];
    v.extend_from_slice(b);
    v
}

fn big(b: &[u8]) -> U512 {
    U512::from_be_slice(&pad(b, 64))
}

/// `a - b` at `width` bytes.
fn sub(a: &[u8], b: &[u8], width: usize) -> Vec<u8> {
    big(a).wrapping_sub(&big(b)).to_be_bytes()[64 - width..].to_vec()
}

// ------------------------------------------------------------ parameters

#[test]
fn slice_2b_names_are_modelled_with_windows_parameters() {
    for name in NEW {
        let c = MODELLED[index(name)];
        let p = c.params.unwrap();
        for run in [R1, R2] {
            let l = line(run, &std::format!("eccblob-curve-params-{name}"));
            let want = field(l, "ECCParameters");
            let (len, bytes) = want.strip_prefix("len:").unwrap().split_once(':').unwrap();
            assert_eq!((p.len(), hex(p).as_str()), (len.parse().unwrap(), bytes), "{name}");
            let kl = unhex(field(l, "KeyLengths").rsplit(':').next().unwrap());
            assert_eq!(kl, [c.bits.to_le_bytes(), c.bits.to_le_bytes(), [0; 4]].concat(), "{name}");
            for fam in ["ecdh", "ecdsa"] {
                assert_eq!(field(l, &std::format!("{fam}-set")), "0x0", "{name}");
                assert_eq!(field(l, &std::format!("{fam}-fin")), "0x0", "{name}");
                assert_eq!(field(l, &std::format!("{fam}-cbkey")), std::format!("{}", ecc::field_len(c.id)), "{name}");
            }
            // The generic magics: no named magic fixes these curves.
            assert_eq!(field(l, "ecdh-magic"), std::format!("{:#x}", ecc::magic(Family::Ecdh, c.id, false)));
            assert_eq!(field(l, "ecdsa-magic"), std::format!("{:#x}", ecc::magic(Family::Ecdsa, c.id, false)));
        }
        assert!(!c.agreement_only, "{name}");
    }
    // Windows' wtls7 is secP160r2's curve (WTLS's own curve 7 is secp160r1).
    assert_eq!(MODELLED[index("wtls7")].params, MODELLED[index("secP160r2")].params);
    assert_eq!(MODELLED[index("wtls7")].id, Id::SecP160r2);
}

#[test]
fn every_modelled_curve_s_lengths_are_its_blob_s() {
    for c in MODELLED {
        let b = c.params.unwrap();
        let (f, o) = (word(b, 3), word(b, 4));
        let p = params(c.id);
        assert_eq!(ecc::prime_len(c.id), f, "{}", c.name);
        assert_eq!(ecc::order_len(c.id), o, "{}", c.name);
        assert_eq!(ecc::field_len(c.id), f.max(o), "{} cbKey", c.name);
        assert_eq!(ecc::field_bits(c.id), bit_len(&p.p), "{}", c.name);
        assert_eq!(ecc::key_bits(c.id), bit_len(&p.n), "{}", c.name);
        // The crates serialize a scalar and a coordinate at one width, which
        // `ecc::leftmost` and the signature length take for the order's.
        if c.id != Id::X25519 {
            assert_eq!(ecc::order_len(c.id), ecc::field_len(c.id), "{}", c.name);
        }
    }
    // The five curves whose order is a byte longer than the field.
    for (name, f, o) in [("secP160k1", 20, 21), ("wtls9", 20, 21), ("secP224k1", 28, 29)] {
        let id = MODELLED[index(name)].id;
        assert_eq!((ecc::prime_len(id), ecc::order_len(id), ecc::field_len(id)), (f, o, o), "{name}");
    }
    assert_eq!(ecc::key_bits(Id::SecP160k1), 161);
    assert_eq!(ecc::key_bits(Id::X962P239v1), 239);
}

// ------------------------------------------------------------ arithmetic

#[test]
fn generator_and_order_of_each_crate_curve() {
    for id in new_ids() {
        let k = ecc::field_len(id);
        let pp = params(id);
        let d = |v: &[u8]| pad(v, k);
        let point = |x: &[u8], y: &[u8]| [pad(x, k), pad(y, k)].concat();
        // 1·G = G.
        assert_eq!(ecc::public_of(id, &d(&[1])).unwrap(), point(&pp.gx, &pp.gy), "{id:?}");
        assert!(ecc::point_ok(id, &point(&pp.gx, &pp.gy)), "{id:?}");
        // (n-1)·G = -G = (Gx, p - Gy).
        let n1 = sub(&pp.n, &[1], k);
        let neg_gy = sub(&pp.p, &pp.gy, pp.p.len());
        assert_eq!(ecc::public_of(id, &n1).unwrap(), point(&pp.gx, &neg_gy), "{id:?}");
        // n is no key (n·G is the identity), nor is 0 or n + 1.
        assert_eq!(ecc::public_of(id, &d(&pp.n)), None, "{id:?}");
        assert_eq!(ecc::public_of(id, &d(&[0])), None, "{id:?}");
        let over = big(&pp.n).wrapping_add(&U512::ONE).to_be_bytes()[64 - k..].to_vec();
        assert_eq!(ecc::public_of(id, &over), None, "{id:?}");
        // A point off the curve, and a coordinate at p, are refused.
        let mut off = point(&pp.gx, &pp.gy);
        off[2 * k - 1] ^= 1;
        assert!(!ecc::point_ok(id, &off), "{id:?}");
        assert!(!ecc::point_ok(id, &point(&pp.p, &pp.gy)), "{id:?}");
    }
}

#[test]
fn ecdsa_round_trips_on_each_crate_curve() {
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    for id in new_ids() {
        let k = ecc::field_len(id);
        let m = ecc::generate(id, &mut rng).unwrap();
        assert_eq!(m.len(), 3 * k);
        assert_eq!(ecc::public_of(id, &m[2 * k..]).unwrap(), m[..2 * k], "{id:?}");
        for n in [1usize, 20, 28, 30, 32, 48, 64, 100] {
            let h: Vec<u8> = (0..n).map(|i| (i * 7 + 3) as u8).collect();
            let sig = ecc::sign(id, &m[2 * k..], &h, &mut rng).unwrap();
            assert_eq!(sig.len(), 2 * ecc::order_len(id), "{id:?}");
            assert_eq!(ecc::verify(id, &m[..2 * k], &h, &sig), Ok(()), "{id:?} {n}");
            let again = ecc::sign(id, &m[2 * k..], &h, &mut rng).unwrap();
            assert_ne!(sig, again, "{id:?}: hedged signatures differ");
            let mut bad = sig.clone();
            bad[sig.len() - 1] ^= 1;
            assert_eq!(ecc::verify(id, &m[..2 * k], &h, &bad), Err(INVALID_SIGNATURE), "{id:?}");
            let mut other = h.clone();
            other[0] ^= 0x80;
            assert_eq!(ecc::verify(id, &m[..2 * k], &other, &sig), Err(INVALID_SIGNATURE), "{id:?}");
            assert_eq!(ecc::verify(id, &m[..2 * k], &h, &sig[1..]), Err(INVALID_PARAMETER), "{id:?}");
        }
    }
}

/// FIPS 186-5 §6.4.1: a hash longer than the order keeps its leftmost
/// bits. A 32-byte H whose leftmost `n_bits` bits are h signs and verifies
/// as h itself does.
#[test]
fn a_long_hash_keeps_its_leftmost_bits() {
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    for id in [Id::SecP160k1, Id::SecP160r1, Id::SecP160r2, Id::Wtls9, Id::SecP224k1, Id::X962P239v1] {
        let n_bits = ecc::key_bits(id) as usize;
        assert_ne!(n_bits % 8, 0);
        let k = ecc::field_len(id);
        let m = ecc::generate(id, &mut rng).unwrap();
        // h: as many whole bytes as fit in n_bits, used as they are.
        let h: Vec<u8> = (0..n_bits / 8).map(|i| (0xa5 ^ (i * 13)) as u8).collect();
        // H = h << (256 - n_bits), 32 bytes.
        let wide = big(&h).shl_vartime((256 - n_bits) as u32).to_be_bytes();
        let hh = wide[32..].to_vec();
        assert_eq!(big(&hh).shr_vartime((256 - n_bits) as u32), big(&h));
        let s = ecc::sign(id, &m[2 * k..], &hh, &mut rng).unwrap();
        assert_eq!(ecc::verify(id, &m[..2 * k], &h, &s), Ok(()), "{id:?}");
        let s = ecc::sign(id, &m[2 * k..], &h, &mut rng).unwrap();
        assert_eq!(ecc::verify(id, &m[..2 * k], &hh, &s), Ok(()), "{id:?}");
    }
}

#[test]
fn ecdh_agrees_on_each_crate_curve_at_the_field_s_width() {
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    for id in new_ids() {
        let k = ecc::field_len(id);
        let l = ecc::prime_len(id);
        let a = ecc::generate(id, &mut rng).unwrap();
        let b = ecc::generate(id, &mut rng).unwrap();
        let z = ecc::agree(id, &a[2 * k..], &b[..2 * k]).unwrap();
        assert_eq!(z.len(), l, "{id:?}");
        assert_eq!(z, ecc::agree(id, &b[2 * k..], &a[..2 * k]).unwrap(), "{id:?}");
        // Agreeing with G gives the x-coordinate of d·G.
        let pp = params(id);
        let g = [pad(&pp.gx, k), pad(&pp.gy, k)].concat();
        assert_eq!(ecc::agree(id, &a[2 * k..], &g).unwrap(), a[k - l..k], "{id:?}");
        // A peer off the curve is refused.
        let mut off = b[..2 * k].to_vec();
        off[2 * k - 1] ^= 1;
        assert_eq!(ecc::agree(id, &a[2 * k..], &off), Err(INVALID_PARAMETER), "{id:?}");
    }
}

// ------------------------------------------------------------ blobs and keys

#[test]
fn blobs_round_trip_on_each_new_name() {
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    for name in NEW {
        let curve = index(name);
        let id = MODELLED[curve].id;
        let (k, l, o) = (ecc::field_len(id), ecc::prime_len(id), ecc::order_len(id));
        let plen = MODELLED[curve].params.unwrap().len();
        for family in [Family::Ecdh, Family::Ecdsa] {
            let m = ecc::generate(id, &mut rng).unwrap();
            for (blob, form, len, private) in [
                (Blob::EccPublic, ecc::Form::Public, 8 + 2 * k, false),
                (Blob::EccPrivate, ecc::Form::Private, 8 + 3 * k, true),
                (Blob::EccFullPublic, ecc::Form::FullPublic, 4 + plen + 2 * l, false),
                (Blob::EccFullPrivate, ecc::Form::FullPrivate, 4 + plen + 2 * l + o, true),
            ] {
                let out = ecc::export(family, curve, &m, form).unwrap();
                assert_eq!(out.len(), len, "{name} {blob:?}");
                assert_eq!(word(&out, 0) as u32, ecc::magic(family, id, private), "{name} {blob:?}");
                // Into a generic handle with the curve set, and (full blobs)
                // into one without a curve.
                let (c, stage, back, _) = ecc::import(family, Some(curve), false, blob, &out, true).unwrap();
                assert_eq!(c, curve);
                assert_eq!(stage, if private { Stage::Private } else { Stage::Public });
                assert_eq!(back, m[..if private { 3 * k } else { 2 * k }], "{name} {blob:?}");
                if matches!(blob, Blob::EccFullPublic | Blob::EccFullPrivate) {
                    let (c, _, back2, _) = ecc::import(family, None, false, blob, &out, true).unwrap();
                    assert_eq!(MODELLED[c].id, id, "{name}");
                    assert_eq!(back2, back);
                    // One byte short is refused.
                    assert_eq!(
                        ecc::import(family, Some(curve), false, blob, &out[..out.len() - 1], true).err(),
                        Some(INVALID_PARAMETER),
                        "{name} {blob:?}"
                    );
                }
            }
            // A public blob with a point off the curve (Y's last byte: the
            // field's width from the start of its cbKey slot, D628 item 2).
            let mut out = ecc::export(family, curve, &m, ecc::Form::Public).unwrap();
            let last = 8 + k + l - 1;
            out[last] ^= 1;
            assert_eq!(
                ecc::import(family, Some(curve), false, Blob::EccPublic, &out, true).err(),
                Some(INVALID_PARAMETER)
            );
            // A cbKey of the field's length (where it is shorter) is refused.
            if l != k {
                let mut short = ecc::export(family, curve, &m, ecc::Form::Public).unwrap();
                short[4..8].copy_from_slice(&(l as u32).to_le_bytes());
                assert_eq!(
                    ecc::import(family, Some(curve), false, Blob::EccPublic, &short, true).err(),
                    Some(INVALID_PARAMETER),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn keys_on_new_curves_generate_export_import_and_answer_lengths() {
    use crate::prop::Answer;
    use crate::state::State;
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    for name in NEW {
        let curve = index(name);
        let id = MODELLED[curve].id;
        for alg in ["ECDH", "ECDSA"] {
            let mut s = State::open(crate::tables::alg_index(alg).unwrap(), 0);
            s.curve = curves::encode(curve, 0);
            let key = asym::generate(&s, 0, 0).unwrap();
            let m = asym::finalize(&key, &mut rng).unwrap();
            let key = asym::Key { stage: Stage::Private, ..key };
            let dword = |p: Prop| match asym::property(&key, p, 0) {
                Ok(Answer::Dword(v)) => v,
                other => panic!("{name} {alg} {p:?}: {other:?}"),
            };
            assert_eq!(dword(Prop::KeyLength), ecc::key_bits(id), "{name}");
            if alg == "ECDSA" {
                assert_eq!(dword(Prop::SignatureLength), 2 * ecc::order_len(id) as u32, "{name}");
            }
            let blob = asym::export(&key, &m, Blob::EccPrivate).unwrap();
            let (k2, m2) = asym::import(&s, Blob::EccPrivate, &blob, 0).unwrap();
            assert_eq!(m2, m, "{name} {alg}");
            assert_eq!(k2.curve, Some(curve));
            let full = asym::export(&key, &m, Blob::EccFullPublic).unwrap();
            let bare = State::open(crate::tables::alg_index(alg).unwrap(), 0);
            let (k3, m3) = asym::import(&bare, Blob::EccFullPublic, &full, 0).unwrap();
            assert_eq!(m3, m[..2 * ecc::field_len(id)], "{name} {alg}");
            assert_eq!(k3.curve.map(|c| MODELLED[c].id), Some(id));
        }
    }
}

// ------------------------------------------------------------ the fields

/// primefield's own tests of a field type's `PrimeField` constants (the
/// generator a quadratic non-residue, the 2^s-th root of unity, 1/2),
/// identities, inversion and square roots, on each curve's base and scalar
/// fields.
macro_rules! field_tests {
    ($($m:ident: $Uint:ident),* $(,)?) => {
        $(
            mod $m {
                mod field {
                    use crate::asym::ecc::weier::$m::FieldElement;
                    use elliptic_curve::bigint::$Uint;
                    primefield::test_primefield!(FieldElement, $Uint);
                }
                mod scalar {
                    use crate::asym::ecc::weier::$m::Scalar;
                    use elliptic_curve::bigint::$Uint;
                    primefield::test_primefield!(Scalar, $Uint);
                }
            }
        )*
    };
}

field_tests! {
    sec_p160k1: U192,
    sec_p160r1: U192,
    sec_p160r2: U192,
    wtls9: U192,
    sec_p192k1: U192,
    sec_p224k1: U256,
    bp160r1: U192,
    bp160t1: U192,
    bp192r1: U192,
    bp192t1: U192,
    bp224r1: U256,
    bp224t1: U256,
    bp320r1: U384,
    bp320t1: U384,
    bp512r1: U512,
    bp512t1: U512,
    x962_p192v2: U192,
    x962_p192v3: U192,
    x962_p239v1: U256,
    x962_p239v2: U256,
    x962_p239v3: U256,
    ec192wapi: U192,
}
