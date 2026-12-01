//! Host tests of asymmetric keys (M9 Task 38, D621 item 4, D624): native
//! run r1's fixtures imported and re-exported byte for byte, Windows'
//! deterministic outputs reproduced (PKCS#1 v1.5 signatures, PSS with an
//! empty salt, raw RSA, agreement values, every `BCryptDeriveKey` output),
//! its randomized outputs verified or decrypted (PSS, ECDSA, PKCS#1 and OAEP
//! ciphertexts), its statuses for malformed blobs, and the published
//! vectors of `asym_vectors.rs` (generated from the fetched files).

use crate::asym::rsa::{self, Crypt, Scheme};
use crate::asym::secret::{self, Kdf};
use crate::asym::{self, Blob, Family, Hash, Rng, Stage, ecc};
use crate::asym_vectors as v;
use crate::curves::{Id, MODELLED};
use crate::hash::HashAlg;
use crate::kdf::Param;
use crate::status::*;
use crate::tables;
use std::string::String;
use std::vec::Vec;

const R1: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r1-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

/// r1's line `observe <key> ...` (the first one).
fn r1(key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    R1.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("r1 has no {key}"))
}

/// The value of `name=` on a line (the first one).
fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

/// The `n`-th value of `name=` on a line.
fn field_n<'a>(line: &'a str, name: &str, n: usize) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ')
        .filter_map(|w| w.strip_prefix(p.as_str()))
        .nth(n)
        .unwrap_or_else(|| panic!("no {name}#{n} in {line}"))
}

fn st(v: &str) -> u32 {
    u32::from_str_radix(v.trim_start_matches("0x"), 16).unwrap()
}

fn unhex(s: &str) -> Vec<u8> {
    // The CAVP files write some values with an odd number of digits.
    let s = if s.len().is_multiple_of(2) { s.to_string() } else { std::format!("0{s}") };
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

/// A fixture's printed blob.
fn fixture(tag: &str) -> Vec<u8> {
    unhex(field(r1(&std::format!("fixture-{tag}")), "blob"))
}

/// The probe's `pattern`: byte i is i.
fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| i as u8).collect()
}

/// A deterministic source (tests only, D579).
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

fn alg(name: &str) -> usize {
    tables::alg_index(name).unwrap()
}

fn handle(name: &str, curve: Option<&str>) -> crate::state::State {
    let mut s = crate::state::State::open(alg(name), 0);
    if let Some(c) = curve {
        let mask = 0;
        s.curve = crate::curves::encode(crate::curves::by_name(c).unwrap(), mask);
    }
    s
}

// ------------------------------------------------------------ curves

#[test]
fn modelled_curve_parameters_are_windows_bytes_and_the_crates_curves() {
    for c in MODELLED {
        let line = r1(&std::format!("eccblob-curve-params-{}", c.name));
        let want = field(line, "ECCParameters");
        let (len, bytes) = want.strip_prefix("len:").unwrap().split_once(':').unwrap();
        let p = c.params.expect("every modelled curve has parameters");
        assert_eq!((p.len(), hex(p).as_str()), (len.parse().unwrap(), bytes), "{}", c.name);
        // KeyLengths on the algorithm handle (r1 `KeyLengths=len:12:...`).
        let kl = unhex(field(line, "KeyLengths").rsplit(':').next().unwrap());
        assert_eq!(u32::from_le_bytes(kl[..4].try_into().unwrap()), c.bits, "{}", c.name);
        // The generator is 1·G of the crate's curve.
        let f = ecc::field_len(c.id);
        if c.id != Id::X25519 {
            let mut one = std::vec![0u8; f];
            one[f - 1] = 1;
            let g = ecc::public_of(c.id, &one).unwrap();
            // X and Y are cbKey bytes, Gx and Gy the field's (one fewer on
            // the curves whose order is longer).
            let l = ecc::prime_len(c.id);
            assert_eq!([&g[f - l..f], &g[2 * f - l..]].concat(), p[28 + 3 * l..28 + 5 * l], "{}", c.name);
        }
        // The export magic r1 shows for keys on this curve.
        let magic = |fam: Family| std::format!("{:#x}", ecc::magic(fam, c.id, false));
        assert_eq!(field(line, "ecdh-magic"), magic(Family::Ecdh), "{}", c.name);
        if c.id != Id::X25519 {
            assert_eq!(field(line, "ecdsa-magic"), magic(Family::Ecdsa), "{}", c.name);
            assert_eq!(field(line, "ecdsa-cbkey"), std::format!("{f}"));
        }
        assert_eq!(field(line, "ecdh-cbkey"), std::format!("{f}"));
    }
}

// ------------------------------------------------------------ RSA blobs

#[test]
fn rsa_fixtures_round_trip_and_export_as_windows_does() {
    for tag in ["rsa512", "rsa1024", "rsa2048"] {
        let full = fixture(tag);
        let (bits, stage, m) = rsa::import(rsa::Form::Full, &full, true).unwrap();
        assert_eq!((stage, bits), (Stage::Private, 8 * rsa::modulus_len(&full) as u32));
        assert_eq!(hex(&rsa::export(&m, rsa::Form::Full).unwrap()), hex(&full), "{tag}");
    }
    let m = rsa::import(rsa::Form::Full, &fixture("rsa1024"), true).unwrap().2;
    for (name, form) in [
        ("RSAPUBLICBLOB", rsa::Form::Public),
        ("RSAPRIVATEBLOB", rsa::Form::Private),
        ("RSAFULLPRIVATEBLOB", rsa::Form::Full),
    ] {
        let line = r1(&std::format!("rsablob-rsa1024-{name}-export"));
        assert_eq!(hex(&rsa::export(&m, form).unwrap()), field(line, "blob"), "{name}");
        assert_eq!(
            rsa::export(&m, form).unwrap().len(),
            st(field(line, "query")) as usize + field(line, "query-res").parse::<usize>().unwrap()
        );
    }
    // A private blob imported gets Windows' CRT values and d (r1 recomputes them).
    let private = unhex(field(r1("rsablob-rsa1024-RSAPRIVATEBLOB-export"), "blob"));
    let (_, _, m2) = rsa::import(rsa::Form::Private, &private, true).unwrap();
    assert_eq!(hex(&rsa::export(&m2, rsa::Form::Full).unwrap()), hex(&fixture("rsa1024")));
    // A public key cannot export a private blob.
    let public = unhex(field(r1("rsablob-rsa1024-RSAPUBLICBLOB-export"), "blob"));
    let (_, stage, mp) = rsa::import(rsa::Form::Public, &public, true).unwrap();
    assert_eq!(stage, Stage::Public);
    assert_eq!(rsa::export(&mp, rsa::Form::Private), Err(INVALID_PARAMETER));
}

#[test]
fn rsa_shapes_follow_r1() {
    // 520 and 1032 bits: the modulus in ceil(bits / 8) bytes, each prime in
    // half of that rounded up, e = 65537 (r1 `gen-rsa-shape`).
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    for bits in [512u32, 520, 1032] {
        let line = R1.lines().find(|l| l.contains(&std::format!("gen-rsa-shape bits={bits} "))).unwrap();
        let m = rsa::generate(bits, &mut rng).unwrap();
        let w = |i: usize| u32::from_le_bytes(m[4 * i..4 * i + 4].try_into().unwrap());
        assert_eq!(w(1).to_string(), field(line, "bitlength"));
        assert_eq!(w(2).to_string(), field(line, "cbexp"));
        assert_eq!(w(3).to_string(), field(line, "cbmod"));
        assert_eq!(w(4).to_string(), field(line, "cbp"));
        assert_eq!(w(5).to_string(), field(line, "cbq"));
        assert_eq!(hex(&m[24..27]), field(line, "exp"));
        // The key re-imports as itself.
        let (_, _, m2) = rsa::import(rsa::Form::Full, &m, true).unwrap();
        assert_eq!(m2, m);
    }
}

use std::string::ToString;

#[test]
fn rsa_malformed_blobs_answer_r1_statuses() {
    let public = unhex(field(r1("rsablob-rsa1024-RSAPUBLICBLOB-export"), "blob"));
    let private = unhex(field(r1("rsablob-rsa1024-RSAPRIVATEBLOB-export"), "blob"));
    let line = r1("rsablob-malformed-public");
    let imp = |b: &[u8], validate: bool| rsa::import(rsa::Form::Public, b, validate).map(|_| ()).err().unwrap_or(0);
    let pn = public.len();
    let ce = 3usize;
    let cm = 128usize;
    let edit = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut b = public.clone();
        f(&mut b);
        b
    };
    let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let cases: Vec<(&str, Vec<u8>, bool)> = std::vec![
        ("cb23", public[..23].to_vec(), true),
        ("cb24", public[..24].to_vec(), true),
        ("cb-minus1", public[..pn - 1].to_vec(), true),
        (
            "cb-plus16",
            {
                let mut b = public.clone();
                b.extend_from_slice(&[0; 16]);
                b
            },
            true
        ),
        ("magic", edit(&|b| put(b, 0, 0x3141_5353)), true),
        ("magic-private", edit(&|b| put(b, 0, rsa::RSA2)), true),
        ("bitlength0", edit(&|b| put(b, 4, 0)), true),
        ("bitlength1023", edit(&|b| put(b, 4, 1023)), true),
        ("bitlength1025", edit(&|b| put(b, 4, 1025)), true),
        ("bitlength2048", edit(&|b| put(b, 4, 2048)), true),
        ("cbexp0", edit(&|b| put(b, 8, 0)), true),
        ("cbmod0", edit(&|b| put(b, 12, 0)), true),
        (
            "primes-declared",
            edit(&|b| {
                put(b, 16, 64);
                put(b, 20, 64)
            }),
            true
        ),
        ("exp-even", edit(&|b| b[24 + ce - 1] ^= 1), true),
        ("mod-even", edit(&|b| b[24 + ce + cm - 1] ^= 1), true),
        ("mod-even-no-validation", edit(&|b| b[24 + ce + cm - 1] ^= 1), false),
    ];
    for (k, b, validate) in cases {
        assert_eq!(std::format!("{:#x}", imp(&b, validate)), field(line, k), "{k}");
    }
    let exp = |e: &[u8]| {
        let mut b = public[..24].to_vec();
        put(&mut b, 8, e.len() as u32);
        b.extend_from_slice(e);
        b.extend_from_slice(&public[24 + ce..]);
        b
    };
    for (k, e) in [
        ("exp1", &[1u8][..]),
        ("exp3", &[3]),
        ("exp-8bytes", &[0x80, 0, 0, 0, 0, 0, 0, 1]),
        ("exp-9bytes", &[1, 0, 0, 0, 0, 0, 0, 0, 1]),
        ("exp-leading-zero", &[0, 1, 0, 1]),
    ] {
        assert_eq!(std::format!("{:#x}", imp(&exp(e), true)), field(line, k), "{k}");
    }
    let mut lz = public[..24 + ce].to_vec();
    put(&mut lz, 12, cm as u32 + 1);
    lz.push(0);
    lz.extend_from_slice(&public[24 + ce..]);
    assert_eq!(std::format!("{:#x}", imp(&lz, true)), field(line, "mod-leading-zero"));
    // r1 `rsablob-import-lengths bits384=0x0`: a 384-bit key imports.
    let mut small = public[..24 + ce].to_vec();
    put(&mut small, 4, 384);
    put(&mut small, 12, 48);
    small.extend_from_slice(&public[24 + ce..24 + ce + 48]);
    assert_eq!(std::format!("{:#x}", imp(&small, true)), field(r1("rsablob-import-lengths"), "bits384"));

    // Private blobs (r1 `rsablob-malformed-private`).
    let line = r1("rsablob-malformed-private");
    let vimp = |b: &[u8], validate: bool| rsa::import(rsa::Form::Private, b, validate).map(|_| ()).err().unwrap_or(0);
    let (po, cp) = (24 + ce + cm, 64usize);
    let mut b = private.clone();
    b[po + cp - 1] ^= 2;
    assert_eq!(std::format!("{:#x}", vimp(&b, true)), field(line, "p-changed"));
    assert_eq!(std::format!("{:#x}", vimp(&b, false)), field(line, "p-changed-no-validation"));
    let mut b = private[..po].to_vec();
    put(&mut b, 16, 0);
    put(&mut b, 20, 0);
    assert_eq!(std::format!("{:#x}", vimp(&b, true)), field(line, "no-primes"));
    let mut b = private[..private.len() - 1].to_vec();
    put(&mut b, 16, 63);
    assert_eq!(std::format!("{:#x}", vimp(&b, true)), field(line, "cbp-short"));
    // Swapped primes import; the full blob then differs (qInv is the other).
    let mut b = private.clone();
    b[po..po + cp].copy_from_slice(&private[po + cp..po + 2 * cp]);
    b[po + cp..po + 2 * cp].copy_from_slice(&private[po..po + cp]);
    let (_, _, m) = rsa::import(rsa::Form::Private, &b, true).unwrap();
    assert_eq!(field(line, "pq-swapped"), "0x0");
    assert_eq!(field(line, "pq-swapped-full-same"), "no");
    assert_ne!(rsa::export(&m, rsa::Form::Full).unwrap(), fixture("rsa1024"));

    // Type and magic mismatches (r1 `rsablob-import-args`).
    let line = r1("rsablob-import-args");
    let full = fixture("rsa1024");
    let st_of = |r: Result<(u32, Stage, Vec<u8>), u32>| std::format!("{:#x}", r.map(|_| 0).unwrap_or_else(|e| e));
    assert_eq!(st_of(rsa::import(rsa::Form::Public, &public[..0], true)), field(line, "cb0"));
    assert_eq!(st_of(rsa::import(rsa::Form::AnyPrivate, &public, true)), field(line, "generic-private-with-public"));
    assert_eq!(st_of(rsa::import(rsa::Form::Public, &private, true)), field(line, "generic-public-with-private"));
    assert_eq!(st_of(rsa::import(rsa::Form::Public, &private, true)), field(line, "public-type-private-data"));
    assert_eq!(st_of(rsa::import(rsa::Form::Private, &public, true)), field(line, "private-type-public-data"));
    assert_eq!(st_of(rsa::import(rsa::Form::Private, &full, true)), field(line, "private-type-full-data"));
    assert_eq!(st_of(rsa::import(rsa::Form::Full, &private, true)), field(line, "full-type-private-data"));
    // Into RSA_SIGN, ECDSA_P256 and AES through the dispatch.
    assert_eq!(
        st_of(asym::import(&handle("RSA_SIGN", None), Blob::RsaPublic, &public, 0).map(|(k, m)| (k.bits, k.stage, m))),
        field(line, "into-rsa-sign")
    );
    assert_eq!(
        std::format!("{:#x}", asym::import(&handle("ECDSA_P256", None), Blob::RsaPublic, &public, 0).err().unwrap()),
        field(line, "into-ecdsa")
    );
}

#[test]
fn rsa_full_blob_crt_values_are_recomputed() {
    // r1 `rsablob-malformed-full`: a changed dp still signs correctly; a
    // changed d re-exports another.
    let full = fixture("rsa1024");
    let line = r1("rsablob-malformed-full");
    let dpo = 24 + 3 + 128 + 64 + 64;
    let mut b = full.clone();
    b[dpo + 63] ^= 1;
    let (_, _, m) = rsa::import(rsa::Form::Full, &b, true).unwrap();
    assert_eq!(field(line, "dp-changed"), "0x0");
    assert_eq!(rsa::export(&m, rsa::Form::Full).unwrap(), full);
    let mut b = full.clone();
    let n = b.len();
    b[n - 1] ^= 2;
    let (_, _, m) = rsa::import(rsa::Form::Full, &b, true).unwrap();
    assert_eq!(field(line, "d-changed-reexport-same"), "no");
    assert_ne!(rsa::export(&m, rsa::Form::Full).unwrap(), b);
}

// ------------------------------------------------------------ RSA signatures

fn rsa_material(tag: &str) -> Vec<u8> {
    rsa::import(rsa::Form::Full, &fixture(tag), true).unwrap().2
}

fn hash_of(name: &str) -> Hash {
    asym::hash_name(|i| name.encode_utf16().chain([0]).nth(i).unwrap_or(0)).unwrap()
}

#[test]
fn rsa_pkcs1_signatures_equal_windows_and_verify() {
    let m = rsa_material("rsa1024");
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    let mut seen = 0;
    for l in R1.lines().filter(|l| l.starts_with("observe rsasign-pkcs1-")) {
        let name = l.split(' ').nth(1).unwrap().strip_prefix("rsasign-pkcs1-").unwrap();
        let len: usize = field(l, "len").parse().unwrap();
        let want = st(field(l, "st"));
        let scheme = match name {
            "null" => Ok(Scheme::Pkcs1(None)),
            n => asym::hash_name(|i| n.encode_utf16().chain([0]).nth(i).unwrap_or(0)).map(|h| Scheme::Pkcs1(Some(h))),
        };
        let got = scheme.and_then(|s| rsa::sign_check(s, &m, len).map(|_| s));
        match got {
            Err(e) => assert_eq!(e, want, "{l}"),
            Ok(s) => {
                assert_eq!(want, SUCCESS, "{l}");
                let sig = rsa::sign(&m, s, &pattern(len), &mut rng).unwrap();
                assert_eq!(hex(&sig), field(l, "sig"), "{l}");
                assert_eq!(rsa::verify(&m, s, &pattern(len), &sig), Ok(()));
                seen += 1;
            }
        }
    }
    assert_eq!(seen, 13);
    // RSA 2048 with SHA512.
    let m2 = rsa_material("rsa2048");
    let l = r1("rsasign-rsa2048-pkcs1-sha512");
    let sig = rsa::sign(&m2, Scheme::Pkcs1(Some(hash_of("SHA512"))), &pattern(64), &mut rng).unwrap();
    assert_eq!(hex(&sig), field(l, "sig"));
}

#[test]
fn rsa_verification_statuses_follow_r1() {
    let m = rsa_material("rsa1024");
    let line = r1("rsasign-verify");
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    let s256 = Scheme::Pkcs1(Some(hash_of("SHA256")));
    let mut sig = rsa::sign(&m, s256, &pattern(32), &mut rng).unwrap();
    let v = |s: Scheme, h: &[u8], sig: &[u8]| std::format!("{:#x}", rsa::verify(&m, s, h, sig).err().unwrap_or(0));
    assert_eq!(v(s256, &pattern(32), &sig), field(line, "ok"));
    sig[127] ^= 1;
    assert_eq!(v(s256, &pattern(32), &sig), field(line, "sig-changed"));
    sig[127] ^= 1;
    assert_eq!(v(s256, &pattern(33)[1..], &sig), field(line, "hash-changed"));
    assert_eq!(v(s256, &pattern(32), &sig[..127]), field(line, "sig-short"));
    let mut long = sig.clone();
    long.push(0);
    assert_eq!(v(s256, &pattern(32), &long), field(line, "sig-long"));
    assert_eq!(v(s256, &pattern(32), &[]), field(line, "sig-zero-len"));
    assert_eq!(v(Scheme::Pkcs1(Some(hash_of("SHA384"))), &pattern(32), &sig), field(line, "other-alg"));
    assert_eq!(v(Scheme::Pkcs1(None), &pattern(32), &sig), field(line, "null-alg"));
    assert_eq!(v(Scheme::Pkcs1Optional(hash_of("SHA256")), &pattern(32), &sig), field(line, "optional-oid"));
    let public = unhex(field(r1("rsablob-rsa1024-RSAPUBLICBLOB-export"), "blob"));
    let mp = rsa::import(rsa::Form::Public, &public, true).unwrap().2;
    assert_eq!(
        std::format!("{:#x}", rsa::verify(&mp, s256, &pattern(32), &sig).err().unwrap_or(0)),
        field(line, "public-only")
    );
    // A signature without DigestInfo (r1 `rsasign-optional-oid`).
    let raw = rsa::sign(&m, Scheme::Pkcs1(None), &pattern(32), &mut rng).unwrap();
    let line = r1("rsasign-optional-oid");
    assert_eq!(v(s256, &pattern(32), &raw), field(line, "raw-sig-with-oid"));
    assert_eq!(v(Scheme::Pkcs1Optional(hash_of("SHA256")), &pattern(32), &raw), field(line, "raw-sig-optional"));
}

#[test]
fn rsa_pss_signatures_verify_and_salt_rules_follow_r1() {
    let m = rsa_material("rsa1024");
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    let h = hash_of("SHA256");
    for l in R1.lines().filter(|l| l.starts_with("observe rsasign-pss salt=")) {
        let salt: u32 = field(l, "salt").parse().unwrap();
        let want = st(field(l, "st"));
        let check = rsa::sign_check(Scheme::Pss(h, salt), &m, 32);
        assert_eq!(check.err().unwrap_or(0), want, "{l}");
        if want != 0 {
            continue;
        }
        let win = unhex(field(l, "sig"));
        assert_eq!(rsa::verify(&m, Scheme::Pss(h, salt), &pattern(32), &win), Ok(()), "{l}");
        let other = if salt == 20 { 32 } else { 20 };
        assert_eq!(rsa::verify(&m, Scheme::Pss(h, other), &pattern(32), &win), Err(asym::INVALID_SIGNATURE));
        let mine = rsa::sign(&m, Scheme::Pss(h, salt), &pattern(32), &mut rng).unwrap();
        assert_eq!(rsa::verify(&m, Scheme::Pss(h, salt), &pattern(32), &mine), Ok(()));
        if salt == 0 {
            // No salt: PSS is deterministic, so Windows' bytes come out.
            assert_eq!(hex(&mine), field(l, "sig"));
        }
    }
    let l = r1("rsasign-rsa2048-pss-max");
    let m2 = rsa_material("rsa2048");
    assert_eq!(rsa::verify(&m2, Scheme::Pss(hash_of("SHA256"), 222), &pattern(32), &unhex(field(l, "sig"))), Ok(()));
    let l = r1("rsasign-pss-args");
    assert_eq!(rsa::sign_check(Scheme::Pss(hash_of("SHA1"), 32), &m, 20), Ok(()));
    assert_eq!(field(l, "sha1"), "0x0");
    assert_eq!(rsa::sign_check(Scheme::Pss(hash_of("MD5"), 32), &m, 16), Ok(()));
    assert_eq!(
        std::format!("{:#x}", rsa::sign_check(Scheme::Pss(hash_of("SHA512"), 64), &m, 64).err().unwrap()),
        field(l, "sha512-salt64")
    );
}

#[test]
fn rsa_signature_vectors_verify() {
    use digest::Digest;
    let mut n_ok = 0;
    for &(n, e, msg, s, pass) in v::RSA_SIGVER15 {
        let m = rsa_public(n, e);
        let h = sha2::Sha256::digest(unhex(msg));
        let r = rsa::verify(&m, Scheme::Pkcs1(Some(hash_of("SHA256"))), &h, &unhex(s));
        assert_eq!(r.is_ok(), pass, "{msg}");
        n_ok += usize::from(pass);
    }
    assert!(n_ok > 0);
    for &(n, e, msg, s, salt, pass) in v::RSA_SIGVERPSS {
        let m = rsa_public(n, e);
        let h = sha2::Sha256::digest(unhex(msg));
        let r = rsa::verify(&m, Scheme::Pss(hash_of("SHA256"), salt as u32), &h, &unhex(s));
        assert_eq!(r.is_ok(), pass, "{msg}");
    }
}

/// An `RSA1` blob of hex n and e.
fn rsa_public(n: &str, e: &str) -> Vec<u8> {
    let (n, e) = (unhex(n), unhex(e));
    let n: Vec<u8> = n.iter().copied().skip_while(|&b| b == 0).collect();
    let e: Vec<u8> = e.iter().copied().skip_while(|&b| b == 0).collect();
    let mut b = Vec::new();
    for w in [rsa::RSA1, 8 * n.len() as u32, e.len() as u32, n.len() as u32, 0, 0] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    b.extend_from_slice(&e);
    b.extend_from_slice(&n);
    rsa::import(rsa::Form::Public, &b, true).unwrap().2
}

/// An `RSA2` blob of hex n, e, p and q.
fn rsa_private(n: &str, e: &str, p: &str, q: &str) -> Vec<u8> {
    let t = |s: &str| unhex(s).into_iter().skip_while(|&b| b == 0).collect::<Vec<u8>>();
    let (n, e, p, q) = (t(n), t(e), t(p), t(q));
    let mut b = Vec::new();
    for w in [rsa::RSA2, 8 * n.len() as u32, e.len() as u32, n.len() as u32, p.len() as u32, q.len() as u32] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    for x in [&e, &n, &p, &q] {
        b.extend_from_slice(x);
    }
    rsa::import(rsa::Form::Private, &b, true).unwrap().2
}

// ------------------------------------------------------------ RSA encryption

#[test]
fn rsa_encryption_follows_r1() {
    let m = rsa_material("rsa1024");
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    // Raw: deterministic.
    let mut msg = pattern(128);
    msg[0] = 0;
    let l = r1("rsaenc-none-128");
    let c = rsa::encrypt(&m, &Crypt::Raw, &msg, &mut rng).unwrap();
    assert_eq!(hex(&c), field(l, "out"));
    assert_eq!(rsa::decrypt(&m, &Crypt::Raw, &c, &mut rng).unwrap(), msg);
    let l = r1("rsaenc-none-lengths");
    for n in [1usize, 16, 127] {
        assert_eq!(
            std::format!("{:#x}", rsa::encrypt(&m, &Crypt::Raw, &msg[..n], &mut rng).err().unwrap()),
            field(l, &n.to_string())
        );
    }
    let mut m129 = std::vec![0u8];
    m129.extend_from_slice(&msg);
    assert_eq!(rsa::encrypt(&m, &Crypt::Raw, &m129, &mut rng).unwrap().len(), 128);
    assert_eq!(field(l, "129"), "0x0:128");
    assert_eq!(
        std::format!("{:#x}", rsa::encrypt(&m, &Crypt::Raw, &[0xff; 128], &mut rng).err().unwrap()),
        field(l, "above-n")
    );
    let m5 = rsa_material("rsa512");
    let mut msg5 = pattern(64);
    msg5[0] = 0;
    assert_eq!(hex(&rsa::encrypt(&m5, &Crypt::Raw, &msg5, &mut rng).unwrap()), field(r1("rsaenc-rsa512-none"), "out"));
    // PKCS#1 v1.5: Windows' ciphertexts decrypt.
    for l in R1.lines().filter(|l| l.starts_with("observe rsaenc-pkcs1 len=")) {
        let n: usize = field(l, "len").parse().unwrap();
        if field(l, "st") != "0x0" {
            assert_eq!(rsa::encrypt(&m, &Crypt::Pkcs1, &pattern(n), &mut rng).err(), Some(INVALID_PARAMETER));
            continue;
        }
        let c = unhex(field(l, "out"));
        assert_eq!(rsa::decrypt(&m, &Crypt::Pkcs1, &c, &mut rng).unwrap(), pattern(n), "{l}");
        let mine = rsa::encrypt(&m, &Crypt::Pkcs1, &pattern(n), &mut rng).unwrap();
        assert_eq!(rsa::decrypt(&m, &Crypt::Pkcs1, &mine, &mut rng).unwrap(), pattern(n));
    }
    // A block that is not PKCS#1 (r1 `dec-bad-block=0xc000000d`), or not OAEP.
    let mut bad = pattern(131)[3..].to_vec();
    bad[0] = 0;
    let c = rsa::encrypt(&m, &Crypt::Raw, &bad, &mut rng).unwrap();
    let l = r1("rsaenc-pkcs1-sizes");
    assert_eq!(
        std::format!("{:#x}", rsa::decrypt(&m, &Crypt::Pkcs1, &c, &mut rng).err().unwrap()),
        field(l, "dec-bad-block")
    );
    let oaep = Crypt::Oaep(hash_of("SHA256"), std::boxed::Box::new([]));
    assert_eq!(std::format!("{:#x}", rsa::decrypt(&m, &oaep, &c, &mut rng).err().unwrap()), field(l, "dec-bad-oaep"));
    assert_eq!(
        std::format!("{:#x}", rsa::decrypt(&m, &Crypt::Pkcs1, &c[1..], &mut rng).err().unwrap()),
        field(l, "dec-ct-short")
    );
    // OAEP: Windows' ciphertexts decrypt with their hash and label.
    for (t, h, label) in [
        ("sha1", "SHA1", ""),
        ("sha256", "SHA256", ""),
        ("sha256-label", "SHA256", "label"),
        ("sha256-max", "SHA256", ""),
        ("sha384", "SHA384", ""),
        ("md5", "MD5", ""),
        ("label-len0", "SHA256", ""),
        ("sha3-256", "SHA3-256", ""),
    ] {
        let l = r1(&std::format!("rsaenc-oaep-{t}"));
        let c = unhex(field(l, "out"));
        let s = Crypt::Oaep(hash_of(h), label.as_bytes().into());
        let n = field_n(l, "res", 1).parse::<usize>().unwrap();
        assert_eq!(rsa::decrypt(&m, &s, &c, &mut rng).unwrap(), pattern(n), "{t}");
        if !label.is_empty() {
            let other = Crypt::Oaep(hash_of(h), label.as_bytes()[..4].into());
            assert_eq!(
                std::format!("{:#x}", rsa::decrypt(&m, &other, &c, &mut rng).err().unwrap()),
                field(l, "dec-other-label")
            );
        }
    }
    for t in ["sha256-over", "sha512"] {
        let l = r1(&std::format!("rsaenc-oaep-{t}"));
        let (h, n) = if t == "sha512" { ("SHA512", 16) } else { ("SHA256", 63) };
        let s = Crypt::Oaep(hash_of(h), std::boxed::Box::new([]));
        assert_eq!(std::format!("{:#x}", rsa::encrypt(&m, &s, &pattern(n), &mut rng).err().unwrap()), field(l, "st"));
    }
}

#[test]
fn rsa_decryption_vectors() {
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    let (n, e, p, q) = v::WYCHEPROOF_OAEP_KEY;
    let m = rsa_private(n, e, p, q);
    for &(msg, ct, label, valid) in v::WYCHEPROOF_OAEP {
        let s = Crypt::Oaep(hash_of("SHA256"), unhex(label).into());
        let r = rsa::decrypt(&m, &s, &unhex(ct), &mut rng);
        match valid {
            true => assert_eq!(r.unwrap(), unhex(msg), "{ct}"),
            false => assert!(r.is_err(), "{ct}"),
        }
    }
    let (n, e, p, q) = v::WYCHEPROOF_PKCS1_KEY;
    let m = rsa_private(n, e, p, q);
    for &(msg, ct, _, valid) in v::WYCHEPROOF_PKCS1 {
        let r = rsa::decrypt(&m, &Crypt::Pkcs1, &unhex(ct), &mut rng);
        match valid {
            true => assert_eq!(r.unwrap(), unhex(msg), "{ct}"),
            // Windows rejects explicitly (r1 `dec-bad-block`).
            false => assert!(r.is_err(), "{ct}"),
        }
    }
}

// ------------------------------------------------------------ ECC

/// The curve of a fixture tag.
fn ecc_fixture(tag: &str, alg_name: &str, curve: Option<&str>) -> (usize, Family, Vec<u8>) {
    let b = fixture(tag);
    let s = handle(alg_name, curve);
    let blob = if curve.is_some() { Blob::EccFullPrivate } else { Blob::EccPrivate };
    let (k, m) = asym::import(&s, blob, &b, 0).unwrap();
    assert_eq!(k.stage, Stage::Private);
    // Re-exported as the same blob.
    let form = if curve.is_some() { ecc::Form::FullPrivate } else { ecc::Form::Private };
    assert_eq!(hex(&ecc::export(k.family, k.curve.unwrap(), &m, form).unwrap()), hex(&b), "{tag}");
    (k.curve.unwrap(), k.family, m)
}

#[test]
fn ecc_fixtures_round_trip_and_export_as_windows_does() {
    for (tag, a, c) in [
        ("ecdsa-p256", "ECDSA_P256", None),
        ("ecdsa-p384", "ECDSA_P384", None),
        ("ecdsa-p521", "ECDSA_P521", None),
        ("ecdh-p256", "ECDH_P256", None),
        ("ecdh-p384", "ECDH_P384", None),
        ("ecdh-p521", "ECDH_P521", None),
        ("ecdh-secP256k1", "ECDH", Some("secP256k1")),
        ("ecdh-brainpoolP256r1", "ECDH", Some("brainpoolP256r1")),
        ("ecdh-curve25519", "ECDH", Some("curve25519")),
        ("ecdh-nistP192", "ECDH", Some("nistP192")),
        ("ecdsa-secP256k1", "ECDSA", Some("secP256k1")),
        ("ecdsa-brainpoolP384r1", "ECDSA", Some("brainpoolP384r1")),
        ("ecdsa-nistP192", "ECDSA", Some("nistP192")),
    ] {
        let (curve, family, m) = ecc_fixture(tag, a, c);
        // Every form r1 exported.
        let t = tag.to_string();
        for (name, form) in [
            ("ECCPUBLICBLOB", ecc::Form::Public),
            ("ECCPRIVATEBLOB", ecc::Form::Private),
            ("ECCFULLPUBLICBLOB", ecc::Form::FullPublic),
            ("ECCFULLPRIVATEBLOB", ecc::Form::FullPrivate),
        ] {
            let key = std::format!("eccblob-{t}-{name}-export");
            if let Some(l) = R1.lines().find(|l| l.starts_with(&std::format!("observe {key} "))) {
                assert_eq!(hex(&ecc::export(family, curve, &m, form).unwrap()), field(l, "blob"), "{key}");
            }
        }
    }
}

#[test]
fn ecc_malformed_and_cross_imports_follow_r1() {
    let line = r1("eccblob-malformed-public");
    let public = unhex(field(r1("eccblob-ecdsa-p256-ECCPUBLICBLOB-export"), "blob"));
    let private = unhex(field(r1("eccblob-ecdsa-p256-ECCPRIVATEBLOB-export"), "blob"));
    let s = handle("ECDSA_P256", None);
    let imp =
        |b: &[u8], blob: Blob, flags: u32| std::format!("{:#x}", asym::import(&s, blob, b, flags).err().unwrap_or(0));
    let pn = public.len();
    assert_eq!(imp(&public[..7], Blob::EccPublic, 0), field(line, "cb7"));
    assert_eq!(imp(&public[..pn - 1], Blob::EccPublic, 0), field(line, "cb-minus1"));
    let mut b = public.clone();
    b.push(0);
    assert_eq!(imp(&b, Blob::EccPublic, 0), field(line, "cb-plus1"));
    let mut b = public.clone();
    b[4] = 31;
    assert_eq!(imp(&b, Blob::EccPublic, 0), field(line, "cbkey31"));
    b[4] = 33;
    assert_eq!(imp(&b, Blob::EccPublic, 0), field(line, "cbkey33"));
    let mut b = public.clone();
    b[pn - 1] ^= 1;
    assert_eq!(imp(&b, Blob::EccPublic, 0), field(line, "off-curve"));
    assert_eq!(imp(&b, Blob::EccPublic, asym::NO_KEY_VALIDATION), field(line, "off-curve-no-validation"));
    let mut b = public.clone();
    b[8..].fill(0);
    assert_eq!(imp(&b, Blob::EccPublic, 0), field(line, "zero-point"));
    b[8..].fill(0xff);
    assert_eq!(imp(&b, Blob::EccPublic, 0), field(line, "ff-point"));

    let line = r1("eccblob-malformed-private");
    let mut b = private.clone();
    b[72..].fill(0);
    assert_eq!(imp(&b, Blob::EccPrivate, 0), field(line, "d0"));
    let other = unhex(field(r1("eccblob-ecdh-p384-ECCPUBLICBLOB-export"), "blob"));
    let _ = other;
    let ecdh = fixture("ecdh-p256");
    let mut b = private.clone();
    b[8..72].copy_from_slice(&ecdh[8..72]);
    assert_eq!(imp(&b, Blob::EccPrivate, 0), field(line, "q-mismatch"));
    assert_eq!(imp(&b, Blob::EccPrivate, asym::NO_KEY_VALIDATION), field(line, "q-mismatch-no-validation"));
    let mut b = private.clone();
    b[8..72].fill(0);
    assert_eq!(imp(&b, Blob::EccPrivate, 0), field(line, "q-zero"));

    let line = r1("eccblob-cross");
    let full = unhex(field(r1("eccblob-ecdsa-p256-ECCFULLPUBLICBLOB-export"), "blob"));
    let at = |name: &str, curve: Option<&str>, blob: Blob, b: &[u8]| {
        std::format!("{:#x}", asym::import(&handle(name, curve), blob, b, 0).err().unwrap_or(0))
    };
    assert_eq!(at("ECDH_P256", None, Blob::EccPublic, &public), field(line, "ecdsa-into-ecdh-p256"));
    assert_eq!(at("ECDSA_P384", None, Blob::EccPublic, &public), field(line, "ecdsa-into-ecdsa-p384"));
    assert_eq!(at("ECDSA", None, Blob::EccPublic, &public), field(line, "into-generic-no-curve"));
    assert_eq!(at("ECDSA", Some("nistP256"), Blob::EccPublic, &public), field(line, "into-generic-p256"));
    assert_eq!(at("ECDSA", Some("nistP384"), Blob::EccPublic, &public), field(line, "into-generic-p384"));
    assert_eq!(at("ECDSA", None, Blob::EccFullPublic, &full), field(line, "full-into-generic-no-curve"));
    assert_eq!(at("ECDSA_P256", None, Blob::EccFullPublic, &full), field(line, "full-into-named"));
    assert_eq!(at("ECDSA", Some("nistP384"), Blob::EccFullPublic, &full), field(line, "full-into-generic-p384"));
    let mut g = public.clone();
    g[..4].copy_from_slice(&0x5044_4345u32.to_le_bytes());
    assert_eq!(at("ECDSA_P256", None, Blob::EccPublic, &g), field(line, "generic-magic-into-named"));
    assert_eq!(at("ECDSA", Some("nistP256"), Blob::EccPublic, &g), field(line, "generic-magic-into-generic-p256"));
    // A full blob's key has no curve name, and KeyLength 256.
    let (k, _) = asym::import(&handle("ECDSA", None), Blob::EccFullPublic, &full, 0).unwrap();
    use crate::prop::{Answer, Prop};
    assert_eq!(
        std::format!("st:{:#x}", asym::property(&k, Prop::ECCCurveName, 0).err().unwrap()),
        field(line, "full-curve")
    );
    assert_eq!(
        asym::property(&k, Prop::KeyLength, 0),
        Ok(Answer::Dword(field(line, "full-keylength").parse().unwrap()))
    );
}

#[test]
fn ecdsa_windows_signatures_verify_and_minwine_signs() {
    let mut f = test_fill();
    let mut rng = Rng::new(&mut f);
    for (tag, a, c, hlen) in [
        ("ecdsa-p256", "ECDSA_P256", None, 32),
        ("ecdsa-p384", "ECDSA_P384", None, 48),
        ("ecdsa-p521", "ECDSA_P521", None, 64),
        ("ecdsa-secP256k1", "ECDSA", Some("secP256k1"), 32),
        ("ecdsa-brainpoolP384r1", "ECDSA", Some("brainpoolP384r1"), 48),
        ("ecdsa-nistP192", "ECDSA", Some("nistP192"), 20),
    ] {
        let (curve, _, m) = ecc_fixture(tag, a, c);
        let id = MODELLED[curve].id;
        let f = ecc::field_len(id);
        let l = r1(&std::format!("eccsign-{tag}-sign"));
        let h = pattern(hlen);
        for k in ["sig", "sig2"] {
            let sig = unhex(field(l, k));
            assert_eq!(sig.len(), 2 * f);
            assert_eq!(ecc::verify(id, &m[..2 * f], &h, &sig), Ok(()), "{tag} {k}");
        }
        let mine = ecc::sign(id, &m[2 * f..], &h, &mut rng).unwrap();
        let again = ecc::sign(id, &m[2 * f..], &h, &mut rng).unwrap();
        assert_ne!(mine, again, "hedged signatures differ (r1 again-same=no)");
        assert_eq!(ecc::verify(id, &m[..2 * f], &h, &mine), Ok(()));
        // Every length r1 signed (1 to 200 bytes) signs and verifies.
        for n in [1usize, 20, 32, 48, 64, 66, 100, 200] {
            let s = ecc::sign(id, &m[2 * f..], &pattern(n), &mut rng).unwrap();
            assert_eq!(ecc::verify(id, &m[..2 * f], &pattern(n), &s), Ok(()), "{tag} {n}");
        }
        let v = r1(&std::format!("eccsign-{tag}-verify"));
        let mut sig = unhex(field(l, "sig"));
        sig[2 * f - 1] ^= 1;
        assert_eq!(std::format!("{:#x}", ecc::verify(id, &m[..2 * f], &h, &sig).err().unwrap()), field(v, "s-changed"));
        sig[2 * f - 1] ^= 1;
        assert_eq!(
            std::format!("{:#x}", ecc::verify(id, &m[..2 * f], &h, &sig[..2 * f - 1]).err().unwrap()),
            field(v, "short")
        );
        let mut long = sig.clone();
        long.push(0);
        assert_eq!(std::format!("{:#x}", ecc::verify(id, &m[..2 * f], &h, &long).err().unwrap()), field(v, "long"));
        sig[..f].fill(0);
        assert_eq!(std::format!("{:#x}", ecc::verify(id, &m[..2 * f], &h, &sig).err().unwrap()), field(v, "r0"));
    }
}

#[test]
fn ecdsa_vectors_verify() {
    use digest::Digest;
    let id = |c: &str| match c {
        "P-224" => Id::P224,
        "P-256" => Id::P256,
        "P-384" => Id::P384,
        "P-521" => Id::P521,
        _ => Id::K256,
    };
    for &(c, msg, qx, qy, r, s, pass) in v::ECDSA_SIGVER {
        let i = id(c);
        let f = ecc::field_len(i);
        let msg = unhex(msg);
        let h = match c {
            "P-224" => sha2::Sha224::digest(&msg).to_vec(),
            "P-256" => sha2::Sha256::digest(&msg).to_vec(),
            "P-384" => sha2::Sha384::digest(&msg).to_vec(),
            _ => sha2::Sha512::digest(&msg).to_vec(),
        };
        let pad = |x: &str| {
            let b = unhex(x);
            let mut v = std::vec![0u8; f - b.len().min(f)];
            v.extend_from_slice(&b[b.len().saturating_sub(f)..]);
            v
        };
        let mut q = pad(qx);
        q.extend(pad(qy));
        let mut sig = pad(r);
        sig.extend(pad(s));
        let ok = ecc::point_ok(i, &q) && ecc::verify(i, &q, &h, &sig).is_ok();
        assert_eq!(ok, pass, "{c} {r}");
    }
    for &(c, public, msg, sig, valid) in v::WYCHEPROOF_P1363 {
        let i = id(c);
        let f = ecc::field_len(i);
        let msg = unhex(msg);
        let h = match c {
            "P-384" => sha2::Sha384::digest(&msg).to_vec(),
            "P-521" => sha2::Sha512::digest(&msg).to_vec(),
            _ => sha2::Sha256::digest(&msg).to_vec(),
        };
        let q = &unhex(public)[1..];
        assert_eq!(q.len(), 2 * f);
        let ok = ecc::verify(i, q, &h, &unhex(sig)).is_ok();
        assert_eq!(ok, valid, "{c} {sig}");
    }
}

#[test]
fn ecdh_agreement_reproduces_windows_values() {
    for (pair, a, b, alg_name, curve) in [
        ("p256", "ecdh-p256", "ecdh-p256-b", "ECDH_P256", None),
        ("p384", "ecdh-p384", "ecdh-p384-b", "ECDH_P384", None),
        ("p521", "ecdh-p521", "ecdh-p521-b", "ECDH_P521", None),
        ("secP256k1", "ecdh-secP256k1", "ecdh-secP256k1-b", "ECDH", Some("secP256k1")),
        ("brainpoolP256r1", "ecdh-brainpoolP256r1", "ecdh-brainpoolP256r1-b", "ECDH", Some("brainpoolP256r1")),
        ("curve25519", "ecdh-curve25519", "ecdh-curve25519-b", "ECDH", Some("curve25519")),
        ("nistP192", "ecdh-nistP192", "ecdh-nistP192-b", "ECDH", Some("nistP192")),
    ] {
        let (c, _, ma) = ecc_fixture(a, alg_name, curve);
        let (_, _, mb) = ecc_fixture(b, alg_name, curve);
        let id = MODELLED[c].id;
        let f = ecc::field_len(id);
        let z = ecc::agree(id, &ma[2 * f..], &mb[..2 * f]).unwrap();
        let z2 = ecc::agree(id, &mb[2 * f..], &ma[..2 * f]).unwrap();
        assert_eq!(z, z2);
        // TRUNCATE answers Z reversed (r1 `agree-<curve> raw=`).
        let plan = secret::Plan { how: secret::How::Truncate, out_len: z.len() as u32 };
        let mut raw = std::vec![0u8; z.len()];
        secret::run(&plan, &z, &[], &mut raw);
        assert_eq!(hex(&raw), field(r1(&std::format!("agree-{pair}")), "raw"), "{pair}");
    }
}

#[test]
fn ecdh_vectors() {
    for &(c, qx, qy, d, ux, uy, z) in v::ECC_CDH {
        let id = match c {
            "P-192" => Id::P192,
            "P-224" => Id::P224,
            "P-256" => Id::P256,
            "P-384" => Id::P384,
            _ => Id::P521,
        };
        let f = ecc::field_len(id);
        let pad = |x: &str| {
            let b = unhex(x);
            let mut v = std::vec![0u8; f.saturating_sub(b.len())];
            v.extend_from_slice(&b[b.len().saturating_sub(f)..]);
            v
        };
        let mut peer = pad(qx);
        peer.extend(pad(qy));
        let mut mine = pad(ux);
        mine.extend(pad(uy));
        assert_eq!(ecc::public_of(id, &pad(d)).unwrap(), mine, "{c} {d}");
        assert_eq!(hex(&ecc::agree(id, &pad(d), &peer).unwrap()), hex(&pad(z)), "{c} {d}");
    }
    for (s, u, out) in v::X25519_52 {
        let mut peer = unhex(u);
        peer.extend_from_slice(&[0; 32]);
        assert_eq!(hex(&ecc::agree(Id::X25519, &unhex(s), &peer).unwrap()), *out);
    }
    let (a, ap, b, bp, k) = v::X25519_61;
    assert_eq!(hex(&ecc::public_of(Id::X25519, &unhex(a)).unwrap()[..32]), ap);
    assert_eq!(hex(&ecc::public_of(Id::X25519, &unhex(b)).unwrap()[..32]), bp);
    let mut peer = unhex(bp);
    peer.extend_from_slice(&[0; 32]);
    assert_eq!(hex(&ecc::agree(Id::X25519, &unhex(a), &peer).unwrap()), k);
    for (public, private, shared, result) in v::WYCHEPROOF_X25519 {
        if *result == "invalid" {
            continue;
        }
        let mut peer = unhex(public);
        peer.extend_from_slice(&[0; 32]);
        assert_eq!(hex(&ecc::agree(Id::X25519, &unhex(private), &peer).unwrap()), *shared, "{public}");
    }
}

// ------------------------------------------------------------ BCryptDeriveKey

/// A parameter list of (type, bytes) and the plan's view of it.
struct List {
    items: Vec<(u32, Vec<u8>)>,
}

impl List {
    fn new(items: &[(u32, &[u8])]) -> List {
        List { items: items.iter().map(|(t, b)| (*t, b.to_vec())).collect() }
    }
    fn params(&self) -> Vec<(u32, Param)> {
        self.items
            .iter()
            .enumerate()
            .map(|(i, (t, b))| (*t, Param { cb: b.len() as u32, addr: 0x1000 * (i as u64 + 1) }))
            .collect()
    }
    fn derive(&self, kdf: Kdf, flags: u32, cb: u32, z: &[u8]) -> Result<Vec<u8>, u32> {
        let params = self.params();
        let mut read = |p: Param, i: usize| {
            let k = (p.addr / 0x1000 - 1) as usize;
            let b = &self.items[k].1;
            if 2 * i + 1 < b.len() { u16::from_le_bytes([b[2 * i], b[2 * i + 1]]) } else { 0 }
        };
        let mut int = |p: Param| {
            let k = (p.addr / 0x1000 - 1) as usize;
            u32::from_le_bytes(self.items[k].1[..4].try_into().unwrap())
        };
        let plan = secret::plan(
            kdf,
            &params,
            flags,
            cb == 0,
            cb,
            z.len() as u32,
            HashAlg::Sha256,
            false,
            &mut read,
            &mut int,
        )?;
        let bytes: Vec<(u32, &[u8])> = self.items.iter().map(|(t, b)| (*t, b.as_slice())).collect();
        let mut out = std::vec![0u8; plan.out_len as usize];
        if cb != 0 {
            secret::run(&plan, z, &bytes, &mut out);
        }
        Ok(out)
    }
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(|u| u.to_le_bytes()).collect()
}

#[test]
fn derive_key_outputs_equal_windows() {
    use secret::ty;
    // Z of the p256 fixtures: TRUNCATE's bytes reversed.
    let raw = unhex(field(r1("derive-secret"), "raw"));
    let z: Vec<u8> = raw.iter().rev().copied().collect();
    let out = |key: &str| field(r1(&std::format!("derive-{key}")), "out").to_string();
    let none = List::new(&[]);
    assert_eq!(hex(&none.derive(Kdf::Hash, 0, 64, &z).unwrap()), out("noparams-HASH"));
    assert_eq!(hex(&none.derive(Kdf::Truncate, 0, 64, &z).unwrap()), out("noparams-TRUNCATE"));
    assert_eq!(none.derive(Kdf::Hmac, 0, 64, &z).err(), Some(INVALID_PARAMETER));
    assert_eq!(none.derive(Kdf::Hmac, 0, 0, &z).unwrap().len(), 20);
    assert_eq!(none.derive(Kdf::TlsPrf, 0, 0, &z).unwrap().len(), 48);
    assert_eq!(none.derive(Kdf::Concat, 0, 0, &z).err(), Some(INVALID_PARAMETER));
    assert_eq!(none.derive(Kdf::Hkdf, 0, 0, &z).err(), Some(INVALID_PARAMETER));
    for h in ["SHA1", "SHA256", "SHA384", "SHA512", "MD5", "MD4", "MD2", "SHA3-256"] {
        let l = List::new(&[(ty::HASH_ALGORITHM, &wide(h))]);
        assert_eq!(hex(&l.derive(Kdf::Hash, 0, 64, &z).unwrap()), out(&std::format!("hash-{h}")), "{h}");
    }
    for h in ["AES", "XYZ"] {
        let l = List::new(&[(ty::HASH_ALGORITHM, &wide(h))]);
        assert_eq!(
            std::format!("{:#x}", l.derive(Kdf::Hash, 0, 64, &z).err().unwrap()),
            field(r1(&std::format!("derive-hash-{h}")), "st")
        );
    }
    let pa = List::new(&[
        (ty::HASH_ALGORITHM, &wide("SHA256")),
        (ty::SECRET_PREPEND, b"AB"),
        (ty::SECRET_APPEND, b"CD"),
        (ty::SECRET_PREPEND, b"EF"),
        (ty::SECRET_APPEND, b"GH"),
    ]);
    assert_eq!(hex(&pa.derive(Kdf::Hash, 0, 64, &z).unwrap()), out("hash-prepend-append"));
    let full = pa.derive(Kdf::Hash, 0, 64, &z).unwrap();
    for n in [1usize, 16, 31, 32, 33] {
        assert_eq!(pa.derive(Kdf::Hash, 0, n as u32, &z).unwrap(), full[..n.min(32)]);
    }
    let l = List::new(&[(ty::HASH_ALGORITHM, &wide("SHA256")), (ty::HMAC_KEY, b"key")]);
    assert_eq!(hex(&l.derive(Kdf::Hmac, 0, 64, &z).unwrap()), out("hmac-key"));
    assert_eq!(l.derive(Kdf::Hmac, 1, 64, &z).err(), Some(INVALID_PARAMETER));
    let l = List::new(&[(ty::HASH_ALGORITHM, &wide("SHA256"))]);
    assert_eq!(hex(&l.derive(Kdf::Hmac, 1, 64, &z).unwrap()), out("hmac-secret-as-key"));
    assert_eq!(hex(&l.derive(Kdf::Hash, 1, 32, &z).unwrap()), out("hash-SHA256"));
    let l = List::new(&[
        (ty::HASH_ALGORITHM, &wide("SHA512")),
        (ty::HMAC_KEY, b"key"),
        (ty::SECRET_PREPEND, b"AB"),
        (ty::SECRET_APPEND, b"CD"),
    ]);
    assert_eq!(hex(&l.derive(Kdf::Hmac, 0, 64, &z).unwrap()), out("hmac-sha512-prepend-append"));
    let seed = pattern(64);
    for (t, proto, hash, seed_len, cb) in [
        ("default", None, None, 64usize, 48u32),
        ("tls10", Some(0x0301u32), None, 64, 48),
        ("tls11", Some(0x0302), None, 64, 48),
        ("tls12-sha256", Some(0x0303), Some("SHA256"), 64, 48),
        ("tls12-sha384", Some(0x0303), Some("SHA384"), 64, 48),
        ("tls12-nohash", Some(0x0303), None, 64, 48),
        ("seed32", Some(0x0303), Some("SHA256"), 32, 48),
        ("out100", Some(0x0303), Some("SHA256"), 64, 100),
        ("ssl3", Some(0x0300), None, 64, 48),
        ("ssl2", Some(0x0002), None, 64, 48),
        ("dtls10", Some(0xfeff), None, 64, 48),
        ("dtls12", Some(0xfefd), Some("SHA256"), 64, 48),
    ] {
        let p = proto.map(|v| v.to_le_bytes().to_vec());
        let hw = hash.map(wide);
        let mut items: Vec<(u32, &[u8])> =
            std::vec![(ty::TLS_PRF_LABEL, b"master secret"), (ty::TLS_PRF_SEED, &seed[..seed_len])];
        if let Some(p) = p.as_ref() {
            items.push((ty::TLS_PRF_PROTOCOL, p));
        }
        if let Some(h) = hw.as_ref() {
            items.push((ty::HASH_ALGORITHM, h));
        }
        let l = List::new(&items);
        let line = r1(&std::format!("derive-tlsprf-{t}"));
        match l.derive(Kdf::TlsPrf, 0, cb, &z) {
            Ok(o) => assert_eq!(hex(&o), field(line, "out"), "{t}"),
            Err(e) => assert_eq!(std::format!("{e:#x}"), field(line, "st"), "{t}"),
        }
    }
    let l = List::new(&[(ty::TLS_PRF_SEED, &seed)]);
    assert_eq!(
        std::format!("{:#x}", l.derive(Kdf::TlsPrf, 0, 48, &z).err().unwrap()),
        field(r1("derive-tlsprf-no-label"), "st")
    );
    let l = List::new(&[
        (ty::HASH_ALGORITHM, &wide("SHA256")),
        (ty::ALGORITHMID, b"\x01\x02"),
        (ty::PARTYUINFO, b"UUU"),
        (ty::PARTYVINFO, b"VVVV"),
    ]);
    assert_eq!(hex(&l.derive(Kdf::Concat, 0, 32, &z).unwrap()), out("concat-all"));
}

#[test]
fn derive_key_names_and_arguments() {
    let k = |s: &str| secret::kdf_name(|i| s.encode_utf16().chain([0]).nth(i).unwrap_or(0));
    for (n, want) in [
        ("HASH", Ok(Kdf::Hash)),
        ("HMAC", Ok(Kdf::Hmac)),
        ("TLS_PRF", Ok(Kdf::TlsPrf)),
        ("SP800_56A_CONCAT", Ok(Kdf::Concat)),
        ("TRUNCATE", Ok(Kdf::Truncate)),
        ("HKDF", Ok(Kdf::Hkdf)),
    ] {
        assert_eq!(k(n), want);
    }
    for n in ["hash", "XYZ", "SHA256", "CAPI_KDF", "PBKDF2", "SP800_108_CTR_HMAC", "TLS1_2_KDF", ""] {
        let key =
            if n.is_empty() { "derive-noparams-(empty)".to_string() } else { std::format!("derive-noparams-{n}") };
        assert_eq!(std::format!("{:#x}", k(n).err().unwrap()), field(r1(&key), "st"), "{n}");
    }
    let l = r1("prec-derive");
    assert_eq!(std::format!("{:#x}", secret::args(true, 0, false).err().unwrap()), field(l, "badkdf-nullres"));
    assert_eq!(std::format!("{:#x}", secret::args(false, 2, false).err().unwrap()), field(l, "badkdf-flags"));
    assert_eq!(std::format!("{:#x}", secret::args(true, 0, true).err().unwrap()), field(l, "nullkdf-nullres"));
    assert_eq!(
        std::format!("{:#x}", secret::args(false, 0, true).err().unwrap()),
        field(r1("derive-noparams-null-kdf"), "st")
    );
}

// ------------------------------------------------------------ keys

#[test]
fn generation_lengths_follow_r1() {
    for (key, name, curve) in [
        ("gen-lengths-RSA", "RSA", None),
        ("gen-lengths-RSA_SIGN", "RSA_SIGN", None),
        ("gen-lengths-ECDH_P256", "ECDH_P256", None),
        ("gen-lengths-ECDSA_P384", "ECDSA_P384", None),
        ("gen-lengths-ECDH_P521", "ECDH_P521", None),
        ("gen-lengths-ECDH-no-curve", "ECDH", None),
        ("gen-lengths-ECDSA-no-curve", "ECDSA", None),
        ("gen-lengths-ECDH-nistP256", "ECDH", Some("nistP256")),
    ] {
        let line = r1(key);
        for w in line.split(' ').skip(2) {
            let (len, want) = w.split_once('=').unwrap();
            let got = asym::generate(&handle(name, curve), len.parse().unwrap(), 0).map(|_| 0).unwrap_or_else(|e| e);
            assert_eq!(std::format!("{got:#x}"), want, "{key} {len}");
        }
    }
    let l = r1("gen-args");
    assert_eq!(std::format!("{:#x}", asym::generate(&handle("RSA", None), 1024, 1).err().unwrap()), field(l, "flags1"));
    assert_eq!(
        std::format!("{:#x}", asym::generate(&handle("RSA", None), 1024, 8).err().unwrap()),
        field(l, "rsa-no-key-validation")
    );
    assert_eq!(std::format!("{:#x}", asym::generate(&handle("AES", None), 128, 0).err().unwrap()), field(l, "aes"));
    assert_eq!(
        std::format!("{:#x}", asym::generate(&handle("SHA256", None), 256, 0).err().unwrap()),
        field(l, "sha256")
    );
}

#[test]
fn key_properties_follow_r1() {
    use crate::prop::Prop;
    let show = |k: &asym::Key, p: Prop| -> String {
        match asym::property(k, p, 7) {
            Err(e) => std::format!("st:{e:#x}"),
            Ok(a) => {
                let mut b = std::vec![0u8; a.size() as usize];
                a.write(0, &mut b);
                match a {
                    crate::prop::Answer::Dword(v) => v.to_string(),
                    crate::prop::Answer::Spelled(s, _) => s.to_string(),
                    crate::prop::Answer::Handle(_) => "alg".to_string(),
                    _ => std::format!("len:{}:{}", b.len(), hex(&b)),
                }
            }
        }
    };
    let cases: Vec<(&str, asym::Key)> = std::vec![
        ("props-rsa1024", asym::import(&handle("RSA", None), Blob::RsaFullPrivate, &fixture("rsa1024"), 0).unwrap().0),
        (
            "props-ecdsa-p256",
            asym::import(&handle("ECDSA_P256", None), Blob::EccPrivate, &fixture("ecdsa-p256"), 0).unwrap().0
        ),
        (
            "props-ecdh-p384",
            asym::import(&handle("ECDH_P384", None), Blob::EccPrivate, &fixture("ecdh-p384"), 0).unwrap().0
        ),
        (
            "props-ecdh-secP256k1",
            asym::import(&handle("ECDH", Some("secP256k1")), Blob::EccFullPrivate, &fixture("ecdh-secP256k1"), 0)
                .unwrap()
                .0
        ),
        (
            "props-ecdh-curve25519",
            asym::import(&handle("ECDH", Some("curve25519")), Blob::EccFullPrivate, &fixture("ecdh-curve25519"), 0)
                .unwrap()
                .0
        ),
        (
            "props-ecdsa-nistP192",
            asym::import(&handle("ECDSA", Some("nistP192")), Blob::EccFullPrivate, &fixture("ecdsa-nistP192"), 0)
                .unwrap()
                .0
        ),
    ];
    for (key, k) in cases {
        let line = r1(key);
        for w in line.split(' ').skip(2) {
            let (name, want) = w.split_once('=').unwrap();
            let Some(p) = Prop::from_name(name) else { continue };
            assert_eq!(show(&k, p), want, "{key} {name}");
        }
    }
}
