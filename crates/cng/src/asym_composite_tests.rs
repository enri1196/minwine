//! Host tests of Composite-ML-DSA and Composite-ML-KEM (M9 Task 38 slice 3,
//! `asym::composite`): native run r3's full composite blobs imported and
//! re-exported byte for byte, its private and seed blobs giving its public
//! blobs, its Windows encapsulations (`secret`, and `tampered-secret` of the
//! ciphertext with its first byte flipped) decapsulated, r1 to r3's
//! generation, parameter-set, blob, property, signing and KEM statuses, the
//! composite-sigs -19 ECDSA vectors (`mod draft`), and minwine's own
//! composite signatures ([`minwine_signatures`]: Windows never signs, so
//! these are the fixtures a conformance case gives Windows to verify; the
//! test `fixtures_are_written` puts them in
//! `target/m9/task-38/s3/composite-signatures.txt`).

use crate::asym::composite::{self, Set};
use crate::asym::pq::{self, KemCall};
use crate::asym::{self, Answered, Blob, Family, INVALID_SIGNATURE, Kem, Key, Rng, SetKey, Stage};
use crate::prop::{Answer, Prop};
use crate::status::*;
use crate::tables;
use std::string::{String, ToString};
use std::vec::Vec;

const R1: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r1-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);
const R2: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r2-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);
const R3: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r3-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

fn line(run: &'static str, key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    run.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("no {key}"))
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

fn status<T>(r: Result<T, u32>) -> String {
    std::format!("{:#x}", r.err().unwrap_or(0))
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

fn handle(name: &str) -> crate::state::State {
    crate::state::State::open(tables::alg_index(name).unwrap(), 0)
}

fn alg(s: Set) -> &'static str {
    if s.family() == Family::CompositeMlDsa { "Composite-ML-DSA" } else { "Composite-ML-KEM" }
}

fn import(alg: &str, b: Blob, input: &[u8]) -> Result<(Key, Vec<u8>), u32> {
    asym::import(&handle(alg), b, input, 0)
}

/// The probe's blob types of a set: public, private, seed.
fn types(s: Set) -> [Blob; 3] {
    if s.family() == Family::CompositeMlDsa {
        [Blob::PqDsaPublic, Blob::PqDsaPrivate, Blob::PqDsaSeed]
    } else {
        [Blob::CompMlKemPublic, Blob::CompMlKemPrivate, Blob::CompMlKemSeed]
    }
}

/// The probe's tag of a set (`cmldsa-44-ECDSA-P256-SHA256`, `cmlkem-768-P256`).
fn tag(s: Set) -> String {
    let f = if s.family() == Family::CompositeMlDsa { "cmldsa" } else { "cmlkem" };
    std::format!("{f}-{}", s.name())
}

/// A deterministic source for host tests: SHA-256 of `label` and a counter.
fn test_fill(label: &'static str) -> impl FnMut(&mut [u8]) -> u32 {
    use digest::Digest;
    let mut ctr = 0u64;
    move |dst: &mut [u8]| {
        for chunk in dst.chunks_mut(32) {
            let mut h = sha2::Sha256::new();
            h.update(label.as_bytes());
            h.update(ctr.to_le_bytes());
            ctr += 1;
            chunk.copy_from_slice(&h.finalize()[..chunk.len()]);
        }
        0
    }
}

/// A `ParameterSetName` setter over `name`, `nul` counting the NUL.
fn set_pset(k: &Key, name: &str, nul: bool) -> Result<SetKey, u32> {
    let u: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let cb = 2 * (u.len() - if nul { 0 } else { 1 });
    asym::set_property(
        k,
        Prop::ParameterSetName,
        cb as u32,
        || 0,
        |i| u.get(i).copied().unwrap_or(0xFFFF),
        || Ok(Vec::new()),
    )
}

/// What the probe's `kprop` prints.
fn show(k: &Key, p: Prop) -> String {
    match asym::key_property(k, &[], p, 7) {
        Err(e) => std::format!("st:{e:#x}"),
        Ok(Answered::Fixed(Answer::Dword(v))) => v.to_string(),
        Ok(Answered::Fixed(Answer::Spelled(s, _))) => s.to_string(),
        Ok(other) => std::format!("{other:?}"),
    }
}

/// A generated, finalized key of set `s` from source `label`.
fn generated(s: Set, label: &'static str) -> (Key, Vec<u8>) {
    let k = asym::generate(&handle(alg(s)), 0, 0).unwrap();
    let k = asym::with(k, &set_pset(&k, s.name(), true).unwrap());
    asym::finalize_check(&k, 0).unwrap();
    let mut f = test_fill(label);
    let m = asym::finalize(&k, &mut Rng::new(&mut f)).unwrap();
    (Key { stage: Stage::Private, ..k }, m)
}

/// The blob of `b` printed by r3's `pq3-<tag>` line.
fn r3_blob(s: Set, name: &str) -> Vec<u8> {
    unhex(field(line(R3, &std::format!("pq3-{}", tag(s))), name))
}

// ------------------------------------------------------------ r3's blobs

#[test]
fn r3_blobs_reimport_and_reexport_byte_for_byte() {
    for s in Set::ALL {
        let l = line(R3, &std::format!("pq3-{}", tag(s)));
        for (b, name) in types(s).into_iter().zip(["public", "private", "seed"]) {
            let v = field(l, name);
            if let Some(st) = v.strip_prefix("st:") {
                // Composite-ML-DSA exports no seed.
                let (k, m) = import(alg(s), types(s)[1], &r3_blob(s, "private")).unwrap();
                assert_eq!(status(asym::export(&k, &m, b)), st, "{} {name}", s.name());
                continue;
            }
            let blob = unhex(v);
            assert_eq!(blob.len().to_string(), field(l, &std::format!("{name}-len")));
            let (k, m) = import(alg(s), b, &blob).unwrap_or_else(|e| panic!("{} {name}: {e:#x}", s.name()));
            assert_eq!(field(l, &std::format!("{name}-reimport")), "0x0");
            assert_eq!(composite::Set::of_flags(k.flags), Some(s));
            assert_eq!(hex(&asym::export(&k, &m, b).unwrap()), hex(&blob), "{} {name}", s.name());
            assert_eq!(field(l, &std::format!("{name}-reexport-same")), "yes");
        }
    }
}

#[test]
fn r3_private_and_seed_blobs_give_the_public_blobs() {
    for s in Set::ALL {
        let public = r3_blob(s, "public");
        let private = r3_blob(s, "private");
        let (k, m) = import(alg(s), types(s)[1], &private).unwrap();
        assert_eq!(k.stage, Stage::Private);
        assert_eq!(hex(&asym::export(&k, &m, types(s)[0]).unwrap()), hex(&public), "{}", s.name());
        if s.family() == Family::CompositeMlKem {
            // The IRTF seed expands to the printed private key (LAMPS
            // encoding), which gives the printed public key.
            let (k, m) = import(alg(s), Blob::CompMlKemSeed, &r3_blob(s, "seed")).unwrap();
            assert_eq!(hex(&asym::export(&k, &m, Blob::CompMlKemPrivate).unwrap()), hex(&private), "{}", s.name());
            assert_eq!(hex(&asym::export(&k, &m, Blob::CompMlKemPublic).unwrap()), hex(&public), "{}", s.name());
            // A key imported from the private blob has no seed (ML-KEM's
            // rule, not observed).
            let (k, m) = import(alg(s), Blob::CompMlKemPrivate, &private).unwrap();
            assert_eq!(asym::export(&k, &m, Blob::CompMlKemSeed), Err(NOT_SUPPORTED));
        }
        // A public-only key exports no private blob.
        let (k, m) = import(alg(s), types(s)[0], &public).unwrap();
        assert_eq!(k.stage, Stage::Public);
        assert_eq!(asym::export(&k, &m, types(s)[1]), Err(INVALID_PARAMETER));
    }
}

#[test]
fn r3_windows_secrets_decapsulate_with_its_keys() {
    for s in Set::ALL.into_iter().filter(|s| s.family() == Family::CompositeMlKem) {
        let l = line(R3, &std::format!("pq3-cmlkem-kem-{}", s.name()));
        let ct = unhex(field(l, "ct"));
        let secret = field(l, "secret");
        let mut bad = ct.clone();
        bad[0] ^= 1;
        assert_eq!(ct.len().to_string(), field(l, "ct-res"));
        for b in [Blob::CompMlKemPrivate, Blob::CompMlKemSeed] {
            let (_, m) =
                import(alg(s), b, &r3_blob(s, if b == Blob::CompMlKemSeed { "seed" } else { "private" })).unwrap();
            assert_eq!(hex(&composite::decapsulate(s, &m, &ct).unwrap()), secret, "{} secret", s.name());
            assert_eq!(
                hex(&composite::decapsulate(s, &m, &bad).unwrap()),
                field(l, "tampered-secret"),
                "{} tampered",
                s.name()
            );
        }
    }
}

// ------------------------------------------------------------ KEM operations

#[test]
fn encapsulations_decapsulate_and_follow_r3s_statuses() {
    for s in Set::ALL.into_iter().filter(|s| s.family() == Family::CompositeMlKem) {
        let l = line(R3, &std::format!("pq3-cmlkem-kem-{}", s.name()));
        let (k, m) = generated(s, "kem");
        let kem = Kem::of(&k).unwrap();
        assert_eq!(kem, Kem::Composite(s));
        // The size query, then exact sizes.
        assert_eq!(kem.encapsulate_args(false, false, 0, None, None), Ok(KemCall::Query));
        assert_eq!(field(l, "query"), "0x0");
        assert_eq!(pq::SECRET_LEN.to_string(), field(l, "query-secret"));
        assert_eq!(kem.ciphertext_len().to_string(), field(l, "query-ct"));
        let (ss, cs) = (pq::SECRET_LEN as u32, kem.ciphertext_len() as u32);
        assert_eq!(kem.encapsulate_args(false, false, 0, Some(ss), Some(cs)), Ok(KemCall::Run));
        assert_eq!(status(kem.encapsulate_args(false, false, 0, Some(256), Some(4096))), "0xc0000206");
        let mut f = test_fill("encaps");
        let (ct, secret) = kem.encapsulate(&m, &mut Rng::new(&mut f)).unwrap();
        assert_eq!(ct.len(), s.ciphertext_len());
        assert_eq!(kem.decapsulate_args(k.stage, false, 0, Some(cs), None), Ok(KemCall::Query));
        assert_eq!(field(l, "decaps-query-res"), "32");
        assert_eq!(kem.decapsulate(&m, &ct).unwrap(), secret);
        let mut bad = ct.clone();
        bad[0] ^= 1;
        let rejected = kem.decapsulate(&m, &bad).unwrap();
        assert_ne!(rejected, secret);
        assert_eq!(kem.decapsulate(&m, &ct[..ct.len() - 1]), Err(INVALID_BUFFER_SIZE));
        // A public-only copy encapsulates; it decapsulates nothing.
        let pb = asym::export(&k, &m, Blob::CompMlKemPublic).unwrap();
        let (pk, pm) = import(alg(s), Blob::CompMlKemPublic, &pb).unwrap();
        let (ct2, s2) = kem.encapsulate(&pm, &mut Rng::new(&mut f)).unwrap();
        assert_eq!(field(l, "public-encaps"), "0x0");
        assert_eq!(kem.decapsulate(&m, &ct2).unwrap(), s2);
        assert_eq!(field(l, "public-encaps-same"), "yes");
        assert_eq!(status(kem.decapsulate_args(pk.stage, false, 0, Some(cs), Some(ss))), field(l, "public-decaps"));
        assert_eq!(status(kem.decapsulate(&pm, &ct2)), field(l, "public-decaps"));
        // A traditional ciphertext off the curve (not observed).
        if s.trad() != composite::Trad::X25519 {
            let mut off = ct.clone();
            let n = off.len();
            off[n - 1] ^= 1;
            assert_eq!(kem.decapsulate(&m, &off), Err(INVALID_PARAMETER));
        }
    }
}

// ------------------------------------------------------------ r1 to r3's statuses

#[test]
fn generation_parameter_sets_blobs_and_properties_follow_r1_to_r3() {
    for run in [R1, R2, R3] {
        for a in ["Composite-ML-DSA", "Composite-ML-KEM"] {
            let l = line(run, &std::format!("gen-lengths-{a}"));
            for w in l.split(' ').skip(2) {
                let (bits, want) = w.split_once('=').unwrap();
                assert_eq!(status(asym::generate(&handle(a), bits.parse().unwrap(), 0)), want, "{a} {bits}");
            }
        }
        for (t, a, pset) in [
            ("cmldsa-44-ECDSA-P256-SHA256", "Composite-ML-DSA", "44-ECDSA-P256-SHA256"),
            ("cmldsa-44", "Composite-ML-DSA", "44"),
            ("cmlkem-768-X25519", "Composite-ML-KEM", "768-X25519"),
            ("cmlkem-768", "Composite-ML-KEM", "768"),
        ] {
            let l = line(run, &std::format!("gen-pset-{t}"));
            let mut k = asym::generate(&handle(a), 0, 0).unwrap();
            assert_eq!(field(l, "gen"), "0x0");
            assert_eq!(
                std::format!("st:{}", status(asym::property(&k, Prop::ParameterSetName, 7))),
                field(l, "pset-before")
            );
            let r = set_pset(&k, pset, true);
            assert_eq!(status(r.clone()), field(l, "set"), "{t}");
            assert_eq!(status(set_pset(&k, pset, false)), field(l, "set-no-nul"), "{t}");
            if let Ok(c) = r {
                k = asym::with(k, &c);
            }
            let fin = asym::finalize_check(&k, 0);
            assert_eq!(status(fin), field(l, "fin"), "{t}");
            if fin.is_ok() {
                let mut f = test_fill("pset");
                let m = asym::finalize(&k, &mut Rng::new(&mut f)).unwrap();
                let k = Key { stage: Stage::Private, ..k };
                assert_eq!(show(&k, Prop::ParameterSetName), field(l, "pset"));
                assert_eq!(
                    std::format!("st:{}", status(asym::property(&k, Prop::KeyLength, 7))),
                    field(l, "keylength")
                );
                assert_eq!(status(set_pset(&k, pset, true)), field(l, "set-final"));
                assert!(composite::parts(Set::of_flags(k.flags).unwrap(), &m).is_ok());
            }
        }
        for t in ["mldsa", "mlkem"] {
            let l = line(run, &std::format!("exports-pseudo-composite-{t}"));
            let s = if t == "mldsa" { Set::MlDsa44P256 } else { Set::MlKem768X25519 };
            let (k, _) = generated(s, "pseudo");
            assert_eq!(field(l, "fin"), "0x0");
            assert_eq!(show(&k, Prop::AlgorithmName), field(l, "alg-name"));
        }
        // `composite-*`: the blobs' magics and lengths, no seed for
        // Composite-ML-DSA, no `MLKEMPUBLICBLOB`, every signing call refused,
        // the KEM properties and an encapsulation with buffers too large.
        for s in Set::ALL {
            let f = if s.family() == Family::CompositeMlDsa { "mldsa" } else { "mlkem" };
            let l = line(run, &std::format!("composite-{f}-{}", s.name()));
            let (k, m) = generated(s, "composite");
            for (b, name) in
                types(s).into_iter().zip(["public", "private", "seed"]).chain([(Blob::MlKemPublic, "mlkem-public")])
            {
                let p = std::format!("{name}=");
                let Some(want) = l.split(' ').find_map(|w| w.strip_prefix(p.as_str())) else { continue };
                let got = match asym::export(&k, &m, b) {
                    Ok(e) => std::format!(
                        "magic:{:#x}:cbkey:{}:len:{}",
                        u32::from_le_bytes(e[..4].try_into().unwrap()),
                        u32::from_le_bytes(e[8..12].try_into().unwrap()),
                        e.len()
                    ),
                    Err(e) => std::format!("st:{e:#x}"),
                };
                assert_eq!(got, want, "composite-{f}-{} {name}", s.name());
            }
            assert!(asym::writes_zero_size(&k));
            if s.family() == Family::CompositeMlDsa {
                // The probe signs into a 8192-byte buffer.
                for name in ["sign", "sign-ctx", "sign-prehash"] {
                    assert_eq!(std::format!("{:#x}", composite::sign(s, false, 8192).0), field(l, name));
                }
            } else {
                assert_eq!(show(&k, Prop::KEMSharedSecretLength), field(l, "secret-length"));
                assert_eq!(show(&k, Prop::KEMCiphertextLength), field(l, "ciphertext-length"));
                let kem = Kem::of(&k).unwrap();
                assert_eq!(status(kem.encapsulate_args(false, false, 0, Some(256), Some(4096))), field(l, "encaps"));
            }
        }
    }
    // pq3: the properties.
    for s in Set::ALL {
        let l = line(R3, &std::format!("pq3-{}", tag(s)));
        let (k, _) = generated(s, "pq3");
        assert_eq!(show(&k, Prop::KeyLength), field(l, "keylength"));
        assert_eq!(show(&k, Prop::PublicKeyLength), field(l, "publen"));
        if s.family() == Family::CompositeMlDsa {
            assert_eq!(show(&k, Prop::SignatureLength), field(l, "siglen"));
            assert_eq!(composite::sign(s, true, 0), (SUCCESS, s.signature_len() as u32));
            assert_eq!(composite::sign(s, false, s.signature_len() as u32 - 1), (BUFFER_TOO_SMALL, 0));
        } else {
            assert_eq!(show(&k, Prop::KEMSharedSecretLength), field(l, "secret-length"));
            assert_eq!(show(&k, Prop::KEMCiphertextLength), field(l, "ciphertext-length"));
            assert_eq!(show(&k, Prop::SignatureLength), "st:0xc00000bb");
        }
    }
}

#[test]
fn malformed_composite_blobs_are_refused() {
    let s = Set::MlKem768P256;
    let private = r3_blob(s, "private");
    // Another magic, a short input, another set, cbKey off by one.
    let mut b = private.clone();
    b[0] ^= 1;
    assert_eq!(status(import(alg(s), Blob::CompMlKemPrivate, &b)), "0xc000000d");
    assert_eq!(status(import(alg(s), Blob::CompMlKemPrivate, &private[..11])), "0xc000000d");
    assert_eq!(status(import(alg(s), Blob::CompMlKemPrivate, &private[..private.len() - 1])), "0xc000000d");
    assert_eq!(status(import(alg(s), Blob::CompMlKemPublic, &private)), "0xc000000d");
    assert_eq!(status(import(alg(s), Blob::MlKemPublic, &private)), "0xc00000bb");
    assert_eq!(status(import("Composite-ML-DSA", Blob::CompMlKemPrivate, &private)), "0xc000000d");
    let mut b = private.clone();
    b[12] = b'9';
    assert_eq!(status(import(alg(s), Blob::CompMlKemPrivate, &b)), "0xc00000bb");
    let d = r3_blob(Set::MlDsa44P256, "private");
    let mut b = d.clone();
    b[12] = b'9';
    assert_eq!(status(import("Composite-ML-DSA", Blob::PqDsaPrivate, &b)), "0xc000000d");
    let mut b = private.clone();
    b[8] -= 1;
    assert_eq!(status(import(alg(s), Blob::CompMlKemPrivate, &b[..b.len() - 1])), "0xc0000206");
    // A changed ECPrivateKey header, a zero scalar, a public point off the
    // curve (not observed).
    let at = 12 + 18 + 64;
    let mut b = private.clone();
    b[at + 6] = 0x21;
    assert_eq!(status(import(alg(s), Blob::CompMlKemPrivate, &b)), "0xc000000d");
    let mut b = private.clone();
    b[at + 7..at + 39].fill(0);
    assert_eq!(status(import(alg(s), Blob::CompMlKemPrivate, &b)), "0xc000000d");
    let mut p = r3_blob(s, "public");
    let n = p.len();
    p[n - 1] ^= 1;
    assert_eq!(status(import(alg(s), Blob::CompMlKemPublic, &p)), "0xc000000d");
    let mut p = r3_blob(s, "public");
    p[12 + 18] = 0xFF;
    p[12 + 18 + 1] |= 0x0F;
    assert_eq!(status(import(alg(s), Blob::CompMlKemPublic, &p)), "0xc0000001");
}

// ------------------------------------------------------------ signatures

#[test]
fn der_signatures_round_trip_and_refuse_ber() {
    // r and s below the order (the crate refuses others).
    for rs in [[0u8; 64], [0xC0; 64], [0x7F; 64]] {
        let mut rs = rs;
        rs[31] = 1;
        rs[63] = 1;
        let d = composite::der_signature(&rs);
        assert_eq!(composite::raw_signature(&d, 32).as_deref(), Some(&rs[..]));
    }
    let max = composite::der_signature(&[0xC0; 96]);
    assert_eq!(max.len(), 104);
    // Not minimal, negative, trailing bytes, wrong length.
    assert!(composite::raw_signature(&[0x30, 0x06, 0x02, 0x01, 0x80, 0x02, 0x01, 0x01], 32).is_none());
    assert!(composite::raw_signature(&[0x30, 0x07, 0x02, 0x02, 0x00, 0x01, 0x02, 0x01, 0x01], 32).is_none());
    assert!(composite::raw_signature(&[0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01, 0x00], 32).is_none());
    assert!(composite::raw_signature(&[0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01], 32).is_some());
}

#[test]
fn minwine_composite_signatures_verify_and_changed_ones_do_not() {
    for f in minwine_signatures() {
        let (k, m) = import(alg(f.set), Blob::PqDsaPublic, &f.public_blob).unwrap();
        assert_eq!(k.stage, Stage::Public);
        assert_eq!(composite::verify(f.set, &m, &f.ctx, &f.msg, &f.sig), Ok(()), "{}", f.set.name());
        let mut msg = f.msg.clone();
        msg[0] ^= 1;
        assert_eq!(composite::verify(f.set, &m, &f.ctx, &msg, &f.sig), Err(INVALID_SIGNATURE));
        assert_eq!(composite::verify(f.set, &m, b"other", &f.msg, &f.sig), Err(INVALID_SIGNATURE));
        // The ML-DSA part, then the ECDSA part.
        for at in [5, f.sig.len() - 3] {
            let mut sig = f.sig.clone();
            sig[at] ^= 1;
            assert_eq!(composite::verify(f.set, &m, &f.ctx, &f.msg, &sig), Err(INVALID_SIGNATURE), "{at}");
        }
        let n = f.set.ml().signature_len();
        assert_eq!(composite::verify(f.set, &m, &f.ctx, &f.msg, &f.sig[..n]), Err(INVALID_PARAMETER));
        let long = [f.sig.as_slice(), &[0; 200]].concat();
        assert_eq!(composite::verify(f.set, &m, &f.ctx, &f.msg, &long), Err(INVALID_PARAMETER));
        assert_eq!(composite::verify(f.set, &m, &[0; 256], &f.msg, &f.sig), Err(INVALID_PARAMETER));
    }
}

#[test]
fn draft_vectors_verify_through_minwine() {
    let msg = unhex(draft::M);
    let ctx = unhex(draft::CTX);
    for &(tc, pk, sk, s, sc) in draft::SETS {
        let set = Set::ALL.into_iter().find(|x| tc == std::format!("id-MLDSA{}", x.name())).unwrap();
        let blob = pq::write_blob(composite::magic::DSA_PUBLIC, set.name(), &unhex(pk)).unwrap();
        let (_, m) = import(alg(set), Blob::PqDsaPublic, &blob).unwrap();
        assert_eq!(composite::verify(set, &m, &[], &msg, &unhex(s)), Ok(()), "{tc} s");
        assert_eq!(composite::verify(set, &m, &ctx, &msg, &unhex(sc)), Ok(()), "{tc} sWithContext");
        assert_eq!(composite::verify(set, &m, &[], &msg, &unhex(sc)), Err(INVALID_SIGNATURE), "{tc}");
        // The private key gives the public key and signs verifiably.
        let blob = pq::write_blob(composite::magic::DSA_PRIVATE, set.name(), &unhex(sk)).unwrap();
        let (k, pm) = import(alg(set), Blob::PqDsaPrivate, &blob).unwrap();
        let p = asym::export(&k, &pm, Blob::PqDsaPublic).unwrap();
        assert_eq!(hex(&p[p.len() - set.public_len()..]), pk, "{tc}");
        let mut f = test_fill("draft");
        let sig = composite::sign_message(set, &pm, &ctx, &msg, &mut Rng::new(&mut f)).unwrap();
        assert_eq!(composite::verify(set, &m, &ctx, &msg, &sig), Ok(()), "{tc} minwine");
    }
}

// ------------------------------------------------------------ fixtures for Windows

/// A composite signature made by minwine, for Windows to verify.
#[derive(Clone, Debug)]
pub(crate) struct Fixture {
    pub set: Set,
    /// `PQDSAPUBLICBLOB` (magic `CMPK`) of the signing key.
    pub public_blob: Vec<u8>,
    /// `BCRYPT_PQDSA_PADDING_INFO`'s pbCtx (empty: no padding structure).
    pub ctx: Vec<u8>,
    pub msg: Vec<u8>,
    pub sig: Vec<u8>,
}

/// minwine's composite signatures (composite-sigs -13 to -19, ML-DSA
/// deterministic, ECDSA's nonce from a fixed test source) of every set, over
/// the message `minwine composite fixture` with an empty context and with
/// the context `ctx`, by keys generated from fixed test sources. Windows
/// 26100 should verify each with `BCryptVerifySignature` (flags 0 and no
/// padding for the empty context, `BCRYPT_PAD_PQDSA` with pbCtx for the
/// other); not observed yet.
pub(crate) fn minwine_signatures() -> Vec<Fixture> {
    let mut v = Vec::new();
    for s in Set::ALL.into_iter().filter(|s| s.family() == Family::CompositeMlDsa) {
        let (k, m) = generated(s, s.name());
        let public_blob = asym::export(&k, &m, Blob::PqDsaPublic).unwrap();
        let msg = b"minwine composite fixture".to_vec();
        for ctx in [&b""[..], b"ctx"] {
            let mut f = test_fill("fixture-sign");
            let sig = composite::sign_message(s, &m, ctx, &msg, &mut Rng::new(&mut f)).unwrap();
            v.push(Fixture { set: s, public_blob: public_blob.clone(), ctx: ctx.to_vec(), msg: msg.clone(), sig });
        }
    }
    v
}

#[test]
fn fixtures_are_written() {
    let fx = minwine_signatures();
    // Deterministic: the same twice.
    let again = minwine_signatures();
    assert!(fx.iter().zip(&again).all(|(a, b)| a.sig == b.sig && a.public_blob == b.public_blob));
    let mut out = String::from(
        "# minwine Composite-ML-DSA signatures (draft-ietf-lamps-pq-composite-sigs -13 to -19) for Windows to verify:\n\
         # one line per signature: set, pbCtx (\"-\" for none), message, PQDSAPUBLICBLOB, signature, all hex.\n\
         # Generated by crates/cng/src/asym_composite_tests.rs (minwine_signatures); not observed on Windows.\n",
    );
    for f in &fx {
        let ctx = if f.ctx.is_empty() { "-".to_string() } else { hex(&f.ctx) };
        out.push_str(&std::format!(
            "composite-sig {} ctx={} msg={} public={} sig={}\n",
            f.set.name(),
            ctx,
            hex(&f.msg),
            hex(&f.public_blob),
            hex(&f.sig)
        ));
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/m9/task-38/s3");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("composite-signatures.txt"), out).unwrap();
}

/// The ECDSA sets' test vectors of draft-ietf-lamps-pq-composite-sigs-19
/// Appendix E (SHA-256 of the draft in
/// `target/m9/task-38/s3/drafts/SHA256SUMS`: b4ee0441...44ec83), extracted
/// by `target/m9/task-38/s3/scripts/cmldsa_vectors.py` and written by
/// `vectors-to-rust.py`. Never edit by hand.
#[rustfmt::skip]
mod draft {
    /// `draft-ietf-lamps-pq-composite-sigs-19` Appendix E: the message m and the context string.
    pub const M: &str = "54686520717569636b2062726f776e20666f78206a756d7073206f76657220746865206c617a7920646f672e";
    pub const CTX: &str = "546865206c65746861726769632c20636f6c6f726c65737320646f67207361742062656e656174682074686520656e657267657469632c2073746174696f6e61727920666f782e";
    /// The ECDSA sets: (tcId, pk, sk, s over m, sWithContext over m with CTX).
    pub const SETS: &[(&str, &str, &str, &str, &str)] = &[
        ("id-MLDSA44-ECDSA-P256-SHA256", "d2d4b1c579468af6e97e40f3fef407cb6c1783f5e38a85f168a112383dd346c7048d4dc5210217acf9e60b2c6290a7c17ae793f6da7401d33bbb784ffbd80af99ef51aec03e7d860510d3e004bd5d646b2f3d6f6d74e2904fa1b06e92372aca7e1739e2e200e383a26cc19023da36e3656699ed0d8e26a98252ccf033b6a94e8f0b12adf59eab01c0aaf08d69001fa67bc4fb91b5674704e284150f98de1937c1681e93740ab75e42291123014e6ed8066c971b7a0bed2b39b233250a0e40f0a5cf66c837e9fcc0cfcc4c8d9bb0595ecfc39603e5282ee4adb6423b2df8ac1ac7b8117332941ea2ca2d47f0a62b8a90f7394b6cc0691c22e8ddec8cacca4337b1d1fbe35f74964277c019e7a841442167ffbc508f3f19346eee8870842467fd19387c49acdedeb6a8566cbe9a8fb4657589ac08f0cfe3247f5545e4b4ab610f443cebf187d7b9717b280ffa121acef737476ef1ed3d176c1a71b02fe0dc83a39e3d892f74f9e6ec9f8fcc5e6a49fc361d12764d126130ab66f22f12b2fbd9495348855a4ca743b060222ccc713edec1f36102244a091bfa95f9fb01a85257e2340388937c1add7f396535d9ad2ea9be6074c8177967cac5c3573c3586070b5811ef6278a79ca0821c25ec4959f867bb1e73359eb3c79bf9717bb7c0d6343704d00387418d86209e77db9679c312c2366521e1e4c1b0b2d7141e27478e3d45847fff9a1a120e10f5130bdb501c140893de38c5b398636651c453f4c22246b81680d92d40fd5320dc93989b4681f69ae7a971602ec128d6d78df80bfe7cf8219daa596703c51c061d43a308b6f287ed9c1e82b86cb597623acffa4955a70eb60c08e59454e813211967a06d600a5c374c68c8383087a0fcd2fee35e49b4d520f90a8085ca0eb39f9b46381751b305105448ff2c4670717fbdbf453c064fddec84c0c6dfa1a6ad2b858a35dbc5c8b46170ab3eb1ee6b0cb7390938aa96ebca7970aaaf0d65429df948d7b1a860fe3962c5e6addc8e2ff22f2f61d5782b9569687214886d207e48253afe6fae8c41c902d8b7acf73b8e3d9b3b3d933772170680a54486a7c984bf61feda914937422d2fd20781b82fae766a8a628a7eee5f84b1d9bd5d6bcd0ffa1400a592a1b6ce493fe50f8ed206eb76bfc4c187bc2468e4a8e34cea54796320c6e60ff677b5c805266ceb9844493cea3c92fb4f3c190415037f9c7ddbef60694206633eb92508d3fa5564ac01b05506bbc316241fb70d9add2cd5ea6b9d3dd9a238b7cd36e737ef910326ec1be1f0ad2101fce3ab00d551f215e6098385b17f16789d43a78d1bd198aaa8fc3b6c03604fc26ea925cad3b3420944c556492b0936974c8e73580430cd09c576013061e2179f6caea6735d2cef17293e1e48bc27efdd8d1be031891d1154526551679ddf9fcf322d56421fa28e8f86be6dabe781499f9de1dbb905cd1a6fd9bc13bbf2b4711366a1d9af36757723ecdafa3b6cc1ac69bad0e400f4a39dac50033502d1281b92b3c2c5ec4a24f30b3ad83f4df028c78ce22999bb5789c726e1ee048619ae2a1ffb517f9d901b90e733274d483bbc069d86da5f4ec9e8498dc6fae6b5e86df48df2669461efd867e690aa5dfb27b807cd3c7c2e733e143ef8abee7cf75f6f85b640516ef6601e8c9afd73e4df913014aaa9938b11b5de529eb0164e0e5c6fd3dc1f2ae83e9f697e14320078c7fb5ee5f8adbf515811f0450b10de1515c8381d4c17de21738010559441e8bf5c55766b18be922ee2d8f9030e1948c35f954a21a41e3d86e929b76afc9aa034a3bc4b805567dd27fc858abf4a96b161066c2c7d6df762074341abe6cd304caf258b19db3284bac11b0407ae7e23c3814981fafe126e67d1c983251820a58174157a8edd5ad789d77f750bb1db055d257619c041f49a9d47ce43a22d48db4", "c73679c3fe307c7aa1ea2fbd47e401434005b2d35a5a2734cf641ea2a9cbdec530310201010420b94e7609a7176abafbd4a34fabae42b091e44d9e46e67fca566c2a188a63c65fa00a06082a8648ce3d030107", "2c534dc369f19e41517d27c823a364072029e066699b978029d37ff85d53b56803adea45c95272fd6b1572cb455c88b62ee1e5f0734bcce62af1732ba9a346529b6c7352f9dd025677a0fb168de0726a51a6d511e616a574f3209398bfffea8d383dfd3964f6127c4ef62230c2fd2652ec3575ede4b472553623449b4ef0f24991cc9d6c6a61566d359a0871ee10a477a7259f721c911eae4751cdb399c91887b7f3ecef43938264d11eec21c29189074f2a300ed8c930d0372fb71d85e69ebbf888ee4a582c190af72379888919ef4110fcc4666b4ffbf0690ee65f8b754059b3d03b96f4d881464c98f039ffbf5061b56e2ed2de05ae70c4003d181445b68081939b4de8ae330471db408f33a1210d7168b88badcf0a36f964556b5abd87629af35aefc81147b4ffa4b2fad7dc129c429184a28f150674d84c79531c4f81568cd362c30b6f746aa16b0acfe97cbf4bf5f6adf011463680861409f9894dfc62375375d321df3ea40b71ce9123311bfa6149124fbaef1ff09d4bdbe3c270c69f134a5ff0e5aea04774b912b3744a0d15736f649b5af5083fa0b0de40789779f2cc49d1e30ab829d13974e7e5c23aa84a7e78bde394925b770f8ec31e9e0116ad43f00dab37db2d3b4da3e11188ef88c000031772efe2cc70552f9849d552b3e731465a6a5cb2db1942b7b8b114f0d268bc9963274fb9f8f00742f12658d9e18cbb992a14565dbf4a084263585214f2129a41ce9a625ab174e4fbd6a8f9cdeaa34a2929290115d163f7ab511aa0b2f065ea89e89b37df6a53639a078a2e9eeff1fa4261ab3a1e48ea4b8c01f6bec5d8dfad3fdbaf9d1b04cfae26fd32bbb2441ec8095781739568ded72c2ce1f6fd482a68a6e469db3254213160f0f42865547860d9c33748b1de750c04c54ea32bd83f62f9acf1739bb8056c0494c1e708995260769249e23793db5f5c535d9bb38d88ab66d383631d4bb4fd785bc19fdbb17cf3d5210713ebe7a5a2d898dbcf77b9d94bd41437c18c1a0178af4a8383ecebef1d489d6a9de188475b0c62457ebe111b3b7ae772fe6d2973671fe7b94caf1da9867447910e05c0386a3b034d20c6fb9db00a47dc6eac4f089b3e2e52d4d2ca4499171cc7b0f7b7dceaf19b470c1d6751490baeb2bb787a28d94379b5d4e8ac9e0b690d61af55cd6d4fd08d23909ec5e197baa7de4b30aabf6019a205e6be44c6206f2b075370a621118ffedbea01818b2841d81bf13b54035cabdc55660abdad881587a2b8f0c90b491dd10b5ce5f3671dd56594ac7dd490df3def46f4a240dd643bad9e85375337d90f73bec72c6faf745ce66ad5f1f649b537054103ca88327737b46a76cfbbe342366360ed5718c71f83dac2919d11917bc93d927342f6c11851b6a1efba3db9bfcf5bf57137c17fdce3afdadc8cae2efb13dc782e7d08624d32fb7b5fb0a07a7186493b41afe60980420b2035b9646a0af01658d5c0c7074484d765b01f31c9ec57e20e0baf97f86cb979e6e4f8ef7f581fcee18b3a4bbc8286f243be70dc11d7e45651b8d9b8f1794b0c91c98d5c40375178b7de871234031a89747b5b234f2d054400f219061ab9e39361ad13f52b9ac23cc2e073724e139219a341b59705d4901e4bcb34dfdf79be1258b313f25a2a7ceeca95b0af00b9868603ea39285d5629b9b99453c8919c9349d833f283ee6ab4e4d2632c2a388d3409c1c42edac6f774231dc4cde7e80d0bb555c8b32f3eb179acf03ac8c2003893401218cdfa0ec6c407bd531f91c4ae9fa4d5009d2f0ed858dd7f07ad00d094595563080eb75081c9c8f1176a4d8a7a76996bb235177029c2229f47052244109c09c8deb079fde5fb5cc76ebe99913b9163c892e16a3a4db809240ce25fa552e8e17d1e87052da76bb62151f1dfc59fb6e1827a597dd40a19847157a0299f560ed945ca8f63cc3565997303c505b58aac6f14c09de9e943f55f2b5b1128127e8bfdeb1862386b26a6fe8f513b6dfab610665f7863920380a1111553cb9d1609facf819833051fa022328b08988521cb06c14b1c4bd30b13a321077139de826e71ae3571187f05cbd89ba7b57ae7671447d0b2bb9492713b29e4852dd06e8d86a78b0a48c66e2070662b7e8f1690a6c4a527b937b8a3d1801e7627341a7b17ba770eb3df21537ad37796da6dc175b48ab98c6ee195678caa10e24843e13cc2008c7479f05ff867843c9a008f844d0f06ac6f8a8b3636df746369246484e4a3b7d75ba888f7f38d76a3c218b66bbc95d86791adec70ade91d32e3bf71a76d4a46bd2bd3778b9989becafdf0b78ecdc6ff3a8fe5cc2940ee3c72c1221fc9845b82968b82768f6183679f69968cfb765d2a5b3f1f16e426c1a456611fe3a5301da75457b3dda22f0b003d9221e8d7bbcfae43a91187a13ae60882ac9890da0bc2755f15067e5d5f00ad1c17a20149a483b60c990717635d1dc3c49ad3d03ce60479ada86f253811c6c01501dc54b603d2063efabe0c1971c045718b56bbbbfebfae978af7468690eb57ea73643d2e711afea96ef44e8b22472b07b25c3ef6b753b1ee8c5d88b0dc99dbb01d33dfc1e898b904090cb5c4c878e6f51720c5cf5bc150065af2d11e7b17023165e2e185c3ae44c6d045a04dafd69505ad7c3dea74f47257afa46b397de93197f6169cb82a7aba3507f6567f469e1459ede302d8733b5fc42337226bc320aead6b32f71b0ba36f5a4f403ac19e2e4c172b0086107e36d1b747c16b17eec4e6560487c2084cb7c0d7992817865a621b1181532ec4af690bdb048608fb737e38942d71b406e5e660d63470b7f8f65db6b4b932e83bc2176a1d89112b3352e787715f2d53a3ef94311216001d5f21770598982deeca5c66640045f81302630a0d6b62ebe77fbc1ab3fa11e854f526ba32806b31755ec7570481c1cf36be1f67e0542631966f94aa4f9fd6020b5e6887f83af29e65adee6b5fbb22c7e35a5219fcb83004ed113b2edd20345f3ab4a414db200aaa8519f6ccd2be9fbae91c1a56d5a0823ca2b1d7d593a31f85c6946372b9cd65eb340d563000011d9aa4210fdd41714b96897517d345d3621f697148714617ae8c278376f7e65acc3275614015982e4472c1e37e3a4eeed0388af04f363cf0696ec4a870b51033f0527e2cf4b9c7943588c2931af4b59614b8df8c0196b4d52823d8e895afdc06ae20bfbe90f1c1c7e515d9d7370346384da8f6394700f8dc7989c797abf26a7254eb760369313aca43e9115d52e3a6ac6f13f29ef27e6bf8dc8a1fc124e10a282c333c5a797aaddff2f41c222c3b45464a6d6f8e919399b1c0f1f4ff1e253464789095a0acbbbee6f43c435c5d788892a2b0c6c8c9f2f3fa000000000000000000000000000000000000000000000c1e2b3a3044022060de1e100e0ae32775bc6715895a2904aa959a043c03340da1817f844e6505c1022034d567287afb29f16311919fa48a57c3c7558a4ec542104c69ec35afd79bbf58", "55963bb53af4f4607767b0e8c5a1097c52c0fc4c2717cf54e96394fae346e65d4e36236cd5e153114fbcb6815a8b1161eaec9bf1d08db2704f37b1ce4a823102aed6d762d5a112592c8195b2778ab8915b893de9a4847938e2e3248615ba590f7d9569a8fad8219091d5d939afbe789a13ff23eee3b0d48c36331a7b988d2b14041083702e7dbd5070ab0e4f487e2599189c82b066b04e971ef04e338fac77fc95809d784fca07e5a7020f908fc10cb63d26c04d4e535d2452761a709823dea65a5f8f9d79178180d7baa958440c546e2e90fe6b2acc58cab195618beabe852cce9e86bf8cf2619ed8cfe99ae3e324713c4adcd93824616f27cb4688cf4afe0f8825b33206e52245cf73e8885635d9c3248c304bc60e6b06f2c06a0f320372cc56a4f17989b8c6699fa3d67b53cde8ed72697a2d9fc1810633855e9ee04f67a57bda99fc58c85d9d477f686d379f0d146e11ab4c416732161ac7c98bd62b0abe658a6b0d0441ba74b3b1982f618d0310e84f5c5a0ab85987b85c323e9c33a21a94896ea236b7ef6d2adf6c5e51e027ba9987a9588032fe032646a58a71d5e133faa31bbf8819c1584a04722c3097ebee42273dab0ae6f08ccade2fc61e1283d4b496293c4f3002eab5d4752f6eedb60b6c07caacea9178be85cfed67027b10cbce85daca47fdcf9fc7f57b523ed397d3fafd9472c8d71b046f7ec26e1a5d615245b87a11524f71d86f86505b7ec30acce0bd5839fa5aff163bd06fe3f1ea3f33b87e95a5b37f7a5a920ba3ef2a25670c831b0eac99039738050f3419224e5f5676d2b019eca2bceadafed1689f120ae6892185434d3b48b6ebc460b46964f5a7a3c55d8099a543e942163f2460d8b6e1238a5bb8a3b7f8f37ea3e60dbaa0caf823592559d31f699a7255808d42a097b55f817a45f1cc40a076f22f355dc18a717e0193c43466c73ef035e0e724cd6de900fb9357ce5c243d3121526d3672ce08425f9f1c8737096ef643c1b61f7af5d5e9dca0a57de3f09cd7e23b4be13a546a680bc71fa08c375c79620f5b596a1e2e1833ba7e32defa1255bdf9b80605fa38495f8458e594b96de1b46383e4a322debf9a44f0f11eabbfd06d96a2c138f34e9349f424f0d77fa7b155bfcd6493f69d1546057da7591741246658660d5088bab133e9cc90091ce2670bd6fb590762b189bdc3bc014c69c725b51b93f6aae7524cf45cd7b48cbf6957989f60a9ebffa817480cb5885e93e645f618d73523cf26f5678a30e8f6d5be69f896fb54b509fba24a5fbaa2568a857eedc4c5f306a064ad37eabfa935bc626fadfba25931a92963774d3ba9de349fc4516a77b1daadcd3fe86dc4d38482b2037efa6a5774b6dbdaf8fedb854f5520ce19a107ab4ea268659281d9146bb50cf2bbe6ccce14aae8fb2c35d5b2bdedeb46fb453d0cbe48f4c0336da3bfaa3669106355bc3e4d3386af9cd1da00cadac122cf9877f5fd15697faf4e4628b3e1ad122592c8b67c9181bc61203f5a06cb19878b306e7b9eb04d087b0bf1b3926cb1218126c9122fa4131736a19d910c21215df2ebc672913aa6fa6fef93c9dcd7a43f43311d130ada6c75f071968fa78e6fd7e4e4d5f0be8e7828f545bdb51927a95e3613d56cad29973efd894b4b84b02c34cc017c7ceba1ea90624427b3f55a6c0bc8dac0bc3e45a379dcb2b02db2b5dcc1586a46b5940ebd9bd201aa52d694b200b21e72c8b310601dc7fada1ed76d59e86750b3a202418a1e6c6407bd657cedbebcd38fa159aeb77def1f210a1b8770d986918f12c1aff70e80fb9f975c68c0daffae31ba0baba99ed218c965e149c594eb81afe3034511a0923507bdd357cc634652f096f07f981f2d9cf2a4c6a9bec98718a55caa337507c9e0ea6b4f689b16db6a876d0d2a42ebcbefbea32c660af243ccacc73c6dae88bb8250f413c2bb9be62d45480aa2c3eaa1d8ddb1b979c06800f844757d3d10d15725995f96f54c87d218fd1e7034cf081c7c3146a09f6124df5ffb3957ecdbdc1b0ab642df0bcda7a783c6e4ed33700ac52f37c21a5520e749356a78fc8e24e8f1a07ec123015128d81ca1e5c37cd0433ecda826b0295ed1363ca0aee270a57620238cf8947ad289ca31a8d7e0fb42c20e0d381844caf546c1dc75783a670077000ed511b1b28163e0f685e7e1cbcdf3ced2a9cf988c5d2dfebda8eec60603bd0a6fc0a94c43483cc8314091a4c2159475883f2a7bfb0858b93204839a1986f45441b6933ce386a13103205b6d3add104e861188481115137c9a9b682f03ce09f13a7aaebdb9bc0b44195b4dbfb5a943c2636bd1f031f329b1e6b4eb2108263e3603162083d814b7b02a40d5c52238c47cf430c396274e3d37c97b297f8e5e6a93798800793e463350751952e6b75eddfde887d09212e0f8c950966ce55a504a1bf2009c2361fd3c3295ea990b2e953de8a46e6545f850d4d6f5a7457e7ea19fb3658454f5d59026983c62d4183e3431a19248cec40ff6dd66acd503dc69a44241d44ee21d2fed4f39172fb6978116c3db110fd4de6f6a5d33ad7767bd39d536bcab14fcad34029a2370fb3d76c8f95b98934f54486ec729e69bae66795715a0816a499d333a4f2fdc601d0c0ce912f0d151ad5b5b04e54f0b910de42b3a73d3332b0c169b3258c449e151c4d31d5594f01a4ac2d2e379b6a1f3c461d8d7e2062e32ee1733cebcfad7fbc79cd112aaa1ce52fdf4ceedec67269c11f6796055346cf2712a3f1ee23cac886c6fbcb35bd6888b0ecc6793ea38e4e17cf53a9eb9854a2fb7eb52e9a3a280dff068832b7973862d8a555c0419f27a28dbc676fcb5b8b4e2a5204f58d012584d55bf69f5c3a4816c99065dbd26ff2c68bce850d6e61af3eceb56b67a096e9642db0e1b97f9fcaf14b78c4428069027229e60116ddf9c7f633769f81c917cbb1c3973e7155a95dbff87052716e6005509ea1fcf2bf65117a20f4d3057c41e0f6657bbf855ee421f35524999af0ab4fd894f55d549ec96d8b4b4ee8858b01208492d51e2ff8c0e67cffcc1dab2a5c8dfccd9b35a991abce2168917d4118029dbf144ef90af7f5a284dff0b3a57aa7c140931f06ff840895391a312f9e0379f515e7c222402eb4fb1d492aee3f3ced61fa20d9acf4bf13cd2208c9eb52df42269cd1669ec5ad043c5b75be385f6ac3f5a881402b9e20a79d57ef8b7739d082a3c93ef24fb4c7af15c11405236a72092daba7740fef9040db9fefc5f12157af4e01cc859b970cfb4b6e5f1c8db25b3bb474883093b3e0c03060f2a2c323536637e95a7afb2f1f20206070810494c525661666b79828c9ec7cfd0ef222536495e6a6e707581ae000106081b1c284f6d74777b94969ea7cad1e4f70000000000000000000000000010242f43304502204d83344c386eecb1a14178ef4b9c606c5928c7f72b805ab5a74f73e19ecab768022100cb4b2e426cf9df20324e5521b2a75597dd55afb5bfd4c3b46c259eb6022ec985"),
        ("id-MLDSA65-ECDSA-P256-SHA512", "ad94f20981495292c5d759bef7faa40bbf030157336926e10dd12095772f14160627d4545486727fac72d58c3d43ad9d20cc23627db00f8a7e1dea2707cf1c04498177fb0564f5ba2db2bf6116a9e2ce4c948b44bdc4399363921249e3295c06ca414369382b4b982ce62e424b27dd0ab827e5af3361c56f4cff91e0a783a6e11dd66e2ce624222dadc0b7307682e53613c28c4445a98fec56c75d38a592820689867a9175dcc7b646ae6a37b37e6e139fe92412f1634876f9d3a2d118064c6ca412914bccd94885817031fc72f129422ceb47499d93cb63aca450149e5ddec01d7ee5b151310a6ba304789d658f5233a84e5339b39ec29a2d54263913d8313142df4d44ae6a547a3e04abe98353f227ca3ca1ea3d62b4b4385a1279c271d880cf4640d217aeace7a6c9eed1ce3cb03c182ad15048356d8c436268cca188cbdf0d94192d94b4f0023d3a3ecbb8e688216d4e690c4c167cef3d9674837d991825f6a0a2b18275ee78912a66526e524932583d0927615f5502f0e600b7d88e60b17e94c8fe1f1b7955888b19cb1d87260e8c274a9fca8e109366a9a4c171eb1c5b296c90a1e8fdc283e3939e0150bbecf23f72b7813862fd5aeec59b7a7846c695841e18423a59802c4b3d5ef92499c0e1179eb42190b751e35f67659ac65785d598e5bae406a9d02f1a3b05777af9f1688ce61d0d0dce37203fad97020911dd2bf6d99282511b81545f90bc062334d212956db1d3292a9507b7edf38d019035097fe6d093fc0072422708f37e8d6ad7be2affe2b03a9a48815020249b68f77ad43a4612dc36244c4caa0cdc51997770498ed0cb8083a9179b7d3a22ad00b62545ed0a9c1dd94dd3e9288e56334737bb405f91da8fc76c75039a05dfd8ebc3a81f733332abacaf0f85436d52a98ab14542f4ba1904da04bb37da4bdcc132cf21cb76b332ad651b7da0a1fd1513b6a5a15e627267d4e2f844ea677efad5014c8a9ef78805bae020a4baa14ce74b23ad34bcd3ca66e03a55a7b38b30f0922410b43581975f76660ea0de3b3caab36fa56b787e9c35bf0455c8a1ce275fc2b571ae81ec9eff3bbdc063b6d9e595efbeb6ba8a446aa45e2bd3255604c5d4c023b7b1ba7d6e5d1f33835c1a736d74a6044da788c65387ed44c363302c4cf98b28b1f06bb82a783fc85bdfbfa6873d2f52d902232a0058a6a20a19efe1c98b10d579080398c0cdbdeb47ca70f2a29966f35da784d1a0b89b710d7592e63f3d21c74fb1f62716d7d55e83520343fd6f6b4f7def46add764e17d40070b8efeb9c951cd059a6e7a83dba82399edf2cdecd5f2414f1eba55d5cbe8a0e5029205d58d7b19d93a23de46b36517ee243fc4fff74922a84ec51f7aafe1fe61e665c73535f97195a17a28df52b5018ff9428245f7305b1f6365308de18aa976bd2229e347f1882126c536e8a454a558e9b768d16a77c6d7552247ee928e7a922bc0f6c2747efd292759ea2cbf819cc65618586867b6680cd5f542d0278c794b61ce06f9b4556e6eae4eb0ed79acb5742ae82044b0e5e5758f4712e3378b75f7cb754e5eba4c99038ea77ca891ed1c76b571937497d9dcdca3fc32b44881fff1fe14a4c62fa9cf91c72d8bfb2ec27e43bc8180b3a7cfcd440d747fb7db553ff47aa11e94297b436a32b04537701647b7a3c32628afbeaa607b01e8de5ab73ebc407904e8dd0c345cfbfe054c878b091ae13b83eb85204e934109a0517b70ace5890e917bfc8bf55f82d37489fb8f10fe6ef9bab6053d4a1fe472c8227ac28dfb808474483093a485f9018bf97b3175c8795f259a6ed1b67f590ad8da3feb05c46b793b9b1b561a5952b835ad65f7a173148420d1350a32fe91f92bc2662b6be59452a22230a750cc44987e63bf123a575a11c7e414697c85bb973e20eb83b293f7e5e845974e745805769d8b89e683c445b7fb43aed71506ab897626055e0960e16b878ba7448be0d7bb7c15e4a26d0d4c39b8e3a9b568641fac269af0c93c7aa3571fb404881e541602bcc3e9cc5068d9a74c50e466630abe9c66a27da3d12197117452ba69f75a99246fd3cf52281aca78e7bdbeb8dc1c55cbf4c737dea2a7885644718e7500481ac49b73fe61a7604a093ee112d2e541934c2334741ec41ac9aae5a6bc7ed17ceea2e3ea43a46e7692a75cba9afab4fd2389213f90350f15837a31fcd978bf7a300d762f65a09bffad33d1abb46bfa2bbfc28fa37fe3a270567c6d956bf7d8a0bec063603c5a887a9c5b73f771889a2cb153c009f395921db90925991370e06d96771479f14d9a7ea7894e2383afb8f6e7777f352b0bf9368549bee25893ed96b19a90df6ed38b0310e440fbd4dd44f3190eebcfdf683ac09a449861c6b62b33bb019d47284b5c6d7708e924a1ab9f5fe97c113ebb213a29476591702e3ec1fe54954fb2677dcd7a1fcf6e688e86682465f3a0fac6f654d9aa8c0153bced83fff383d7d53ce88d1dfa295de3aa005747f1c2a9ee07dd29964f4c26f1ec775feea237cbea6648945e8a9ec455eaaa0deeb1f9340bbeddc4d7e4a8e3ed369337f1f75b7a2a79fb0ce1f6ca9d734eb904830650cd4e56bb676aa8acd49a943db74766cc4c112439eecdea283f1e3b414e2d9fbf94d0588954ea92c03ecc00639c9626d6b545d565f57732b038e590454c1a316f061a431e3e1a16bc6a1ec51d3a5ab9ac6853f35b3e4ad32554d25b4ed2d0d734087824a3c4cfb7cacd7c51b66e69e40498824439f3da0225096afe049e8e6db7273c7be13cfa1dfb1daefb7dad843ee35aee5bf9e27efa148821f220442cb49a665326a465a8b806ab58c6fad546b496", "6ec75c5aeb0b9b214dba608aafde387bc8be031a465dd760c7d7c7ebd628e3da30310201010420984397bcc439c060ef5109cce70b96dd735a33d0ee53a17ab997a9cce46acaaba00a06082a8648ce3d030107", "6767174a6c9e63e2c1eac618ddf3ca6118e18ac6ddae33d7a5d5a76cba41f6f0b2a8d9c70ef39adbf80bf85a46723e94fe30a68fe49f20d90044cf6ad7da1bfc03bdff3c2de2d197d2ba0ad4d6b87fbb554925c5d196b1e4eb2c048422cc2ac94a295ac386033dd044bf57d50708596e0ea701b9e75e4a3d4496fa280958e370064ba9ddd0b78c4e3887d98f9430ef97776603cc79393dd0250e1c5a8398bd618fe83be9b13eb6047352a17ff0110c9262bd1819a92fc3b1d281fa7e9ae058a1a592da58d8abac84210288ccd88bfb60b9be0e2ad0e286e121bc28f71b7bef99d8195970b0af8bdbe878b9789d6100a1540f2e177495127643976c6eda1251936e20b89b04dd8ef8808290bc825384f6f005c3dc15d0255a31a0bedd0cde54e988d6f60651144fe0a0899646f1e0b1c038610cf5e8eef050e8ceb4e5c7d2269cdce655666d779df6c848198878c6bfea15e66ba71ab4d474ba1c808c6384e00c044b2212a3d88b09c2cbc886d0e43f1eb8086891c21d4334c71c804478515665d7c0def150e57717394327017bf646f49e88bc1bac3aa4bc6854ff9feeb16333deebc5cafb6464de9a700b7df274390deab4e424d7dc09d328fe55079a9b69ca79125a8df4433d6f8c494265e4b6b67e8740e8baf35541d7f200c62bfe5224010523e6aa5731b16d69c35e82ed5ce92d932e2fa9dfb20b49ae3bf099d89b06fbea3d18c7d36ef238f4a20f5ee9a375a404910cd2a97bbc089ce59d88714a28fd2ff03a562eb5beaca0486958498feba63f8ab7600b06d3d4076f8d38d1c4d415ea11568f99c93247e15826dd002a91a4f629410527f67e8555b713c9dc2bfd16de0f2ca64eedae55ccbc451ab758ccf55543e32e1101b283c12a7c555a6cde1366e8f46f04aac53ae7a805a425249beaaa18224015c08325397720b26c801e663fa6fa780be75deb99d57e7513e512edc44f6c9b53113b062bb814072033cab2b2b86c97fde5cc9e3234a246d205443407b276e6ee36b05b34b95b149683cf49043e8cca0f3b815888e3757932a88a4d6de14e3c2633f73a24c40ee3c2606c0d6a29b39f412394227429a5729a48615bdeb7389875a1d5b17935d8df7a48eb309db0bdbcb097c7071d84f85f61be11abab6346d235675714278db78f687897b0a4d3d6e959646b438a4e3345335072043006fcbf1986abb250ef84a833eb84c6a2c939021c579d4807cbe0bbb692847cacfb1bfcd68f60b8f3d38339d1626f5c452627bbdc9f830a62199cce36f0a29e0261d94dfaa04acef0d36817efefd49ab6543cbdae22ca826a5e08a2f9b3dfd39cef76c6d13ebb80f040af24dd97f935e7d482613caf829ebb38b5292938d9fa67baa7f83593c09a729f295718418d1a6f5f70fed5e26cc0ea719b950a5d21bec5dfca74d3f473fd87a53308c3d6797cfc4374ec16b5caeb9124d1712e6ff03b3b5d6174a9c8142aba22b3c4aaddcaa645431d0682375cdc76bf9054b5eb208fc576f5b449c9ba4bd0990098a8de50fa0cf479810589deac85114a3eea322f783caf8bb259f8f218f0086fc914ecbbfdc75273447db400fe0d222b41c41e080be4e34874c1e7d7143dc81a4f03c91a483faf960952e5bad53df4a5e411979aae0cf6e293ca3cae080c45643ff16a22a369875bd3b2666979fe3128309687b7e0326ccf3eb139d64fd4e94847282fcf693982879f3e5fba063b2736738fa2d8b8b9816aaa3ae2f850f6ac399885ee996cbb7f960cbda8518e6e917d5cf206dff33608598ba5d68bc128cf5c01c193576082e988a5b5e4bc345351eb73b731b51745bf3b54be1d5ac5e6fab318f4334a8f9ac4794288395b203c8058ce28ebf5696fd8bfb30b145f562de1164cb64467f2973b3b5df4f810f49156eaee3fda8183c64fd81b5f4232ea98eba437c0643eba76dc46daf011cfc077263627b435bd3fa141c03e0c0f65ab85c3c100a1bdf0aa81b4ef32c5ff9575e9387970d84a6bc789ceb71d51d1040bdc16af07191cdfec77da846aa083eb3644b1c815f4b6b4da4a078c666585b7b7e7933311f4e9bd676018f600d5882449e62359b31cd2b9b1c9762f4eae5aac6a6191fd58c93e6cf3104d53f5755a23e3305d917d6fe87e1d8076cacf168aaacb8488656bdd28b53258b466e4aa8aca2bdce0b099f938de59fbe2238418c0d77b8b35b4c1926a347fc2f5e4cbd87e14b1b90d7e875e2438003e860aace5b92586d6f9c979ac01ba43fefabb505031e3c9bab787ae33a18050f538520bbb198d78bd88326dde36a45d81afe4ddd10da80110d872ebb81d427e95a3485eff2e7bcea683aa1e34dd544584fbb8fa3e006760cc316c5b9d18c3a742ddbb9aa16ba2bf14b8f6feb992522500855e427e8a13c25d31b5236efefb3a8265548e6de1caa400b9aab6eb42758b9c2b892aa8e34973ffc075867ceada0b0e98a4aeec844f808404b09f0d7d63172fbd055da594a6bd876011ec1624f611315cbccaabff31dde88ac979fdacdbe547e07792b59372725b6e2aa077a905a8be6a4eeb3dc012d9a87d9bfd9ac61d3b5c89dc7adf6ab042d294d6c0527e012a3c79270cf6a63ef9bf13a674f555925454055ff16a2c4a1499533376147b805a651ee5ae6ba6a1948e4f329a92c2bf6f260f58cbb7bedd4456e25ef49357bc94f3a3460efe79a96ce2eb2e6045246bbbb433669b4cbd9659df57c09badc17ffec2e4cef921e95f277eeb174027645a0cfba1ce94943e7ac9a9ba4d7f787457614fbb86b3f7032b9e81b269b098ffbb7efcbb5df8752766d534f8ab8e5fa9bc38e22d53c8ff59a11968d24ffc1ba6595b71c9f41234b1b8ceb3f6b529e2a85788a61bfe651d1fadcd3da42562643a563c5568b9782c9d9105d8b776bbc9e738145d4890d68acb0fff07ef9ade61309eb6f5147b4d5b8f0a6192b96993e1138cb3bb9426ec50a9436d609ced3ed3cadc4833f54c0ff63c1f49df0e1317f021f0c85cb5af31f0c229cef8660418302a76a7b8c776a15d617040e0765363c22124840af9673d2e4fceb9c49f08c3c71a2021af872bf5820fe528464943f034286088be266a57f8e1926233d272dac0357cf01a27e97c647958a34e9866ba54482f67110c3f886e0160057d6b47966e2580b844fb49cb05046a92e69bd9fc5071133b57c4311b7a13b25b3d32992ab4fd1b4189c4a9432952c3ddd452368f699d1d0a046e7d1bff3905ce233f0629846b09cd78a0ad62ddb4fe615298241ac997b2c179e75c55207ee196e84a9b725a02f1412f261261ba99a449e474ca7f6660244225130162348ea15c96da2042eda37843979680bd3c21cf8dc17c2578382cdda820826b5b3e6102c4e1db42f92b7bc0ca439da30c1352107a68173251cc21b3651f7ed58c8384bea3425c710bd0c917ee941e9adc8b5c294a90fc5b0786a73c1f673d2dd877db768dc36b49caacc5fb7389a2859eb6fa7bf5b67397d2db6601519f1aaee0cf3228e9c5c456560c0019855b01e504fc7836e7d1ebd82398a591518a04a0bf25777b798a28880577a93577705f6b25d20a781e1efc1dc12809955a64404bbf169beaba1226e2b9bbf78ff0a6938d91f8499182903617c30e93e2e0e089ede517e441aeecc369bf376580e109e606af7c262d8ac6c5ffb03be4704d0ac478bcaafd93a83e0a441a58027cb4db3f22b4a3f4db098ed8c0384d12d4cf5cef768d33569a8919c2243c93ab6b66d845aadfc450990e08c30e6ce337c8ec9078dbbbc6fc73198ec07e65bb9320868bed478df9870ce703455e0af3f3b0a7619ba4300d027dce81ee6614f4baa99608b21cedf95e5f739c0ae5254f60ef94e90d60858f4f10a3b47cdf6753a06fcc1b4da5b03e932b65841af436920e896cfa13e913a86b20940a3c3dd3a5ce51e3d5432af5d207fe7e86fbdeaa7c1a02047e0cf7b50e7ebdfcd32471822a76364df9e7b73c1f696a8be8630482a03f15062ec7b82c0760c64f512e7c94ee90cb93452f2207d9668a41d506bab19cedda76ee01800464c9036e894ca44db7e2baeee4c804dae843090742943ddc089830cd2af76eddbe2180a5dddc307c32a9f8eadf40b42ceb0a842f86115751056a7f46ac8caf930a6bfae152f536a1b338e4d26d9bc3d4baf954af6ed0970b3e16a35c01df48e5f341d66e096d619450db8780d95bb85157cde232af626ed60f6d7902deac2bc93453cf7dfaef766982e5150478d64c6a1b863d019ef0aafd30bb482a16522668bee3a6a794e6e30ed93cb5f9327560a260ef13d727a48939b220af7c41d20a9f5dc00006654e2812c89783e2edcf5cb86a1691ef17cdaed82539924d8637332bd04e9ae8b12eb67c8710d3d76fd69e2ed799a38a60d8c9c2a8d4770ded441d45d7d98830162e880a76f097497fb7ff7424f2c1b828a83cf1dd9f198c0f2977d490cbe3c1e23d92310d91a87a6420a7862b7e7f9eb3b3d3bc6c7e02bd3462c78c31e74211f83e369f954ecba114276710cf08a51c730e7a1796503e20b7f7d2976393f89050236e0a845e9c238948c965141dc6143a28f6b9cb19b7712ac6ecf2333f5eadb0caec101720415e81b1b4b5d6e3e6ee21282aa9aec90d26485e727fed1f292c2f8495e20000000000000000000000040b181e252c3045022100e30c60900ac01c923a9a29fd56e9addde9bf9c5593c607d0d6189e76e891d59402206e4e966dc46593bd60f5acb47239e7579ed20fd8e516e19ed4b97437f83aa120", "a075f296095592750a57967319d636f5971502bba9b53f2f9e83b34e5ec5d2bc8d6c30bc471cb58bd4b3f0766c98639022168e180c8abf777826efa9a80db99fb04b01153f351b8285368cf7dbc39c40001744f5558c715b2198102af1fd8b81574e263dccc9e15e580c49fc57b1775987738c09e9c59dc1066c5ce8b9dc9d1b74a7c8d481b4a562da9dcd2670d02eaaffbdcad9f0b5c323fc0bea20661361d9aabf5160ff93f6f316a026bac130d3699b5011377f4207daf41a4b0524214aec72ec776a2e761fe5b451bf77715280e2993d8a73ccfd37688a027838b903828a7a56cee1151eb400d36784d21978a6290857dd5c2d8946f6a7189ddad9bdf9a05123ea4a05ba2e1eb09b44f269d154b80190a9f300c91cbe8e4ffaa3e5bd052092ec99bc89a96f1c5fc6b655d105cec34cfbf7649ca5b419fee5805466f17a3b68952df06c0acdbfbb6a2b80dbeab3b0cb879a6f929aad3ebf2086fcb47610e69bdbd0e53e74e80f26a34ed0a5f04bf3b4637668b6d8ec5a0e7f66083691710ceabca210c9e01b93c4a76f7c0e7f8e3b0ccaad4dd08f3713abd87e35f530154a36d9ffb026ed590b6442d4a0ccc474a37eeaa685de5814993194fa1c18855d78c1da40dd0aea2c3e2db83962b7dfbf9c8628ccaad25c2ddb00961f3f172970fb91534b0978a9bb4a320fe78bd9c8cb73e4a69147dbf4634f75cfd3c0738f89e4abbb20326c2982be42117f2456dca1fe16a7abca6a6851f4b2571699ba982681e7861fdb65b46c92ca96915781c8d3a276ccf6673e38581c1769ccd6ae8975064367af5f97fd7ea57e7e049fa7df3ee7f47707d3faaaf5a3bdd3c5253ea058df2620c2817bd01e2698e95f6dae6d64b8c0c53f9781998e71d372de3d9f073346db53f2841f5e6a06f162d3efe5bdd4a89360f3dea65b204fcec315ba70e9df105d145b139fa6bbbf36e8addc4e34c5b0788deceb82a2765ae5e1706731950d61d04bf6a8ea06c5c1fd6cb15f8a8365c58c6bbe5c531ef0ba318fecf37bafbaa99d3a25a893e4bf05b44912fd91c29b134d4de5e76bf36b7e45778285a53c26d92d9847cbd4f664a021cd3d6d5a631a52751e3ce194afac7548c5a98c4a3aa8ac7522410634d8deb55910ab25f6e090f55c0e5cefc3aed1ba8bbc1821c4838b894536de902cd222d42cea5bcbea610db9c6e2a9cad8c9de0216c8d35ff4caf5565fc5049b000c3386d55271ee29701f727002adbe6de825cad485a3e01eb4ede5e026a2a1ae04d04b471a3fdf3eeec9fcd9eb645148b2b663d0c6134b07b8990feae76da5291e361c978dbf2a8cb25dbba2f2e3ef9142927cfa46c337dc3413370c868586b246ccbbbaa994b9e808b31242daefddff5afdab579659781d1a9fd5f6ebd302e905df03104562f370b541fe4b6b0462c61f8e13a752ea1ccca04e027bf78b5895c898c1b0db41ad26aaf3519451d60c712c686924791d2ead0b33fdd4e5dfad564d45374c38744bf2fcd473e64e80c3008a828663615ba9c0a7086d77baabfe1110f743b0528f8acfa6a6ee89248453d64cd9f400386b8846ac452a77b4f93a06d6b7313fd3609d2d94a91ad6e8be383f1843b832d23df9524e5de2060e7da61a857180b5652a9ee3f9b5242954655b9322814d9d2328400b2cb7def27dced0537e9206a6e113db0cf361d9beea6b33a8f42d60603a46ff14ed07b8bcf7d78d2b141a8cf1c2df56e556e4d0f685cd07ec4aaa8ddee78f293c561c95575602053a8362117a85410ed1edcfaf112d8916c114275e1474efa3c9c5cbd9369191e48f0ab4d6006be81c858b86c3353b02524816e74ee6295da8b9b7a16ff8392eb95cc54e250acb6c91aaeed5f9f825dd2521b5c3d5418d299891a36e3f31caf0befd44cf5f30d3e19b61214134674112cb4007433a91c0c04f8605e4b398fabe74e55ef1f92da7e00cbf12b7885bafa83b060b568c45a69c71caabbe4a2abe18bff2727ca91cef3e0c205dc15e7f6dc9036af602f50f25fbbe2e129274644927078f11d6e26263bf149cddb4754f7fde16d6d2c39b6a2dfaf5597823f93fe7ecb675d6bc3f75325151b4a3127bfe183e5f72e91494805ab872ff0a2f80595f3757647d06bfbf8568bd506ea508b9e3a41fc214688aadcc44a441b78eaa8ab3bd23666ca2fe263907fe0df1f49373f71a79617a079847285c1c73e3a43dfd16c6a67f8a00deb29dd9ea37897a504f54bc25dc5ed04ed38a674127ff951eec02179e33148eebf9676e12e36fd9a20210cc335d16088d8e0708550bc173c7bcf894949403d48799cbced6abcbbad8ae8215bbe978eed22b4aa96c0e16dcbba05fe0cbb83ebb7b26f077e41cbfe4492d6c92741c44353ded80a515786df500e6ea4240475e5ed6a90f23293665e6562d8a321931b6330d68e88e54f6bf61874072561af829aee81a08d0b386ca8388a64a46e618e56b05a143aa58f621ef6c5010d45abb0439987cbafe488809e7c075c40cc6e57481f006ef8e2597a3371e5f4e0de07a60080114f7fcc6e0dcb4df0bac1d9fc6926793e9cdc08544a5f7babe62146334fa45b80d6eba86ef0cdfc63e7cd9d7ddc4581666cda7355e0770431500603c1ff1476c59b6d90b64df73daf5ee85c8e44af1701d816c7b6dbec0915c2c0eae48502bc9adae16cb45f1c37799201579b750c1353b1039a78f4bb02eb4cc459ec52e73adb98c104d565ba94a26cea546c32df0e07cc6fc6f34573f7e77edc2426437bc6f363f9f0cc316538302e36461b43b0bc41a71eec0edab67fb9ff70a8901aa66aa9e2928b28dc9f9f2ddded731f76f32eebbb9f481e0f0b3117533708ec4f7522f67ce585d18fe072a563cf62a6881497610b2ad9bbc79526577bc553b5adcddc8c7aa39ffa7e8e96e438bf4392d50f258c674ef0189b1ac529569191eeb88c72d2296ed95a5aab62b43ecbce29f09e065e8a1cb31759882509ac46781fbe790d7a0e31026c25a88a4b25e175ed325ddaaf24b774025a11b78ec4a95be3dc9bba3bfd246f435b7a5cbe681fd32a59a834b5de2fcddccbe1a67cdcbef43b253f2bd12dc8a765751b07c2f83bdaef0f76747b263a64527c83fdabd4e49394b250860776cc60c2e05bbee4c4cd469d1f280c69a6fbda840010bae0890f0c84b388a2baf487d2581cb0785963619e24007644a7ab0bd2c696f6b36fe1e808794513d67be04d0dabee9da983219749d2bffc5a8268b3d566374311c5f2be9d61062653f147ae854da479034ca27c064666bf72d61f9701dea40ca4f84f84d7ffa9e2da7d3778d1975fe7ffee3eaa805f08ff4b522c00603fbfeff66c75b71a510a82c87a54c484a15ea252725cb9dddb4085a8005d6800f7f98fbae972caa232b85edc31c678275e655e1395bfa5883de703b0c06cb02bc17a909a913874f47f1f169d6d03ee4d8f31a0098d428504f9e1dba3fe998dc86e448dd9fe90154ae5034543ef9fe0d5052a77a5b9c5db5a15d8e6f6e62e0311bb827a6ba9e3a4ce789a99251eb132eb7af40b485cb3c7dc5368d7321f37b2ee9c40754e214b9ed8fb2df09cfe095b6b9727d94bcaf9994499684cd6bf78de220ad8559fd124bd4b0ac550bc500c4e1525b1af8f11efae959b04e4e0b39cb4ac1e97a01410e5922dbfdd280c31ce26975a518b04f78c0b910fff5ea37103212582c0cd75e1218df86d17b847a06216867c6d234f324a7a35222a2372a3bd46f824e79cdfa6688c700f8a2b832fefd2f6c8383c619ec53d6d80f9fba02da29292bf61b5aa90a96a400ef66bba052a09ee724553e72941e2163cd1f0d731501357fed00617735e276987c697951e9a494b298a4855eea6d35e58cc1154db13fc38a34d34b462165df0574590e2b682bcadb75bdf00132cbff6c2dbb7b680fa028acf8fa4a8477392d36e9629768740f2df72bf4eee30012fe1028b91a1ee497c97b2bf3ea3bc6fe5532bcea3ed8dea2584ba59eb1606bae1040102b1b72aae756662dc5fe91c0780a69ba3b59ccfd4d4ab659797bbe07db862fea897e71fd757eaf470f49f38a54680cb9565f3651dcfc5b19d40284fccdc3c11b3b629a719d80252efa4cea4550e6bf8bf8797918b0aa0ed217868ee69519e5396bd594824e4bda2865b31baa1c66a4a0792fc8d1f172803bf5e6561df8b8673431ff4140c08280b912e2960d12ed46cc8693561f4148735131809359b12f8ed381e0b1e301fb9800d64c82e967a014d54a3be482c1793f30ab9150c6e3aa3f2ca9b484708605609d88ce3c13bc3575c06989f0eaf315a1ece3a6976c686b6c8b116dbf8177e1fef7ebab46c2ea5dcd34d6733b1590ee4638e50bc679efdbf5d6203544353c3a9952eed43bb7740c616e1e1c794b79e4f2357de6f0700bd0fd4f131e854f9853926ac3d89e251b2a3983ea1f1a6c1bcbc907cf572ff2338387e646fed7b6372a2214425c0bb321db1cf5699f3fb028f113594588a3da4347a90995d6466ee4726f9d98c5a37bccef7640e0b8fc0040c0b5b54e68e80237654df4db7b50d12760f8e8a64dcee9e5775534cba4ce1945f7364df5ced429314d80b3bc0b142672749cb1c7c9d2314fb1bfc41664a7b6c4f22a4a93b2e30000000000000000000000000000000000000000000000060f10151b2030460221008a778d4047467915744628465f48e1caf71434e3db500f200d29af11dc52d3ba022100c0ad066cfacf7f1965f2cd12e5c8ea6dd497a5fc97e98af0bf80a30cdbc65fe7"),
        ("id-MLDSA65-ECDSA-P384-SHA512", "b5d1b08ce906155049da99be0a94d8b36c1e0827d956a14925d0fb5e271eb23d59f9b9eef9126b892aab75ee62b4dc2312e3c4d76c26675f2a317cf2de1fc8b2ea1d878cc2afb8406dfdf811b10937c0be9f5a955fa17de5eb18928608ed1b42de29a48f23b22a9522921436a41e961e283b24313ceb248c993c3374daa4f2fcbd4af7817faf928cb77b1d699c636306b2b08684c2c77dcdf405879616ecf4f2241c82de73c3cd20494f2ecb1b67ac475d61bf4690ea5272f1172b9b4738268018ec69e352577a970751ea1d08871695f1df8eea0a613069761bc59d1af0a3744e6902890d996282bf4fef0f66fac3c01917ad93b306beacca2a60e2d681695c0e8da2d0caee362f98787701f4fd043a5c9a72b41090670341fa875a0578c4b8054db00e299f9ce31d88a7a743a56fa67426ebc28d5bd0799247ad1f3f2f30369fa5a7d04fe3fd2df8cccad99124071a0d81e061114e523add5679052ea1b79bf887bfd6f260dd8c21dafbb11d11cabdd49bcc2a5eeb38a0098a8c41ebbcec7256272e10ee0b24c9465ab3120c290cf8ee04415f9b94d458923899bfa0fe0ab7be40af241bea3acc98f732ee778d9d3580ada29741c684340b701cbac9ce576b003c3346f7f7220b7c39ed0f2727dd4c5fa7fba971e458f0277d217e74e1f3da06f5f44793b909485acdd4d96319dd60222f5ed1d4fc713b4f9cca7e1b429605864d4403fb9d6e5fbe47e719e57acdcd648c0c3bc3aba7d46cf8e90444adeb9c58e263ee44a8edd5b93bc2d9f8bab209d3f2e2f2ba7686506cf47aac108a814eecfeb3a3c13527458ed2d0647e52eb621dbf1827259e0e1807720c9679ed0ef318f48164650fad1ada2dd62ecfdc765b1fcbe429a5a67024c7a648b859fe7db694319b0da6ecf90e134e06e1383a1e3fbec01efd474203e70cea5b084976010367579f8abe437049e8a82187601769a78377884efadb696f238ececd4fa0ce24cc7975bb0027bc568e2176ea40d51569322588b184f7559052a0a25fcbdd42e386d936d671c8e292074c865afc5e738a9ac5f450a29c484b5eea35f926fd3a7dd198d0de73eb6a2560cebba0c80358d973caa91acc675a0de31496641748d9548ddd0b1667284a78fa966d49d47356d639c7117cb0814e1255309cc381a773523423d532a73a3bfe7989884ca7dc8657207ee663f67b13c8f3507fac091d73e3ebb8cf73a48b14bee6d54b1f99e47888d5ac41914a5956d262a162533cda13c553e98afa9f20062621684767393db80057a3e611e817bad9993d6ce9daac22d41ad3efcefe467d0a750a7415f5006b49d1acd6ca073952acfc31fbabc1145cbfbe27a64838ea6c38da82dbd21d95370aa2087fcd4495ea3c72711e685cd4616da84b5bea0b97aecc85356cf2f50547f16186732c6805b40a33caa664ed2a4e6fb565a6f0219984d95f1b4af01b8c8f6ff59751adcd1fde23eca7869214d665f09318ebd75e25cff2e42f12efee412b05e8281f52e8ad195bdaa9971bcc34909b1502e325edcf57f727bd4ad71c77b709807b21a579a10e7548b9f12e9ec02dd675b819fa32db6aba631b249b5e9343b1b068a5cee1f4b9d357a63798a551bede53f3ad136dae4ce2d65533800704390dbbbe4d502dd8a3943adfe3f548e88fe91394a9e5293bfa7411c85178e9d27836f2795788fc6a0f47cac6c54d12bd69b3a5a48e2c4727c6b2c185fd5a349cdf85426605eb828066de8382aac193d97fa371efdf62ef61881a3933bee4050bcbfdbbe167a4eb35e9539ac49aa5b7f67a50787d011b185887fb1374edc6204b144b740a6caf0ef47bb780dbb63a46d900c2005180f1b3523d5b3e5faf1d1a738487ebc84f2b809dc35d4fdb658a7aff4e27fd16e65384883539390c7a3116b45e4b1fa1b16dd6299d1ba73bc638d441f8a4e206e8ae14b3482aacc1804984459b389eeb38c69353a2bd2d162b57f14c979bbf79388e3da69fa358ef7dc7c95606c80f346af5aa710898ae18c9de6d030579e98329145ae3d88fb2688f1e9cf0c9179aeb0ce5765f7aaf1927ba4013a786f2b12370b026cc3d5dd23b3667e3978ab664b8781ffaa2bd3cf699b6bf39e322a6ed2ff7736e8261f5cc48b8a17a103dc2379cf7efe2e337d58d681670ac842bb4316df68bf83f8b05dd1a577c82ecd7b7115a1b54b2e66aee73f5bb507cdc12bc00938bf83300b787d680837b2d656593646e23730042d35507aaf9fa8664e267bfef38f6a44146259d31fead0585d9754b46ec786756366b7a30f7e3133d0e8cd3c24f1df8c5db797d89f13b860f5692ab4421e1ec5cfadcfd8eac6b27d5d1b7bb4b389700dc37721199b514567f618e7d786a8db10357cbd99bd12053a89e32c934d93fe72ba97c4eb0606dcdd7cec9206686451db5ec6949e9eec27cda0997c94b9fa26059e59178303ddc76280781334cddc55fda75a00ace8740456757d02ff8fc292980ffc69222a31b85795083c5bd73ea7e99f641456ff442f1784fcb498ecbbf9b767749e4bcc9de95f5e12df9bdf1a5cfb7131e181dd80f14d542e236b7f2a07c398390f66e363112be8649f731c1892556e4bfaebb026c20992eed1344246d0d7b8276b81e18ea66ec05e74d7a03e96f23155d435de1d8d15f7089b375a7c1447bfabcf4fd0df73a693f5db6e73d101ae5b6b51c51d93b29099abd02387cd428820cdf3c06dfd5dbb799b9d6adb18c7942bcdc2fdafe0bdf669fa1043b99628699473ab2da34a38e3761f514ce695c10feabcd82443f6b326d7b92019cdd70393d86a12f1b8d97bc4fa936835c9ef3e43c864a9167ffaa9324ed0a0898bf31d4567aac36f8ec1c62f577aefe4969b2ce56daeeb5e8de5b8f31c1244a", "181cd9546ae00ad8cd77b16d373a319b35d511c1e48bd352726edf4ac26892a0303e02010104301e08a044df2eb208a3670651abd5e8d30bb969e6ae6207e44d328698f15fa289b3e05241a709a4e684551c1f1ecabb47a00706052b81040022", "87fd58c8184f842c7f6d65c3636edc2cde19448d4caeeb32424dbbf7d618e5f4add4f1fbb172282001b6a5232d9be9bbcaadd3b72f42cc38c68c78187dcab2daee391bf974d8f413a4d14eb42caf7dacba0e4ec45d503c8028fc4e5dc926d31dd6c4c925bc580ddd424f444abb84830fd521e5f68dbddb63d3f60c6f5a73455a1f8b3ecbbf05c4cafe7ef45dc4d1b6ffd7b4b1eb9febe1276d66353ea5a701acda0e71aaf226f78e9b5519c7fe414bbff94def177c8326b1f3a8b78a1cb7dff31fb337310c1751f18a007de4aba91686fa3a67f9c9cc72a9ed91c0bbc6d4a1fcb6b0bef2c944c011300373d8b5d679a612d50268be1bec1dea612544ba50d295353b147265f8da681dac4e175b30837554fea3d3f140efb8d00a4179eeaa96baca9df37a4c8b7076f499b5abbe17c5ae173b3ca93339c50f2c17cd9d06b5965f6b94f4962eccd17773717add029505fd52e887bb095b2c1c70a839ebc46e4d17a5a80a456441556430e9a755da4d142a36644d5985f0ed9259653e1ee27fa231a68f6ad691ffe11d9ca1ddaf0aac09e62ba13f77228937768b8d422508b87df8a4027f1085594f66c91c18455e28917c6f3cd41d40922b95ce7dc4ef2134917801fcf1ea218527493c7d0f4d07db9633ee53d9358381a7175abf28f55d7ae8925d457a71e747c105bc840012e7f01698783fa2ca56ab53872d15f95a3d7a27cbe1e5e449cddc2b550ae9b5636dec281bcb7b39af6502e7a5d50b0efc83ef4a597804a7642201f7e7cf7fb3dd763e5f1ebd7dcf6565defbb3aee203d48ed9a2e1c5ed53a75ebb5de57fbf45d163a4c30eb06e7a9e9994f26fb1647d929856e1f14d2972259ce4f3baea9a3042e414004e01d557cfaf669187083cc5ffe1d250cccd86bb0f2f109f1700297e5c5820c090b5feaedf32cc83ea5904de0585f5af5906e3c98f314e0967f8e458d55c6dcc13357c7e88f99621c0311f18edd62b89888b909feb9a517902f74a5187eddeb66597f1ecda4a3422ef0cb73a594c7dc854a030260ca3ea3222c808ff630bb8bd53b5cd546bb5b1267c2978b85d00dcbe081126137319d517471366eaf1d15c99c45ce151522babe0d522968859fb8606c725c88a097862c849d95eb4e9a2743418becad230041fd36b20a0c0192c1411f5fd861eb3fa77445e69440e36e5bb02e3e1ec50efd576a810a508e3fbc32946499b4351a96d5950a1dfdf037a9720cd7ae984fede567652d9a8d3eca13cd3e44a6feb5e22e77e5b2f0fb5a70da2c3461b2a279b6aa65c20293312f856dc50cff6137bfc6973f8f3bfd36cece59cae4c59b51e1e67f851d27fa8897bf6d9786c9229c17386a925a3ea152fdafd7aa9befc2d9d61911007d06b2ec0abf5117f9243c0229b811545ee108d20545be7dacf687d58f1e20ca04626051de9f0e40bd37519ffb8ca91decbe7d540ceb0ef76006f0e9d78588aa2d514d31f1a71919212ce09105f863d13d41ea3857b2fda055dba4e5ef67cddc4c6d8b59ffb11f8095e17192f1a3485c88b656f2e387a3f16901278534b5f6ad07eb45cdb412ced1f22bb69480c46a142b9c2ee3f52ad367156e64566a246491f3fbb65b69c70ad275521ab3e6d7e7bc37e75833b0f331a29b4c0b943db5a26fbbc0f828fdc0837e521ccca53bcc285f37ca2fa7306ff6eb6b5b250e8a2771456849b49ac2d7f492d676fcc2b17e45e33fb9d4cb2b783243af1169f6422ad05d0c0524e13e8f7320e1b1bf499150c29862fed2925d78ada680b141c73cbc29cc56dba4d10c7163c5d6361157ce2aa2fc821d5d207c6dd41f835c7f4587f17d2ebd8a82a3968ab357ddb8e820538193645f73c6c8bdf266557dca94cb2a6739596143ed68e6d10618090c54cf12deca6e70258bbe2f65a62bb4cdfe29b61afe910cc05c0f5039a4890f8ff4666204e7703e88d4f6fb490e57f49c32638dc302ed6e303d9e77d70d08b2474594b224defafa5a904cb67bd6d7f0ff505cf565605f847498bbd7c9c56976bb54a055060da6c7e9f2cb7eb4f97d03500d3b289910ad3e7473a6f61c9d35092ce097f0aafa8f705a56f94b576cd0c0ba22563f963aec5329e1ad6f2206ff3189eb0891a70a99e388d11e2aa4e309a27dc5bbdb1402e079087ada7645907cc74bf97f809e854d731933b521b4fab9fd81e086c020ba929e37c4a139bf71cfc58078aec2ac04ccdbbda4550953f11e77af881752ff55322615499f0470d37db97cf2681cb9c79c680098dc3c3eaaf05e896c2a50c84443ed42fb0c089de9f341766d0c8b64d90db29f3fe5502596bda64def92b4e9792f18b3341d10cb4775cd4426f8145906a869434eec0b77674941445ab9754cdf7d17720ffb4e55bee26b092cefeca8f81d5ae79607ca552948cbfc40e1778a7d480c47bd5e1f1578c1e35b249e8f3b2f08da56445c052c32040a434ddf02fac949e4736188cce6b0cf0aa1a1979931ab4c5434bee04f9a9f153baac524f44f3219938d4b01936a3d52ac94f8b852731a3875739b2e87ff57e5314713ee235cfdde72f88f13eff72ccecc17e2bedb0b1d42b4c19c2179ead016107b3e8d93952364b56030ea2edee223d3ae95db38440d038f4053e75b4251934c324b01f6b53ecc6f0ee757c0476cc16d8d978150128fd18bf3a7402691474dae1dba0ea41ec22ea6cf71d0a5b3f64cd5777b268fc2e95aa5fd3d02bfc3cd8ba861532ff35f07dbfd05a3b7689d2955cfefa5cc2117e408a20a566ed6aab37c77fcf8747200fd14eee64d35d0d24d0bfda5ef80f13e4b63af970088d2514ee6aa9388bec38b1e70a87b5ca1dca1006750216479280633e549bec7e199f86d67f9e235a3be89a2f2ce2c64687a19b2eb661136313444b06228a71f74bc6c4bf32b147146cfdc086a292ebd75a73904628f92e713cf0c700293fd22f443f509cedb0cb2483753ec89fcd6e8d78a84873f1da330e9c99cd987f2fe28290c8dd43589b4fef34ae15c581ec008a4b2d2c2a947a41f766f0b64c8f5ca4e6a615eca2935b12cad4d5422c7db3203db274ed34015db736808aa9caad394281d3aeadbc32f787fd4070159c676fc10f50ad6e9206624cb1e17b4652d2e9054dcb68d423569279306f9569e02b56186dd7ecb4d5edb873dea30e2d4e82bce841c46a9645fbf3e3cbbd1168d693675953b34031704050d1a0c035553b108d73f15b70d51edf50aa3fa871be4bfb2c9386b91bfb1867322da443aec00ae518b0fdf6b74057dfdce29f369fe8b78a42202e94cc5e9452eda10cfbdef60e6a82b056c9116a64c1b70232c9b3ba62cf865dc9a706d8fb89ea7a2003159cdd55b84f26585df5b923bb463e82578d0f85678633771cc15695dc8e84e7f1da326cf185aedad4dcf5e3e19954c4f3dec035dfdda1f0937fadf769863ea396fef1079d56e869dd1cdb79dfb3f539a486ac849293c2aa645ea2680a2e5f67e1916a5aac76735180c3294a2bafef7e7e842317e36f3fc8b52b7c6a0fe5419048475b6e2a39d4e7c6e785838ad1ad66ae39e47dd7d11d31439567215fc748a247bef065c2f50d98a131c97167afefbff6e044a3eb54d9b421059d1f4ed8d2ed24b94daa7e1e383422b582abbce19dc8b66553fdc8da09a5587167d08b415152a7d03d869221ec0f1fe66a78844981ca448d7c6c76a003d7944fc9c51a48f713e0ec0a55c3d12b4c71ab39139e7e0fe4cc26ec2bfa59612fe22f6c64b6db449bdf2caf46e22634ed3a774a42c90e3c17bdcc031f67da8573b649deb08fd77b01fe09584d85f5bc4be680d761ace56ad08aeaad6de8d81e04b074b75871e0e13cb2a94ee4ee2adf28ce3d34f6cd6e94fed333b071f6e73c3a8bbe2844b4726a29ca8c5b992f622f14c406d2753954778bbc5a0b21a10b1d2791ace8c583363cddb5435e1bf4594ac8c9717391e6e32eb0ccb5817302be2565c64400f3b385ee392fbfc2a00b9519bae42ac2d580f4eca8d8fd5e2ef5ff5363649ae66b9646af2bfdcf8bccfa648d31471e59ee735ad57852497696716d9ea83cd5f815cbc0603f9aaf303064e3672faa571923be37d12c8889d6f2a016004b5ccc56ba6dc3c384035104f6b2786ec87427d38bfcb9df403eea2880df16b40c2a9767407d9a1f2b4e1ffa86bc953e1a6330c0e8d134959128d471494c1591ecd070b224f7ff92658eb76b964a0f85f4b829d994817d04d70f43a463e9870762c83e97fb9145a0ecb714181249a88f12270a7b2db45dde99e6cb60f1bbf2846194b896d226d9cdb16e0c89c2e01835ca4a4463883fab4b16b4938a1c02254d3ddfc9d8c345d9bdd773706a7d0c46c47fa57f64558b0e8b0c69d4cd81f23dee87e804df6cbb066d29d3ada59fbd95abbc6f5fe1d6bf99eadff83a6cdcd5870f60af60ee7a682352012a7cc7b0e648a42be54c2077e0ec2d251019d390d7c40dc329228d990e5357c38eaca4012d0c27b6f0f6a83bb406ada810480a22fa00ec5267ffa9a33ec2e7057219387eac23a16cc1028c8eb91db72a5f6f9153775ebcdc923dbcc76a369cb507ab1d085985f5282660fac9d9a8067da2e21330c3dcf6355c8695a7a9bcdf05185c7ea9d01b7aa6035ac40000000000000000000000000000000000000000000000000000040911171a1d30640230092532392aea33a6d3d0ee856cd28173cf742e3b8135bb8be99b0d25e64371ca9594f6a5946ec839bb94821c2cc8f3af02307e8f802f604e737e2b9983e0cb6e287aad0924a479316d41ba66c6c2104af5f495775ce3146a42809a9b61732fc05ab1", "00a40910a76b0eed46f4b880f4587c909516687d2c155edf53ebb85fa957a2ef7952253c15338e3ef73f6ec6f2f639806f4c6ab7c872e8d536d43dd89e32986e95309a2c67b682e6b99105da8d0248ff920a41a65caaf07d3e5aceb3bbfa85ae5892545e9abeb820a6c69b2bb8b6619689608b478fcacf00edca3b25ffd9153f21c201be1f8aeb27f3bfe9bc55c56fcc0c7ab4ca9a114dba67931e6ae9f61d04eb20ace1c5a84cfe65cc74e6bb850a4665bf7dcc05ef8bb35d1d94cb2fdd7eb2dad6a7a8a4992b07544f0f5eaa920d678139a787b8953a1d1134aef28d4635e1a373b75964d6ef9a8cbbb828b35e14830fceb7e7164eab066a368d140f525c4ee8903f1461d50dad31a7676217bb953c000210e84b85de43bb00f030902f584173ee5f5f5c03e29f32640016e342c8139e64cd8c3f38aa3d10a7c9d1571c5afb7d68f03f784f364499b150f3f81dcb6b099e2e147261d7d31beec6b4b45fa62b8af35a5823f2ebc6cab96ed8e17f2c985ea5c17b77c42d6bb442cb830032c0affc8a0a3199dc22e68977b4145a8691eccf46cbb6d6c9a368c5059ab816ed21b74d2d41e6a25d5f592bc236aa347bb9f228f8d6224caf47576c966e7208d58e199433231acf48fd5c2618109757adc4892cb05a6b5a896dbc129c28a5c04197da6e603af2b765643ded4086512332b1b33f1957f997c6bb8df578f02577998d4ea0b0fe4a92c83faf7c5ce8a7d3b854461366b00f8c38428238a25bda3f1b6aa7b5287ba847061fc701096df323bf6656500e168cf05d00a55c627f7bed3a087c74aadabe7231f4c8fc2e8fa6ccdba7c0f415322587b69f052eb9d0ba627c4443e4c8d61d3b457ba04f798beafdea2dc0c51df23ea189a8802ad8dce85fc7a29dcd7b4969cddf607c8fa141c79213321df7cfb237e3340fb519509351f639218cb32d323993ed5557da1cbc4b4c75afa023c8cd207d361cf652fb6d0ad9e08cc55c156f4f41cbbf5886cc97ceda80a57d78a13c509ad7cbae166b0bfe9918a7c4cbea6f672a4847303e0b7860453fa12b744462e0c3bbbc4e47654fb68d8fd476b72c3ac2a462186fef6a8ffdb17c3113064f958f3e6049627f99115cc6bd24143e443177b5a404c56be23488001634b09c2aed22d9f65fde62bda6f395e5760598b15e9bf7ea044e8c73c9702f4ff62ac1397b9d6bbda5863360f8ec78b90b214afd912326de50cdeb5e20c34b813feb3664639b82cc4350f6b920df8c62fb49266ace688e6ccf9c4723567d5d65d4f51a8639760a5be19780e4e0b6ba194051170da37ca45a47cfea2f9bc95c443415bb5f70c3fe2a40ed14e538b42bce41800479e61004d5a4d319c826e1a72cd0fdfd5ff08cfc260724a6c47d1fd5710bc038feb0f1aa490b44fc427d16543e06118fe604c56102809aa3ad99d000506f4629bdc243fbb53cd0d6f86ec07d14188ace3807c9d88b4efa325511634cc72c6d50057e72a84cc50c71acc6c9a97503503695e1364c9b4dd54c02461b99111e77c39a4a50c0e7770b040ff47c1a7700d1bcb462302ecc3e7cbab8ea5d0c1143c665db1e99036d1aea356c2eaaa8ae8267bd112c2f03ad3bb57d1c085269fe8fc95ef95ca56e1a4f0990ad204e768a8c13d592a7445499ab3f7b2037880da14d3ac65d9542a81b8f679352c99d130bbbcd9147bc65e89b37d1bb15cd18ed211044a9fc5560b3e0176ce18c22c83278562789486ed3a39cf869d98d137d488cee5fbb66c1cd722ebee07dec4eb165716d5b6dd8e2fe1f63c5e5670f35e208de78ea41a82c46ec36f4962044463317c01d6864ebff35dd8523e923fc3ad83999dde0368eead6a3f0fff324864a6a93eb7bd50c9409fcc402b8cd7a34d6b282d88444207267fdd53705ba0f120e9daf7e0c7475c480afe4db43d7c03dec87d753e6aefd570f2fc8d882ec05bb705c243a73c8b37eeda300e22d47ebfbe85c7328b7f955608560e060e5eb670c74d753a1d9e22715a940a54a2172c7ae1f527f9cc4cc88e01b2805c6ee11118e7b3e78bb825aa00b600f73c626cb6e697c53e9fe37321bb4c9546a9f751516d86e1f51dc9ada2be4e275c007027e24e0a44342b6b33c416a5e2d2efcec2eb9ec34ddf6968f56c52e5659c3be2de9e8856f1951c998116efd92a27b0c66ba18a11277707e63a30abdec23fad746858c2345b8c915de9106b62a0128d4ee0d5bbb10938f35b67b171ec870e86e083deaa5b4165cd515aebd3192199b1ffe8c099cfb88bf824acd1e480f3bbd5e2964ecd48483c56dc36e2cbf2eae7f8911d3b5500fc52aa3dcaabdd746ace26e260e9019d56419bf7def96aa8a0b177f4ac527348f0b182575de180f4eeda2295c50a14fe760727b0c30a60f1c091b2f0502a9115f6faa8a82eddf618b3aa2b895357ffc89a048620598f0e129a3eac7eeb471a1110ca54f5a1265ea94eae832a873e6cdead1c776178ef5374379b74093001a9369bf44a8b9dabb0c79f9c9752b86455bc6c0c512990d638513a2d8afa12499edf7cc4d21e2e9eab837a8d180d7c6fcc7ca398bf81a7eb2d115247e827a76f1731ff8fcf9d74abaae82f4b92bb63f8513dd473c091a2c06af09cc26437892abd85a5a46f2e12bc7a2ab4689985862b05fe4d43b4a46d34e69314a6552d5a14a584f501bc1d8c0a2c3762e65c073268d0dad5306e39164aff214d70ce4ea5b364a912c8d1ce57b97402c00ea2c5ecf6d0ed9d1b82ff704e93613832066bcfffd9c117698d81249fd922ff60a2787d835866dc7fed26cda49971d41897dc16d9ac521134c899327aa33622bc6f347b0cdb1220cc5d02377592b920c707ec9b743606fe17a03b8e7d57fbadd4f4fee011752e4c09ea75c40d6d9dcafddc4b363f3df50f066747f0adc8ccc3ac255dbc7782d1dcf49ea6d3f8d1402c35d141bb45da25ebb634a8c848632c71fcfdd68dc5a4f73d6f1a5609f38a7d47dbbf9889493e2574091c33544b3d897ef09123a06c3c039c1491313ab74b76b4058377aae2112d1f35a81af11f60e31dc2ae64832c3242913989cb24958f599082519683cb57ba58f6b4c0a55cfb3735dd733e7ed5702b18403423fcf06f7d29e03109c99fa33491ee0864ec0a2d3e3ca08117e86d8403057dfc4e4862b2c8f4a3206e908f47622324210d9e66d988fd4bcc2b09961d75475eb54c5c4649a1196f720482a77f8c245f8ac29f5cb556d37df5c40428eeec05c0415f16d21d910e57cea47914d35a6452d958fb97fd7a36960dbda2d7f08a28297243f04cadab80301550e31372191e515d3c3956416041ff0d928243cf9f19e624e613728e42e781a3d1fd10d8e7f3aed3c3b3226a399641f19786795f7650b23a15ba9f140fed7a61bbfe04d72ca4b72051cca88815823579b73b920efdfd4062bde1852f49219f4ae62f7993fb8cff8cd2a6d181e4de0dae77ee962da7bc992c1fc1ff958e88dae03c20d199205e1785ce22eb26e94acaa1122a6fe33bdf187b4455144e32d784575adac61f2b76e2f27c16c4b29f551bc78a79cfdd9e4033c7766820d9ff4a1fb8a0e05ff298b50f4cb64b09af210d50933d8207f4bc36f9a6a78fffa82e2439ab85e0e2dc86ff5da434ed749d45df2254d710b56c4bb369338fbb632cbc1c62fea55f595f04f468c997677ea65757d6855e630314079e2000c907e2bae941a0c9f7e346f15d5e4eeac19ecd5ef20872dfd0ab8714d69b029ed52bf31a8d0cd3d95d3698b790e5c9ccc7bf6e55133e7d0f72f0e116d74469e7534ccf631d650a547cf6cb1496d581f9ffc86dcf3321fcfdfe0cb17b98f2ce199e1e75992c70c653f9dc4fd9855089df76dbbc65b5e22d649232e5a0010989786b4150ee6b797f6e45ff2159abb667639d80cdc43a921f2ae362d74a41ca09d0cc4796ee4e6ec188f776823e4e64d7e354e4ab4d021b0b50754c5fcaf505773485c2cd6b49689dcfd748ac905f495a6688c6f68e05c803576b3a9867c14a46fd546721a459533b4c3ab8fdcb0e5e3bc33af993379880c4554c8e7ebbe74dad980ff660875a2854c027080304ad12793eade866f9888e1c84eaa799060fc3d79a378a7d40616165687756a9a6600723b7ecf3e2f160f8c0a5816cadfb800d75d8cee1eaea7bd6b3ca7d132cca998841e561d7d740c7b0708e49a86d1a3be50bd4dfef3e4b967788eb35c267652d7bac93fd058bcee3d854ca803288055b99509c88dde416714bc5b6c54f1134fa4137fb9e7c9aae4a06a11f07a5eeb4a8443717f4122a163566b00db3a86aa72fd79a87b75bff0bcaa69b128c1746a23a264ee2f4fbbde747999196bc1f537b2207fcaf5109363922734617a7d99e64d2030e28b53a977bdc6efb90302143507c31ae4776fc8d5e09b0b43f5827a23ecd18acca3e6c7fdb22e1bc1e6f7a9d5913da0c6bd380717cbffadf1e6399cd449e7034de07f30afbc804a2523e732d616df3495f054fb0c1f22a05cbba7fbacdd3ded3bd45f034f2b0bbafa73ce5cfd733ecb39e4650e18cbb16022d4045aba16c39ea6581ff2d122f92128633cd03d1b3baa4fc7649d1a9cb4bec9d90a0f1c41445385b2c4ecf74f6e9ab920324a56f9131b2128939fb5bad9f504109baeedf3000000000000000000000000000611151a242a306502302041af0ea33161bc9e2ec08216c67e5bc093e1af73ea797d5871c9548309d8164848147e59226ebe88e897331c5fb4af0231008462891ea962810f819b40555d0ed6e689d9c342bc04c2af7a2eb65be4c64afb26949a85acd9165b50bb3e7e3d84c5eb"),
        ("id-MLDSA87-ECDSA-P384-SHA512", "549de643b930a7355321ff63321de9448d72f9b69430555f9bd7331c327fcaa57d9bbf7b1bf011bcd5c315ffacd6c66be6f10c85a6387cf6d55c4af0a9486fc24810dbab0ae7ed2beafdb52b3e7f0af5f8a74d27b533d8cf371b876911d3c6a8c7902f342da753fccd8a6d8627b772eb2ef9cc5c970ca5e6cf48113a66165aea68d428d362f596029bf6b513f9782d316f5da15248c934588f43315cff7385146a31da68a0efd352c07b1df7c9c76665d366cd48a13c959d6446f2ad6a9976aaffa45f856386fb6f981c4015503385519057a4ce203239aecc1c75d4b894e8cb945c3edbe66ca3813bd4e7998288769ef28069c236f3cdcfc9d364a30b09f50792a8ee6af3130b6124c2803a043a0f42d73ce12dfb545e9e1a91743b777efa756ee1dd566530863f4841f674c89131ba0178c3839194d5abcccc203b75e1c126d3833928ff78dea9e8e755f8bf3810522c712ad68856eecd78c3b256a20ff4de78ed2052ef3b71eca03dcb4590f30269e984fee237a348daaea8becd0ab61c5aa862c0f1bdf4de5ab9440e580e5a801bbff64fec9150564290c4051ae862a5d13e541e98dc10c0122eafc1dac5230cfed72f329353e668934e73363eff2978321da2a2c4696e33c4a106c1646e0a80225be31a48c3542456dd6cb422cb7fb766106ba07724d3ac24cb5a14479c0336aed78d1a37bcb135b30de3ba8c42d168149c6581da1f6801a3500662f77402525159a3598812a2509652ce3b910d23fb139a6abc42c02ae1720217bd140debc2db3507f03e70f923d6e5ef462d53223e195f4b84380cec79869f45f59265b73e8b973b86a720c05c53a074f53ddc6da471927950c0144938b53610ac16a20dabe5d61b7b36b9644c05ac91f6a5105de892ed35a1ddf98dfaadd30280ac638b20b077fe9c39ec1fe1616b242486a44cf2d0fa19f08b228bb24e50d9fd3537730e1ff31cd8f35ec3c12786530e732f43e1a768037249d8eb0b1d8bd10aaad089437845b03adf53f7249367f53c361a813b0545f504a954706df5018a219d9a82731d2f77e3a0cb60295f6c6753825e22316deef05342cd55446a488d977349519cc5d7d95c82e3d9384d7b3cde747f1b8b48466cacec00e62592e9270b0268aa3c70f3f4130b336d338bf1c4197da92b3a88edad2f0ba4e731b84dbac11652e35166687d96d6f2b7bbd9aa612f75bc59ca1b93fe55da6b7b0794006fa68bc8c6f3be77bca4f68b2efb4ede3e1e693a58dbbff319e91e2b2331b53b7c162c2879f0088791ec782acd728d9ed39f83bb5a2cd2ae448e9832303eedf027ac9f97014545dc72a763ebdf8fde8532d7d196675a0e6187d095b0cc9dfbdbc6c456f7dde6a72b5a564a51e0e0e21c7d10b62936a243516fb12847675840b4429d3aa64e518b94740752e56688cc637a7c99efe7f60d6d039b51041b3cc8f101028bf6e8bc15fc456b0cad1d764e77351e4c5f85880691a9f22738026c4566ffc4c892f8ec1cc1d07cbb140a6d4d5ebc0fdf26458525a15eb09d9d13ea0371bde6bcfe17f85fc2a2fbd48dd406ea5cbcfc746ac3e72a17a7f9d2dd25588f5367b02e54cdbafea0430817cb94ecebfe559dfb788e4f84c43d5ba50fd36aa2e16abbbd21773a2dcd1cd168f3384590142764b51423c3bec27d9e1721b8be97a766dc66d7422f4d48fed10d4730fe514276b1e2205848884ebc1d8b6d655ba3e73620e9e935fe415d8130e428e4c428747537571cf3d598a9b226c12c62ae4047848c66daa21920731aee6ac93244c6d85b0d6dd632bf011e7e5ed768da9eb1a63a09a066681561e8182d250aaf8c6aba2e08bcbed3ba50976e57db4b22a8ca88d7d80c29a55598ee4206e56d25b5dc712412abbc05cefb2ee1edf63c2ecc6227a2f4dc060a0ecead185ccbedd55de9dd785f36ea736c4a4418f1691d4e9c02edbf5fd9650ea345f20d4c98a80e96958eec59894a19b4c5146e5405c5bf90fd0abf582637f9e0448b555f8ba4c67270fe594439b001dc0ab98236a117d90b3b60f193a74a90b15f2556ab3344130a103f0032148b7785743986b8d38924cd42fa26e395821f7965cc225a8661155cb88a9703b72bacc3cb7b2a9468d54f457607d6d4e5e402fc8ea2fa66331b8dc888a5d91bcf7befeb9791b3affcb45b748430bc28a8222f6a9822eca2080149f02bcb8a0bf923aa3a98231eabe744665ecba21264efb0528922f9076b1e1d7d98757eae550440d2923792a8b0b560ce937b0fc954c342062416784473d566111cf4711de0ac277bfaea3fcc3c8f8e8c995bfb98fe08754ecaa016e4c0630a877c19ff432ac0445f4729c06921bd1d025054f73ba064287d3e85ca987c0c86e0c98a715c7df5d3f5a6744250b5db1cfd0e480edf5203d4ae098cdb5a9fbed394879bbceef4c2d09ba0ef573867e8ab3091de3595e336a61a7a866c948082130b23bd3564e0a57350fc020ef389f48f274b40e6ffa5600fd5c1c0382dca4fbb8aefd5ab08dac11e122b0cae79c335c0ae27cb7eb128ab9b9e02f36bafc255a37156a9f995472fec5f1596f4bcb70d305b65cae196889fda0d8f5d4d1fd80ef7b19f23d20c7008956e7f0400e9cf8e394c2f99333b8fd14ad983cc983edd78bf6640617373c2023f6ceb8522b28b798c3770e8fe4598802cb7bde0826251251ae4cba31d28c50abf9e39cf87e8c76bbb12cd161e88db17e4ab5f79e7134ac51fae2fdff7201b57b9d9638435714d81a68b465a84a5b6950c0c29be2a9ab92187f1ef4849a4e4ad81e2d5e8e87170e476c23401a7862f725d6b54120260287b2d3d1fa1283f247b47408b18bd3d7d65127d5edea7aa5a97e11fa8ae1ed23a542c31d94befb41b0adb57a8f7dc3fb18afb5e3f9e97d37c1566826f1395a76b22cd760d6402f25a92595f965b210ef531ff11959e3ae04d6c9e26a3d600eeaf5f92afb1589a9ee51f1f41aa955f80072d048f2dd2c6218dc241ee48308aec643ef0604b65c12a77a8efab3d5c01a20bf3fb049a6e42f71e7fdb0698e86a150bd5675e43f0185c59a41ea4f745d8d20eefca9824921e2a8bfe5f8cbe7a651cc25fccd22346285f5990c4e5690e2067bd5f4dca20ebbcee70f7f89d66b6ad8e678209029e8303d05c997e79886d45caca84b42f2a112525cdf97b1bfc463fc587cd9de6f5bd1880929120229c665c62989980a543c8c1a3248019793f289acbe8dcd0a1e4f262dd4306db4a4f97ac01cf03960ff48a32294937fa7368540877340202a4ebb72a303bdc37a9a48c402a36e48cd37141628fac32376e28198b56550b18d0ee06ce8718901d4b30693d73d0fb7a5621a25d41fba9fe10f4bea7f4e4b6c3904b6679618aef1b8d7b2250871af6be3d659d8df314b77a9bfd25929205e6acde9fbad8efa5414cbc6520830b57f1cced53e05994a187ada4abb464bb079dd9b7c57479eabd8c0118d4436dad6211112bfdaf2b609fc3dcb49c17ffd0f2d5421c68339933aebc8c8666120ee244d4eddbf4c82060f1c475ac624aee6f1b91e7e46b5381b9db64d95d7a2c9db34f017121da8cfb12387bd7850e359e4df5d8d7177b9229b4babbec85a77dafd23f2274041004443f27cad72f33dc9e305a94aab491e5ce57532ef07b14f304f2cf94fb86cf326b32ba08096b20e49c4224e5407a6a3eedc326c4a1caf80a830b183aa86fa6fa0a4351210a470ea013950d89061ef6b235e21320ac266dd348a4131f80cce502f756c3fea40b7b4da118544fa98509793fd3f14e40adc6a9eb", "c820546550a403a52225825d612f205ec4501276cf1996efbd541679613d5283303e0201010430482985a168faf19aff28218f87f5bdc90c22bf4fd26b41c8a8a858740d12e4db782a0f858dc6468d424d2b7692c6d18fa00706052b81040022", "c7cb5af53216efe01bc23f0e2295ba73624283b69dfe80583038a66aecbfd2fd10bbd55940c5960bd5c818cad4d90f6b7cd9674d78141f1ac93c1c92cf66134c1a6b0b51b09f6e675d2c0f503d881e115e2a8fc018e70d8b1504acf7391ac77bda2960e294f85974736081497cb7930108d8ef78cbc3aed9dad222c49d7327807a558e26af6e507dff734e08579edb8621c23f1d4889b5830da857c4a1c79e5cb80b568dd97d6fc92b733fad9bd92f1a622be12112e2d3f6d94cd74278f55dd27a41bb907d46e7a4f69393cdec036f79058044e85ee6357d8d39d7a398c104486912688df2b2efc295893f77c01db11c424a3f265bf805ab17114c6ac3b2ac8dad4f545ccc46b7b328e4bc77aecc5788c8950833a666dbe16cbb2b3a7a086fc4c2e364621c5b834d8518e6bc7390b3df4c20d094e87593d308e93569b2d44fcded577b17b66fe9b9afac99e57b035c4ba32c79351ba50234668339debc67a6a7c0f980847797d7a22f47660fdbea0d9771a2bf2579411728d20b1713e9b51d55bc3dfa1f36122a3b4a755e1ebc83eb0537684ff561e81a2ed06edcf4e8004dbb0da940af79e1bcde4a0c180030ca28e5fd026d1201b5a6c8a1a0e0213ae53d2f9d93fbe2bb45e342850ca83649293981e8f02affac0b15fd379352f22536167943fb180cf05a4b4ddfb08642ae9f678405cc4c1138ddbada07b168bd6c92ed76e37998bde78026c302f7f073bb8789a4ed36f95c369089cf779e884138bad4c33668fc660d0440cdc0dc61eac77bd5657df9d48c810263e713d402c850d68addaf2644db0b3259e80838b7fa8726d9ac9ee3613b81560f847b65d407c232470f2f5e7ed1f43f9f3f592552caf3e6b4077f656f5efa422903e23f0241976f6264b4267b341403ce501be74c86df24076ff73db3b7a3f9eaa96fc841041f54d62ccbccf3619761b93dabc18e60ae6210491ffa07917ad9d4363bf08b1b1f510b43a94332cf771a960a6fee35fa1f1f747bc266e6bbc10522b2de89c64c039349ed87da661a57ab114d52710a439143c154c82cf07ee112f601a34f05196d6f64d66908c86028fb09b08fc123a1268285f9ffe19ce48948b23e2a050b1296e7902cb714546a661633111095ba3ad11e27387ea951dc3f6a18fb9fd9b870abec2834023b84084ae3600a84cc7f0427b00bd1b5d9abf84942a24f8217e58c12debd2c1bfecaa6fba722146eb92b856908dd7c09e04776cbeab7ba74c7549ccd1b66bb04fbed8ff8c5375be929cc46b7ce3b3660274f69ae1d474f13de4cbae2c1e4613335a945751c1a0e23e8055701a057d80fb22501c06f31965ed571bc1c49e5dc0bffd77f6a422c42452f2263bf25329deb4993fcfa8fa208f867b4625f13e5d41ac4aeeac88402d4d00d629613fc7b79f2e4ced0c1071da1167016530fcb8736e4ef21587b5def26d4619022e18bb4a1c22eb96dad2cef76e4f486b64fdca6887f0ba0989959e1b30ed0e9e93780e45d05347b9811303b5fd4ae7b7613d75bddfffea908e43277ec8eabdf1c126ff81940fd16b074468d4f6922003665610ccd5e16268d118dd473466a6dcef8ad1674c71279cbcd4bbeeb01ad0974b8cd2b83f92495b7987be610369a5d312cb246d9c95b7000c4331a4564aa2fe7137369dfdea7bd454be6b1b4cf21464b6e74d4b01ff9d09137f334263b0852e9b833ea2a62d2a9bf1a8ed246b533444a153884e0e622ae762181c15d06d512f1430dbf5d5dd57b18a333998956b8517f2ebc38dd1f92ee53bcdbcb6ecef8897c3e23d2ddcca82a1f3f2aabdd98f5273862e4097be0e82a51f8994ec40e8f58dd1256887d21d146ba3423c10ba55b2e32974cfadffe09742adb5f3e74ead3fe54e008aa53a706a53e745314ba4616de8bcc6dc79807a4a47d395812a7f60576a77c3a4e61e75041303fa181323f4db05213c5059cd98db68c5bf76f51bf5903659991df4fd1d877666993c3b4866cbe2d037c6d6a87bab96cbd954f8cd7772b6fd01c73aa7997b577368bcd5c1eefb1ea1c4c031dc80a08134d7ef29cc79c09b934fc2f239b050d0d04990f837400c76fc62ed1e928b34f96758d7b00912f030c5aab353636bdc258d6ed1290ceb77fed67b07d6ac4e0b02a94dba60040fea5b9972dfd9111ea4850b0bef808ec602f46ec058e9f33d07eb418c20c18724a04cba46878965ebf0fb88ad2578332994cfd162e7d1ad58fdcc4c7b34495e8421ed5fe860fead21beedd94da53258a52479c0c06ab29334eccc4897da8d3630057b76e9e3a1640e0efcc35eb46053ca3c099c1c729f1214ff8f30de3362bc9e218f326fc837ea5f150bc33d901a0d75cfa384620603348c8d106aad73c04084e3450f796244307565e26f170a9fb665f4c409f863b34594aa65830a6010950866c953a28cccc64c9c27d8dfbfd3e1ae2ffec3872380aa04b50752e6f8ded80c96c75881b4045482fb8f07367d2edd5f71abd7b9922e8004c62f43dfb77d34e0c9128cd5ae1561a594651dc704a45ad10ab208cc3cd7acae8f591a5e64ad3e6a88fbec5ebf95c964ee61243d5291204aac1a9fe6b696cac6938afeffe6355c2c37e95431ebe324b070aa8a060175bd5e558d62ea1df7f2d84a4eb1e0d95871f15696a435f90a6b6402f06e91a7a89640a97ab5a867860e87bd538d4f1f3e2ddc9c9c6d90054c60380cd3bc7c361e7109cfe2cb98b55262fc480e0d9b9314731df9169a7545ef5ec957067e3a96585e843505e798f306efcd7fddec2bc5ac170dead7e25f7b3c2ca70330c1c461a57455aa1de20c332508dbc8e5a97e5688b275392cf4171ac4bcd101ee82dae3758dec9ebebfb7211b2d341945986f8c4fc314459201c64c59efa230c8a5c0db92297a4b0cc69ed75a1f4fd8e9ec2f6fbf3ec9a7d4716f8f796b85f45791d99e61fdbb38fc5422cf6c1ad1efe8bd94bb050e102f348282352d4ab1d57209bcb539a33fcbcf26d7b93dbb40d1f7683a38638001198ee8d62dc00c78f791a306a93359273d8d7a1746dfbd99d394321232dc3fec584a4a888514c5c28223409e2c853c6f7492ca7dceca90db051f00f730dee82c486543df2f0128e8c1869cc82bab2db09c1768875a434bb2ee1f141b320785e93b26f70c9699a8c68ece9daa0a4900393df6ca2bbeea6e4d3ec94a4e68eaa87717fbc109d2fb9e402fc21d6d5db41cd8d78590491167d669bff1e272dc4933a3b6dd26025e3b85f8290a60599de84b27a4dca1ab749352cf925401e611e9cd1eddde65e71d8eebd1ab5bb9d9825703934db02aa39a2546a7e93cba357a0e939421ab5ff48d03e5f7a901314fda167906512976704483b4773f14910bc41344958c2a78e5fbeb32810797fffc3b6fbce8753bfc8a317617f4b3bd783df114d32cb43fe9c6be434278f16d87871f03dcf4c7f2be141c7d7b397237a97a16dd2eaed6c602ea121a79ed92cf1384106e3422a8d208da31e1f95afbc72709d6261a22bb70ad8db84ccf1df5a5db22ef0e2d1460a7adf02da8300eab102d1423d2782859d36e36648cd203b2d9bd2cfd11121f91fe0807fb725d715e88eeba96f9b701fabe40e4e0bd2b2c2168adb795c142acdb8178936663966b505f5dd636c460903befa0e2a58f03a2b678e85cd9395e13d0a09d372d326f4d17be4276fa5412ac08a1df8b21c35fb01fad02c8e6f29510f734a8270e0bb7b733092849d5f4b69ecd0df374b5f94c2677f8ea3fcfe81104822208734e6bfa8d1c0ee6d7c544bc53daf304c2e508822f9f614a2079d14325874c9e4f4d7d199ec27b34fad30c9465f54a458ca1c72d03bd44788b33fb038bde045b143cc798b6b0fdb5737a2021dd20cc3c00ede83ecd7746af05d1cafc60e8203f0aa8413207328dd4fe318f1300638b6b76258a51dc61a43d01bfcdd67f380d8864984d2111110dc4222b3cd648ac8ce831f87d67d05d856f13e3a3a8cc5390ce7f87edd80f6306217c58ce4852f6ca9798bbb570d882fc306e094cc4e0edbd5bd7e1e51a33ab62d6924a2f63a9174ac389d081e51d87b7141820164f34e80c97f128f0a04aae0ca3e8551790d8add622241b936079137a938d075026efa487abc0fcef34896dd8ea0927f7a61f6ced3a8e4848e072f641bc9eec9ac97880d63922f6b3a7731a82e27f06fec67ebe225ce17530363977ff402dcdd23c383d948b3ed8f2ab5831c507f51ff89939fc4712f27ae40a685a2681a239412a1974e6dded772a26a7fb1013f2e33938f1a390aba5cc8c1627b9ad077a31adda04fdc9df7eff3510926f4803ee1a556f7e367fc26d04ff62799ddf159ee5d0b34b9a3cb65681ce67ae4fdb0e410ffbf2034f1086ccc403e6152d70b98cec53a37820a2961f4b5516ccadd0b5ac2a69026192c76ecd087fe3770727166600e97591329046da1b14879103df5d4c71ccce37ea6130ff083cdf09c5b86935084e375ff77962c851ae97cf035c8844b8e7c7b5bda2d39953d2c64e52241c7c74ab55a4d51fda17f8e73a13b11fcb1b42933d49e3b615388bd23631c98b84ca802a4e3fa82898acda12cbc7edf797c6368b7ccfc3b9c7de4f636ed866ca0bb690e5c09e6b16b3e7aa3f16ddb65a72c788ed5e64b7a4b1bf69be813861e9b9354d769f9014b5be64f868bca085b6fde6f82136e9ded0bfe3876f6fc08c88aeef3e327e9d42faef7666403f46ab637b6a6d1d968ae0ad953f2db5e6895b04fe331086352aae19f7f26334e8583cd578a44a0e1030b76e19828e93faa351afbb2ad2f9d86ce06485c9fb4ffaaf35f792761eff0d42b65cfe559e4d8d4c6179d40d48714f91ee5c7421a59ba86303b7a06ae8675c0bb8b23f90312e654e10c860b8783f50e0c75249a3e957d1d405c76de3c6ca24a25a0b100f8e5aced3c29b81286305150b5775902b2ef7ca45f9382f8b12b354dfe93f9c3a63944dff780eeafb8e883a16e5767739c4d59d83c5d58f0ee13c4e94d8bffa54cd648ea0da1bf7ef245899553e3879b03cf067344e177a3b97cd8db8a7b27debdc283355145a23416f30ddf3b8291f9be78ad5fb36086af2c2c2e24dad3de0721f324d0245417e0341722538b8be7778beb6fbf528e6c6bc9af853788f1da364f147e312e0ef6968b69b963e139a6b364287a4b6c6a2b9643c493462a83f132b5703928aee8da954df1f7cb027b4de1acc0ae7a1fc46ac12e91c7fd3ab0ba9846def8490ba884cb3e171f00a28e34d4bd71487d1c5bff65cee9c6761bffcb180667c068676c75adaeabe6c03ae077653f62f0f5b4488a4b5375bd637104eb20a407d998a3c882d5690c0f1ca59c22bdc73c23e44f4b7251db71425e00027831976c6032a08657782b43ca98f147820c9e0e308cb05ef8c3408224dd3133b73f2178cfce16a9251dc4fe202ba6c69c1c0f38830ad3acd7a9d821e1c2d10782d7a1c617db855922fde34d69d2644d7e09a9872a687ae21c946543ef9020de3911d985b211a4492b96d321cb69d2548275170ddb3a2aaf4bf3a7f6c95696570c1f27693ec153e7c9157df2e69c32255dac6411139000e02506ae0bed9e472a7a48685e54785ee41f94713047c54508f062f9b81342c6aa8b81ef7c1b21ff8d1d4af5c1fe950e3a32eb132d0b4c5531649dcaf7ea8fa57ba6fa83a5f2d561bb60f910ac0b034ad3ffa319a67b8e59be9d0e801ca09c6ac20ac32bf032fca973fdd4c56db7de13ab6a13ab73d1fe2ed87e9e7665ad0836edec1b4f01c032e66c117e9dc983340c27c04175b91cc41474df5ae3e016181b7d6b170745c26c34e8c4de9961f52afb62e0d102bf0b0b67c8095378c5cec9a74770cff7ad9260a5ddca58053b5b80b310819dc24826e19ffdbf48b6fec9e740c89efcbeee2b8b5045a8e49b697463541782c35070c7b9439b256e1f50fe857bb709a17fd769949362c71eb4cf132e7c7b51532cd25cadd5531b659fb095fa55fd3a259bf7a1775d6589acc0d3f8626f0153b4fd13b21e7f4b869025a8908cddb3eea6e4e35a256d6133186f1069b40ccabf932fed14828bf9230f114ab825a3f42eb2dd2d845738ecb35f290986c13dceb26e4823c6b038d0c65ab0eedbcf5fb0ae475f6d34c222b504a373ab53da64bdf7f98c9f540558c57b274fba094bed588e38cd6f28936ffce145b415c8e4c47202122c02ad135ffad79cbbdc289154b61151d5af859b6bd5f2d93f837b641bf17b52c59645f1451ce6c976dfc6b7e9a6618e649671030ec3fad2d4b6ed7821ef616d17e945edfb3de504a5cd2a3db3232320150cd306107b22b2a37ce45dd952d54e2ad62d08bcb67384c75938ef9a0dd2a752f5a3e63b48bfe2586b641c574715c6c020e56239eba10f9945c7fefcdbfe7c1b3e98a87eb7cb36576fba404548a9e61128365d65ceebeef6fc2577c2c57795bcccd7f22084a60a255e959b9cc7c9d5db4242484c739096b8e900000000000000000000000000000000000000000000000000000000050f13191c26272f3065023069ca292b1eab5f7c5a851fb22af923980f3cb8f6a19066f2776d4d7ee346f0963140bb0669d97624d4f967466739da38023100c9c81b728a27b7341d9355d9c6b03d88b395afc736488e9a73dc963b8ca882258de45ef74adbc44958676a5189a14f8e", "8a63ee8bb149b0cf69ec08894e56fd7a9e4595741714022097a7919216c22937c5b04fbde488b3303b89bd86f3a0a31a1e9aa015440d7958adf67a528e64bb131aea485bda08ca7557c5a6519049f4ac51f4e5790baddf53c0e5eadb555ed4eac486358b38bcc5f36eed6ffce7a6a3028f8f51b18ac5b5dbb364a80f537a4839699b23b3899227ed889dce29fe31b56318d423d19e7804982cc319a2c5d6445732677c4e3d1027e9b5352fab9116bc6318a223ad58e86a86304dca33faa9e95fed9eb7c7aab9d3d42eba94b268c21c928acb71ffb61ded5c72c51c81664f8b069ee12d78cb87e3ae799e7069849dc228a43ac7a18361b82560441964a79aea7baa56c6645f05d81ce9e846fb3bd3554b9ebd8fbcbfa86610579e9612844235e5381d7f8deb333d338bbd28933cbca29c4c388c7ee03c2695581f768a5aa05fa9de4dc25468df55be29e9c65020038779a6410e7526e9833f4abe2ea8b0075d571afe8e3784b5b9833843e2252511228f15e788128d3b89a8b081b6afeef7349e06abc5f6d27acb72781096ac1483b7960dd70a298723b0b6f065592c5ef43cfb7919034efc89a2523b527379f14f0c9a1c2835d200f7c765efb0e3d4b2a24507d2c0ec14bdc1387ce3d5bd48a5aaf14dccce80e26cb27e4c036327f9479fbaff42339ee9ad84e728baca7e3b1a3c2351a58f49eab81d59858f125b708c97355418cff85c67cd6078b265712e223feb123bca915a9055844314c4f2b459a0e81901be4fb9ef7126b82235722f76adfd1b620a58ea03eb8525508b1db89b9d3eef5f0bd0401e4ff1ed2ee0893a1d8daa71797930ad31272f54d77340ff7515d5b265a7d02b569eed595ab452cd21d005470c302badd086a476b402634f5ea307c8a2793333d87fb2a194bdb625b98ea38ab5c8657bafd740c6cdd0af9d41dc8f29bf645a31e4a0fbdd144df3271b5600da678f7257abb89b383510e553ac8adc81328ead08db6e8cfdbaac4b76eb8fa8bde4a33731f2ed071ccbce1fca104de530daec4ad28f70fa08c9a6862bc9db4d80e75b1ecb29b9e7a9827c34889dc31525502f721568e524c9c721d24eb7c1c57067253b1532da8279ed2e5c13d65aeb9ed8671d9677b69b86ecd6ba4cc59819fdd3b5b91de0d120a758bb07d2c2bd76b7b05e037b2b545ac4575045e84b2382e9c7c7e0899392a920ecde3338938ec66d7545e6229920c58923889ad21626b9692fd35df9025e1bd1ef74e95adf17158343612da09a8f914f9b33c5e6705990ec9155fc5721680e6777e17b88bee312f8da1a91fc12313b564edacf0198e10756702c93f491a1ef32179ff4217daf5612ee983e36d98bc58481fe76d2a1874c4dbea2afe07606ade7daa3deed9795afae57c5ed4ef872bc304abf04d743db8eabeabe3514b5dcdde588d4cbb7d5eb455022a2e2799bc26aea9a2ed5d7ef4d2a0dfe5342a5c089461db18b947733b4856c69ce384789a9fbfab74661af90cebb45309f74ceb4eef46417d8e536ede04cee4ab2a163c4acabd4ba3ef66eb8a6039b66e96070c7632fccca4fc0bd9c2a4d5490a1341e41db8a78d6c45a5daf49c1c77dbfe503ae3b291d847f0ff9f6b2d4ccaabec73fbeda2b570ee9b1af10ea4fbee64a5d51f32e3577f0682cd8ac4286dda0272c81bd89a7581b46a595a0116eea7baee890f06e36232f7f43f73c40535a28b6efa7253f8e2cb14e94bd85024871d175e89e895bce0f4bc0d57cef795552b3167c8cc515f9ce8d675e09283b3382ae11ec6720d2172d1c9ca4294eea7240b5b8dda109f0aa1d120a08d0615efb48fb1468a762878b85b09eb92fe87bae46325b2e2ae5cc782cfcc512c72b53a0a107315de9e63b0a615a58d89cd717af6ea8b8aa1a5aa3daf153bee5711e91b98f04cf87a0489b01e18c337a814db31b04e5ad13271d340568775ed42016c5860cd26cb4adc0ea12392d7b0af0d9979b00363be88e582ef3d678f437ec0cc88bccf3cccc89ecb6a20ee0b30b43a39891f90e36effce6f396ff4e9c4db7925aa62e8dfca6d219807771c4d7bdc13c84e95a7f06bf2121bb1b6d9312bc3664f2f5cca838a9562fce6f846249101f7a9f160f0c73b30dbc423fd1293ddc1958129afe01c8d943db2303bb71b502b46ccc71b791151f696945baf6ad318f092620a557d02295cfadbd96635677286f01e9a5c7280603d4d6aa46af0e21a89cd2ee34d167f4073ce4a3712c6838df66a4992b1c4f23108d59bce4dbbe1305dcdea935f00f610df18f58140cbb5024680163f96436171dae61437037a2d8b92fa1809fa118e26aa3241ae8629a5707cda1247624fcdb9b2be447a805d2c767efd5c464a25cbd0e81edf0d189da13c0d705cd67e77ff09d32cd315800db0d55bb5d844513449c81279ce6edf72325663c27254936577cefe9a06837c8951eb60aaefedabb9598fff6448a8e5aed6724868f8faa4d0ba1cc22fbb0694f5e5500d5a85d623994438efbb3b96e5a4a43a7a31e14682c3c9ef768785a26dfed43494216fb4b8b52ac27d0d890ccda988230152ae00909b8db75fedef240c6ba1f1d624e44c3417efe23f6517abada2c494186b879dee300522df3d70c369c3fd9db7a0e4c8724e507992ad9c7d81185bd25ad60e0b38a9fe2d6f48867fa8afebe9917826c06de4de3c54238ad2222cebadfffd0ff24c1a24dcded6d92cba00ab4484ab24da19022211e474a2d217e45c2e3ecf01444d22231e7e5a14d07914f10e6cc1ac7757ee7f77dc12cb42ba9fb1c7fce95ec30349d8dc1fd06b7795cedc313043ef46ef57b3cda3b2e706149cd07d55dcb4d4aaae18cfbaf2cd639213611b5de3fa9e06bb0d373c60a030851293d75e61eb8b5b4fbb9687c795d41f63c40849183ae5db77481b6a9b87599393df2fa7099900c5f3a7d8e5408b453fdf26b45051b22998e1a498243ca105c2cc9ed7c01603e355dbf5d2322de1f73d63f71d3396388da86a56a242af718588251db52ad4fbe5ffaa90c8b32a09e18189c2ccbdf46ec2626f38990925a730fd76b34d3c41c557098a301618fbfa8653518af5c3dc1078bdb5a731c0135034a2b5557b8dfc6cf9572de073ed0f55847d663f0a4897e2c3deb355471c685d5a3cf565c4864c86d355adf46ed60700320772a9c7520aafe4d16bfe25bafe3baeb1c101cb75e640c672b8d9c70987a7cf199f63c3a46e306a633b7f37e568188d273f56c300bb4675d6446373331411fef9e08a94651121733761f1de48f8122103d2766da9853682f0a4f7f7ffd04c0e57d312b5a2c1767f62dda15774f8490e663d32b99630324355299efad24b4784c1e88675764975ee7e7297427386806db28ff7f6c5dd4a32cf817b80b7013c02543ec8f44d4b80ff507b6507f572df9ffc52cf77aee2f01df903467182390b648130a830786f1ede5cf128afd29ca9ed59f7eb7178b3a8aa1a2bb26d6e90a7f08cd04d86d1a24f2c58b4c90b2c08ee4a8fb7330f50e171856e79be70e3369fd3b9fa0a10f40a7ebf8cf859f62eea080f13bcc396f745fceb36d1e65756b6228f1548438a6c832d55f38b44292af01e9b90a303c649709ac4564cc5b8acd5caa9963fb00a32c51769200e44ddb54fbabda74b7a24b59887f2c1109ff42eecd42f404d74046c7e812f34fd72e31a547e6ecd861a290f4c3b1fd749c6376f547d599c591d93dd89a2d1e1f4f1e27cca46228c6cdef4a9031df414325ab07fe993784d8a4325fc4f2be6d21cd15d559114aa582d88e631f77e9a861be53eeb390c15f595949a0ea16a891bbd1fcff73a01d5d297312ca27c272eff2c15726754a4cab9a875e431ff1fc199106cd3d40e7b0275ed037c570d49e38c4926d7e2b0bb1ecbb2f6ec087fc0ac0b7ac73663e2dbf7b4130f77ba3f9c37d62ac817f18040d1cc08110cb3d5cfd6dca13e73a77bc4087174b128f44ac9a5e8d606d33c6f9f4ed5c38a2fda850891f846403412adbc7643a56646e2c92e84c86f5b8859fa885e0e1c55643927ac483c7bbc75b1fde9b55ca07c9737f6a6bc50adbccfde79c3185385b39c1a09fb5bc308a4cb41d3cd9607d4233b67b63dbc779787b22caa5f0603319843219c4e7fc7584fd09adbbb75910d8c7c5ab12552e3ba1bbed5c07dd140455f2c9e54cf79a73c50b0972cc326ffe627f9bdc49f97818a5958926aa1dc8e156fa59191be07a4335a332c575051994765e4e7a9c879aa53d2dfe7d706be8c9a063fa9c148a8080edd952fab69a199f4fec9650f7db0bed9b1ada3927970da0c620aef7283eda3751993c34e6391ccd7852231a7dcb58d90cd1034083db7862ac1c85a519d3d428a536878fbbf1752c5f0f36db9fa3d2b4a86d7f406c59aeb8482314ccbbd9ca13376b20c839d13ecbe03d646f78c05042f757f67a4da1a8031a91eb259e74da285dbeb360a339223190afa673dfd373bc71e785bdd95dbd5bad507b283e45749454dc14e0eedb00f44afa4158533e26c8505bc135c5d9c387f414607fc41bbaaabf0a3e5f6db2d3c96f382460fb39dfd8658804b185ff9004d6188293e880e20553859b44b573ba58b7adb94d27497abc88c14009690bc3f1a652c28fc5d1fd97e72d4549bd312734f99404420a73ecdef55f71d421cccda486a2bd359ce3586561b880015c9357072307eb7760be88cacdbeac555a8c3ae3236569b109cb75df262e96ec016393d94b7bef4cec9fd139dc5087078f2a4b2f1f329776cce09648227be227e3bd21075b3408b8c5d526ed20561b4dddbe56cae864b4ff933d4b0448ff1632c010a181f827b7d6fddbd2630411e28f7296986e102dd78a18c02d2be21ee7512a74ce89ab809ee12fba2a78e610eedd70a3a39eab5a5c634af047bfcc187583bbd803d0bf7a7920fff2f8a250e9573ade13b7712f288ecd0188b4bd1da1ea81aafee2635d66cd1cd5140c1491bd4976544b853ebccd376b30ec6e951696a1900891782954417585f8a44c05dee542348a235020bc865f2bede800de250ac4b5af6c1ea1f0664779b027882e6ccd16f4a6d7b774b65e8501779bec1265f558581f830d268636c3ce702ff3205543bd475912c8476bd90b38ee54fc54144dfa587a3881a9b31c65084e9dc861ca050770f8fdd11363c0031c99222ce248f616f99e83a516fbf635273df4956beb48cd3d3fd2fe431779f303360a94fede61c59039ac56f70469b2e1cba3946fd490e5adabbe06670741d13be88f947e5e11ab48505fe3f180779232499e8a4a5cdd15960cf15f548e9fa8b51c4d0be5e1a0a73910e731c790b60f39e0be6cbb70fb0b91abea15eb376e66c0f2ea5d46d55b83855bc675dd3bab19fb3c0287729f3cf812378c2ad64b500e5bdd79345d2c5a99eeab3d141ef39c6c5a60a933423f97c3be48666b2b00eade1e93affc725f99ac908f6cd7e35124a6e64d80948230fc16ff56b9815571089851bf857deb4b7175d2a69d60c0df082685ee2dfba13032db232c86b6837d26db33d5faddcd7d390e0bd3b8e9f0f120959c44ecfea4b0cd6e19377d87b5e7c70d87efa28923139c8a5c5256e13b8005687be0804229f4ee4847cd6041e5d93a8351670bad560817deec3455da3505d64c3c9b196f8a47715c8acd18d0c651063d435f9c5ec3e12ef262dd09983004dbc7a74928624f675ce1424c3795e37807f8a132daac100be8b7775f5d942272b36db6312d95f9728b7c1275cc8c98f4ffc4efe97cf7a993ece68f334b8f5afd07c7e40ebfeab4695e9bcc6cbea043f0e1905883a05594056cfb0d99ae034839eb330d9a59dac0333af1c8c7b987e47343d8436cd7a4eae8f8356fca355397a1a8579e78fa9a2efe1c4c96687f63166c048edefbb892b0b9de1794dd026fe92a226cd72038d5e61f20340258c64b36bf43195dc17860db7470f2046900c594220d47f7b6ab3960b151f9e07ef61ce77e868183a2f3c473708bb4360bf2a43200675d549187c741c9a95d8856d6aa1612c64b58a15237dfb96bba453e82e511abefd4ffe9c0101e751bbc6356971c15869d14be88bdcb64e2850189143947889743c7cb8eb89fc192311e8b4322c816af7523c7aeb3ad8a03ad28bf580aca53be887fb40814b291a72ad2ced873ed5fd499da7c75f497ab803f3f364c0002bc55c760112a5f352a1ad3becf272c5813f6292c65a31724a7139a908903de010139166a9fddaa1df9934d799de85a0399de7dfedfc847de0c1d72dc969468eb0e802ded4f3d5be5103ffd15f31e7cd7ca3e3d8e9155e2e4090525cb86a630e4c8bbc7ac9724e6494b662c6bc98ebf50145b48c298059534fd64dcc50555a8de449c00d5253a04f49c5c015b4c692fa45ff83ecda374766a71654f996046d3b3de1871cf480aaa052416193e59bde40b0c333db6c3ee71e5e9ee09576577a6dbddeb070e1d657c989eb4c34588abb0b1d5d82b3246506f80b820334b4ebdeb000000000000000000000000000000000000000000060d1119222930363065023046606ffd5d5197bb3957972e4b40af217c0af825b41c4aa35a83aa3a9a4052ac628171cb36dae6465db7f6aa934a0cf4023100eb7bb51b5b1169a39daadb337cc5e41c114a076cf3b60fac16b79abaf23c364c8d7f06cd58d1a0b342ed780fbbdecb62"),
    ];
}

/// Task 39's config probe run r1 (D635 item 11).
const CONFIG_R1: &str = include_str!(
    "../../../docs/m9-evidence/task39-bcrypt-config-r1-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt"
);

/// A generated key without a parameter set answers every property
/// `STATUS_INVALID_HANDLE` but `AlgorithmName`, `PrimitiveType`,
/// `ProviderHandle` and Composite-ML-KEM's `KEMSharedSecretLength` (Task
/// 39's r1 `props-pending-Composite-ML-DSA`, `props-pending-Composite-ML-KEM`;
/// every name the line prints is checked).
#[test]
fn pending_keys_answer_as_config_r1() {
    for alg in ["Composite-ML-DSA", "Composite-ML-KEM"] {
        let k = asym::generate(&handle(alg), 0, 0).unwrap();
        assert_eq!(k.stage, Stage::Pending);
        let l = line(CONFIG_R1, &std::format!("props-pending-{alg}"));
        let mut n = 0;
        for tok in l.split(' ').skip(3) {
            let (name, want) = tok.split_once('=').unwrap();
            let u: Vec<u16> = name.encode_utf16().collect();
            let p = match crate::state::find_property(|i| u.get(i).copied().unwrap_or(0)) {
                Ok(p) => p,
                Err(NOT_SUPPORTED) => {
                    // A name bcrypt.dll does not know (`ParameterSetNameList`).
                    assert_eq!(std::format!("st:{:#x}", asym::unknown_property(&k)), want, "{alg} {name}");
                    n += 1;
                    continue;
                }
                Err(e) => panic!("{alg} {name}: {e:#x}"),
            };
            let got = asym::key_property(&k, &[], p, 7);
            if let Some(st) = want.strip_prefix("st:") {
                assert_eq!(status(got), st, "{alg} {name}");
            } else if let Some(s) = want.strip_prefix("str:") {
                let shown = show(&k, p);
                assert_eq!(std::format!("{shown}\\u0000"), s.split(':').next().unwrap(), "{alg} {name}");
            } else if want.starts_with("cb:8:") {
                assert!(matches!(got, Ok(Answered::Fixed(Answer::Handle(7)))), "{alg} {name}");
            } else {
                assert_eq!(show(&k, p), want.split(':').next().unwrap(), "{alg} {name}");
            }
            n += 1;
        }
        assert!(n > 30, "{alg}: {n} properties");
    }
}
