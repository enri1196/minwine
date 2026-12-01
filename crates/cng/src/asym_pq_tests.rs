//! Host tests of ML-DSA and ML-KEM (M9 Task 38 slice 2b, D621 item 4, D624
//! items 1 and 9): native runs r1's and r2's fixtures (their printed seeds
//! give their printed public keys and blobs), seed and expanded blobs round
//! tripped, r1's blob, property, parameter-set and KEM statuses line by
//! line, and the NIST ACVP ML-KEM and ML-DSA vectors of `asym_pq_vectors.rs`
//! (generated from the fetched files) through minwine's paths.

use crate::asym::pq::{self, Mode, Set};
use crate::asym::{self, Answered, Blob, Family, Hash, Key, Rng, SetKey, Stage};
use crate::asym_pq_vectors as v;
use crate::curves::fnv;
use crate::hash::HashAlg;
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

fn line(run: &'static str, key: &str) -> &'static str {
    let p = std::format!("observe {key} ");
    run.lines().find(|l| l.starts_with(&p)).unwrap_or_else(|| panic!("no {key}"))
}

fn r1(key: &str) -> &'static str {
    line(R1, key)
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let p = std::format!("{name}=");
    line.split(' ').find_map(|w| w.strip_prefix(p.as_str())).unwrap_or_else(|| panic!("no {name} in {line}"))
}

fn st(v: &str) -> u32 {
    u32::from_str_radix(v.trim_start_matches("0x"), 16).unwrap()
}

fn sts(e: u32) -> String {
    std::format!("{e:#x}")
}

fn status<T>(r: Result<T, u32>) -> String {
    sts(r.err().unwrap_or(0))
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

/// What the probe's `khl` prints: full hex up to 1024 bytes, else
/// `len:<n>:fnv:<hash>`.
fn khl(b: &[u8]) -> String {
    if b.len() <= 1024 { hex(b) } else { std::format!("len:{}:fnv:{:#x}", b.len(), fnv(b)) }
}

fn sha256(b: &[u8]) -> String {
    use digest::Digest;
    hex(&sha2::Sha256::digest(b))
}

fn handle(name: &str) -> crate::state::State {
    crate::state::State::open(tables::alg_index(name).unwrap(), 0)
}

fn import(alg: &str, b: Blob, input: &[u8], flags: u32) -> Result<(Key, Vec<u8>), u32> {
    asym::import(&handle(alg), b, input, flags)
}

/// The fixtures: tag, algorithm, set, public, private and seed blob types.
const FIXTURES: [(&str, &str, Set, Blob, Blob, Blob); 6] = [
    ("mldsa44", "ML-DSA", Set::MlDsa44, Blob::PqDsaPublic, Blob::PqDsaPrivate, Blob::PqDsaSeed),
    ("mldsa65", "ML-DSA", Set::MlDsa65, Blob::PqDsaPublic, Blob::PqDsaPrivate, Blob::PqDsaSeed),
    ("mldsa87", "ML-DSA", Set::MlDsa87, Blob::PqDsaPublic, Blob::PqDsaPrivate, Blob::PqDsaSeed),
    ("mlkem512", "ML-KEM", Set::MlKem512, Blob::MlKemPublic, Blob::MlKemPrivate, Blob::MlKemSeed),
    ("mlkem768", "ML-KEM", Set::MlKem768, Blob::MlKemPublic, Blob::MlKemPrivate, Blob::MlKemSeed),
    ("mlkem1024", "ML-KEM", Set::MlKem1024, Blob::MlKemPublic, Blob::MlKemPrivate, Blob::MlKemSeed),
];

/// The fixture `tag` of `run`, imported from its printed seed blob.
fn fixture(run: &'static str, tag: &str) -> (Key, Vec<u8>, Vec<u8>) {
    let l = line(run, &std::format!("fixture-{tag}"));
    let seed = unhex(field(l, "blob"));
    let f = FIXTURES.iter().find(|f| f.0 == tag).unwrap();
    let (k, m) = import(f.1, f.5, &seed, 0).unwrap_or_else(|e| panic!("{tag}: {e:#x}"));
    (k, m, seed)
}

fn blob_name(b: Blob) -> &'static str {
    match b {
        Blob::PqDsaPublic => "PQDSAPUBLICBLOB",
        Blob::PqDsaPrivate => "PQDSAPRIVATEBLOB",
        Blob::PqDsaSeed => "PQDSAPRIVATESEEDBLOB",
        Blob::MlKemPublic => "MLKEMPUBLICBLOB",
        Blob::MlKemPrivate => "MLKEMPRIVATEBLOB",
        Blob::MlKemSeed => "MLKEMPRIVATESEEDBLOB",
        _ => "RSAPUBLICBLOB",
    }
}

// ------------------------------------------------------------ fixtures and blobs

#[test]
fn fixture_seeds_give_the_printed_public_keys_in_both_runs() {
    for run in [R1, R2] {
        for &(tag, _, set, public, _, seed_type) in &FIXTURES {
            let l = line(run, &std::format!("fixture-{tag}"));
            let (k, m, seed) = fixture(run, tag);
            assert_eq!(k.stage, Stage::Private);
            assert_eq!(pq::Set::of_flags(k.flags), Some(set));
            assert_eq!(seed.len().to_string(), field(l, "len"), "{tag}");
            assert_eq!(hex(&asym::export(&k, &m, seed_type).unwrap()), hex(&seed), "{tag} seed re-export");
            let p = asym::export(&k, &m, public).unwrap();
            assert_eq!(p.len().to_string(), field(l, "publen"), "{tag}");
            assert_eq!(khl(&p), field(l, "pub"), "{tag} public key");
        }
    }
}

#[test]
fn r1_exports_follow_line_by_line() {
    for &(tag, alg, _, public, private, seed) in &FIXTURES {
        let (k, m, _) = fixture(R1, tag);
        for b in [public, private, seed, Blob::RsaPublic] {
            let key = std::format!("pqblob-{tag}-{}-export", blob_name(b));
            let l = r1(&key);
            let got = asym::export(&k, &m, b);
            // A failed export answers 0 in *pcbResult (`query-res=0`).
            assert!(asym::writes_zero_size(&k));
            if st(field(l, "query")) != SUCCESS {
                assert_eq!(status(got), field(l, "query"), "{key}");
                assert_eq!(field(l, "query-res"), "0");
                continue;
            }
            let out = got.unwrap();
            assert_eq!(out.len().to_string(), field(l, "query-res"), "{key}");
            assert_eq!(sts(asym::short_status(b)), field(l, "short"), "{key}");
            assert_eq!(field(l, "short-res"), "0", "{key}");
            assert_eq!(khl(&out), field(l, "blob"), "{key}");
            assert_eq!(sts(u32::from_le_bytes(out[..4].try_into().unwrap())), field(l, "magic"), "{key}");
            let (k2, m2) = import(alg, b, &out, 0).unwrap();
            assert_eq!(field(l, "reimport"), "0x0");
            assert_eq!(asym::export(&k2, &m2, b).unwrap(), out, "{key} reexport-same");
        }
        // The layout line.
        let l = r1(&std::format!("pqblob-{tag}-layout"));
        let p = asym::export(&k, &m, public).unwrap();
        let s = asym::export(&k, &m, seed).unwrap();
        let v = asym::export(&k, &m, private).unwrap();
        let w = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        assert_eq!(sts(w(&p, 0)), field(l, "pub-magic"));
        assert_eq!(w(&p, 4).to_string(), field(l, "cbpset"));
        assert_eq!(w(&p, 8).to_string(), field(l, "cbkey"));
        let name: String = p[12..12 + w(&p, 4) as usize - 2].iter().step_by(2).map(|&c| c as char).collect();
        assert_eq!(name, field(l, "pset"));
        assert_eq!(sts(w(&s, 0)), field(l, "seed-magic"));
        assert_eq!(w(&s, 8).to_string(), field(l, "seed-cbkey"));
        assert_eq!(sts(w(&v, 0)), field(l, "priv-magic"));
        assert_eq!(w(&v, 8).to_string(), field(l, "priv-cbkey"));
        // The expanded private blob imported: the same public key, no seed.
        let l = r1(&std::format!("pqblob-{tag}-private-import"));
        let (k2, m2) = import(alg, private, &v, 0).unwrap();
        assert_eq!(field(l, "import"), "0x0");
        assert_eq!(status(asym::export(&k2, &m2, seed)), field(l, "export-seed"), "{tag}");
        assert_eq!(asym::export(&k2, &m2, public).unwrap(), p);
        assert_eq!(field(l, "public-same"), "yes");
        // ... and its expanded blob round trips.
        assert_eq!(asym::export(&k2, &m2, private).unwrap(), v);
    }
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

#[test]
fn r1_malformed_blobs_follow_line_by_line() {
    for &(tag, alg, _, public, _, seed) in &FIXTURES {
        let (k, m, _) = fixture(R1, tag);
        let l = r1(&std::format!("pqblob-{tag}-malformed"));
        let eb = asym::export(&k, &m, public).unwrap();
        let eb2 = asym::export(&k, &m, seed).unwrap();
        let pn = eb.len();
        let cps = u32::from_le_bytes(eb[4..8].try_into().unwrap()) as usize;
        let ck = u32::from_le_bytes(eb[8..12].try_into().unwrap());
        let imp = |t: Blob, b: &[u8]| status(import(alg, t, b, 0));
        assert_eq!(imp(public, &eb[..11]), field(l, "cb11"), "{tag}");
        assert_eq!(imp(public, &eb[..pn - 1]), field(l, "cb-minus1"), "{tag}");
        let mut plus = eb.clone();
        plus.push(0xCC);
        assert_eq!(imp(public, &plus), field(l, "cb-plus1"), "{tag}");
        let mut mb = eb.clone();
        put32(&mut mb, 4, cps as u32 - 1);
        assert_eq!(imp(public, &mb), field(l, "cbpset-odd"), "{tag}");
        let mut mb = eb.clone();
        mb[12 + cps - 2] = b'7';
        assert_eq!(imp(public, &mb), field(l, "pset-no-nul"), "{tag}");
        let mut mb = eb.clone();
        mb[12] = if mb[12] == b'4' { b'5' } else { b'4' };
        assert_eq!(imp(public, &mb), field(l, "pset-other"), "{tag}");
        let mut mb = eb.clone();
        put32(&mut mb, 8, ck - 1);
        assert_eq!(imp(public, &mb[..pn - 1]), field(l, "cbkey-minus1"), "{tag}");
        let mut mb = eb.clone();
        mb[..4].copy_from_slice(&eb2[..4]);
        assert_eq!(imp(public, &mb), field(l, "seed-magic-on-public"), "{tag}");
        assert_eq!(imp(seed, &eb), field(l, "public-as-seed-type"), "{tag}");
        let mut mb = eb2.clone();
        let sck = u32::from_le_bytes(eb2[8..12].try_into().unwrap());
        put32(&mut mb, 8, sck - 1);
        assert_eq!(imp(seed, &mb[..eb2.len() - 1]), field(l, "seed-cbkey-minus1"), "{tag}");
    }
}

#[test]
fn r1_fips203_checks_and_cross_imports_follow() {
    let (k, m, _) = fixture(R1, "mlkem768");
    let l = r1("pqblob-mlkem768-fips203-checks");
    let eb = asym::export(&k, &m, Blob::MlKemPublic).unwrap();
    let cps = u32::from_le_bytes(eb[4..8].try_into().unwrap()) as usize;
    let mut mb = eb.clone();
    mb[12 + cps] = 0xFF;
    mb[12 + cps + 1] |= 0x0F;
    assert_eq!(status(import("ML-KEM", Blob::MlKemPublic, &mb, 0)), field(l, "ek-coefficient-fff"));
    let dk = asym::export(&k, &m, Blob::MlKemPrivate).unwrap();
    let n = dk.len();
    let mut mb = dk.clone();
    mb[n - 33] ^= 1;
    assert_eq!(status(import("ML-KEM", Blob::MlKemPrivate, &mb, 0)), field(l, "dk-hash-changed"));
    let mut mb = dk.clone();
    mb[n - 1] ^= 1;
    assert_eq!(status(import("ML-KEM", Blob::MlKemPrivate, &mb, 0)), field(l, "dk-z-changed"));

    let (d, dm, _) = fixture(R1, "mldsa44");
    let l = r1("pqblob-cross");
    let eb = asym::export(&d, &dm, Blob::PqDsaPublic).unwrap();
    assert_eq!(status(import("ML-KEM", Blob::PqDsaPublic, &eb, 0)), field(l, "mldsa-into-mlkem"));
    assert_eq!(status(import("ML-KEM", Blob::MlKemPublic, &eb, 0)), field(l, "mldsa-as-mlkem-type"));
    assert_eq!(status(import("Composite-ML-DSA", Blob::PqDsaPublic, &eb, 0)), field(l, "mldsa-into-composite"));
}

// ------------------------------------------------------------ generation and properties

/// What the probe's `kprop` prints.
fn show(k: &Key, p: Prop) -> String {
    match asym::key_property(k, &[], p, 7) {
        Err(e) => std::format!("st:{e:#x}"),
        Ok(Answered::Fixed(Answer::Dword(v))) => v.to_string(),
        Ok(Answered::Fixed(Answer::Spelled(s, _))) => s.to_string(),
        Ok(Answered::Fixed(Answer::Handle(_))) => "alg".to_string(),
        Ok(other) => std::format!("{other:?}"),
    }
}

/// A `ParameterSetName` setter over `name` as UTF-16 units, `nul` counting
/// the NUL in cbInput.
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

#[test]
fn generation_lengths_flags_and_parameter_sets_follow_r1() {
    for alg in ["ML-DSA", "ML-KEM"] {
        let l = r1(&std::format!("gen-lengths-{alg}"));
        for w in l.split(' ').skip(2) {
            let (bits, want) = w.split_once('=').unwrap();
            assert_eq!(status(asym::generate(&handle(alg), bits.parse().unwrap(), 0)), want, "{alg} {bits}");
        }
    }
    let l = r1("gen-args");
    let k = asym::generate(&handle("ML-KEM"), 0, asym::NO_KEY_VALIDATION).unwrap();
    assert_eq!(field(l, "mlkem-no-key-validation"), "0x0");
    let k = asym::with(k, &set_pset(&k, "768", true).unwrap());
    assert_eq!(status(asym::finalize_check(&k, 0)), field(l, "mlkem-no-key-validation-fin"));
    assert_eq!(status(asym::generate(&handle("ML-DSA"), 0, asym::NO_KEY_VALIDATION)), "0xc000000d");

    for (t, alg, pset) in [
        ("mldsa-none", "ML-DSA", None),
        ("mldsa-44", "ML-DSA", Some("44")),
        ("mldsa-ML-DSA-44", "ML-DSA", Some("ML-DSA-44")),
        ("mldsa-768", "ML-DSA", Some("768")),
        ("mldsa-SHA2-128s", "ML-DSA", Some("SHA2-128s")),
        ("mlkem-none", "ML-KEM", None),
        ("mlkem-768", "ML-KEM", Some("768")),
        ("mlkem-44", "ML-KEM", Some("44")),
        ("mlkem-768-P256", "ML-KEM", Some("768-P256")),
    ] {
        let l = r1(&std::format!("gen-pset-{t}"));
        let mut k = asym::generate(&handle(alg), 0, 0).unwrap();
        assert_eq!(field(l, "gen"), "0x0");
        assert_eq!(
            std::format!("st:{}", status(asym::property(&k, Prop::ParameterSetName, 7))),
            field(l, "pset-before")
        );
        if let Some(p) = pset {
            let r = set_pset(&k, p, true);
            assert_eq!(status(r.clone()), field(l, "set"), "{t}");
            assert_eq!(status(set_pset(&k, p, false)), field(l, "set-no-nul"), "{t}");
            if let Ok(c) = r {
                k = asym::with(k, &c);
            }
        }
        let fin = asym::finalize_check(&k, 0);
        assert_eq!(status(fin), field(l, "fin"), "{t}");
        if fin.is_ok() {
            let mut f = test_fill();
            let m = asym::finalize(&k, &mut Rng::new(&mut f)).unwrap();
            let k = Key { stage: Stage::Private, ..k };
            assert_eq!(show(&k, Prop::ParameterSetName), field(l, "pset"));
            assert_eq!(show(&k, Prop::KeyLength), field(l, "keylength"));
            assert_eq!(status(set_pset(&k, "65", true)), field(l, "set-final"));
            assert!(pq::parts(Set::of_flags(k.flags).unwrap(), &m).is_ok());
        }
    }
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

#[test]
fn properties_sizes_and_setters_follow_r1() {
    for tag in ["mldsa44", "mlkem768"] {
        let (k, _, _) = fixture(R1, tag);
        let l = r1(&std::format!("props-{tag}"));
        for w in l.split(' ').skip(2) {
            let (name, want) = w.split_once('=').unwrap();
            let Some(p) = Prop::from_name(name) else { continue };
            assert_eq!(show(&k, p), want, "props-{tag} {name}");
        }
        // Sizes: 0 is written first, a short buffer reports 0.
        let l = r1(&std::format!("props-{tag}-sizes"));
        assert!(asym::writes_zero_size(&k));
        let r = asym::property(&k, Prop::KeyLength, 7);
        assert_eq!(status(r), field(l, "keylength-null"));
        assert_eq!(r.map_or(0, |a| a.size()).to_string(), field(l, "cb"));
        assert_eq!(field(l, "cb3"), "0");
        let l = r1(&std::format!("props-{tag}-set"));
        for (name, p) in [
            ("KeyLength", Prop::KeyLength),
            ("ChainingMode", Prop::ChainingMode),
            ("IV", Prop::IV),
            ("ECCCurveName", Prop::ECCCurveName),
        ] {
            let r = asym::set_property(&k, p, 4, || 1024, |_| 0x41, || Ok(std::vec![0; 4]));
            assert_eq!(status(r), field(l, name), "props-{tag}-set {name}");
        }
        assert_eq!(status(set_pset(&k, "44", true)), field(l, "ParameterSetName"));
    }
}

// ------------------------------------------------------------ KEM

/// A source that hands out `bytes` (an ACVP vector's m).
fn fixed(bytes: Vec<u8>) -> impl FnMut(&mut [u8]) -> u32 {
    move |dst: &mut [u8]| {
        dst.copy_from_slice(&bytes[..dst.len()]);
        0
    }
}

#[test]
fn kem_sizes_round_trips_public_keys_and_implicit_rejection() {
    for (tag, set) in [("mlkem512", Set::MlKem512), ("mlkem768", Set::MlKem768), ("mlkem1024", Set::MlKem1024)] {
        let (k, m, _) = fixture(R1, tag);
        let l = r1(&std::format!("kem-{tag}"));
        assert_eq!(show(&k, Prop::KEMSharedSecretLength), field(l, "secret-length"));
        assert_eq!(show(&k, Prop::KEMCiphertextLength), field(l, "ciphertext-length"));
        assert_eq!(set.ciphertext_len().to_string(), field(l, "query-ct"));
        let mut f = test_fill();
        let (ct, secret) = pq::encapsulate(set, &m, &mut Rng::new(&mut f)).unwrap();
        assert_eq!(ct.len(), set.ciphertext_len());
        assert_eq!(pq::decapsulate(set, &m, &ct).unwrap(), secret);
        let mut bad = ct.clone();
        bad[0] ^= 1;
        let rejected = pq::decapsulate(set, &m, &bad).unwrap();
        assert_ne!(rejected, secret, "implicit rejection");
        assert_eq!(pq::decapsulate(set, &m, &ct[..ct.len() - 1]), Err(INVALID_BUFFER_SIZE));
        // The public-only key encapsulates but does not decapsulate.
        let pb = asym::export(&k, &m, Blob::MlKemPublic).unwrap();
        let (_, pm) = import("ML-KEM", Blob::MlKemPublic, &pb, 0).unwrap();
        let l = r1(&std::format!("kem-{tag}-public-only"));
        let r = pq::encapsulate(set, &pm, &mut Rng::new(&mut f));
        assert_eq!(status(r.clone()), field(l, "encaps"));
        let (ct2, s2) = r.unwrap();
        assert_eq!(status(pq::decapsulate(set, &pm, &ct2)), field(l, "decaps"));
        // An expanded key decapsulates as the seeded one.
        let dk = asym::export(&k, &m, Blob::MlKemPrivate).unwrap();
        let (_, em) = import("ML-KEM", Blob::MlKemPrivate, &dk, 0).unwrap();
        assert_eq!(pq::decapsulate(set, &em, &ct2).unwrap(), s2);
        assert_eq!(pq::decapsulate(set, &em, &bad).unwrap(), rejected);
    }
}

fn kem_set(n: u16) -> Set {
    match n {
        512 => Set::MlKem512,
        768 => Set::MlKem768,
        _ => Set::MlKem1024,
    }
}

fn dsa_set(n: u16) -> Set {
    match n {
        44 => Set::MlDsa44,
        65 => Set::MlDsa65,
        _ => Set::MlDsa87,
    }
}

/// A blob of `key` under `magic` for set `s`.
fn pq_blob(s: Set, magic: u32, key: &[u8]) -> Vec<u8> {
    let name: Vec<u8> = s.name().encode_utf16().chain([0]).flat_map(|u| u.to_le_bytes()).collect();
    let mut b = Vec::new();
    b.extend_from_slice(&magic.to_le_bytes());
    b.extend_from_slice(&(name.len() as u32).to_le_bytes());
    b.extend_from_slice(&(key.len() as u32).to_le_bytes());
    b.extend_from_slice(&name);
    b.extend_from_slice(key);
    b
}

#[test]
fn acvp_mlkem_keygen_encaps_decaps_and_key_checks() {
    for &(n, d, z, ek, dk) in v::MLKEM_KEYGEN {
        let s = kem_set(n);
        let seed = [unhex(d), unhex(z)].concat();
        let (k, m) = import("ML-KEM", Blob::MlKemSeed, &pq_blob(s, pq::magic::KEM_SEED, &seed), 0).unwrap();
        let p = pq::parts(s, &m).unwrap();
        assert_eq!(sha256(p.public), ek, "keyGen ek");
        assert_eq!(sha256(p.private.unwrap()), dk, "keyGen dk");
        assert_eq!(k.stage, Stage::Private);
    }
    for &(n, ek, msg, c, key) in v::MLKEM_ENCAPS {
        let s = kem_set(n);
        let (_, m) = import("ML-KEM", Blob::MlKemPublic, &pq_blob(s, pq::magic::KEM_PUBLIC, &unhex(ek)), 0).unwrap();
        let mut f = fixed(unhex(msg));
        let (ct, k) = pq::encapsulate(s, &m, &mut Rng::new(&mut f)).unwrap();
        assert_eq!(sha256(&ct), c, "encapsulation c");
        assert_eq!(hex(&k), key, "encapsulation K");
    }
    for &(n, dk, c, key) in v::MLKEM_DECAPS {
        let s = kem_set(n);
        let (_, m) = import("ML-KEM", Blob::MlKemPrivate, &pq_blob(s, pq::magic::KEM_PRIVATE, &unhex(dk)), 0).unwrap();
        assert_eq!(hex(&pq::decapsulate(s, &m, &unhex(c)).unwrap()), key, "decapsulation K");
    }
    for &(n, dk, passes) in v::MLKEM_DK_CHECK {
        let s = kem_set(n);
        let r = import("ML-KEM", Blob::MlKemPrivate, &pq_blob(s, pq::magic::KEM_PRIVATE, &unhex(dk)), 0);
        assert_eq!(r.err(), (!passes).then_some(UNSUCCESSFUL), "dk check");
    }
    for &(n, ek, passes) in v::MLKEM_EK_CHECK {
        let s = kem_set(n);
        let r = import("ML-KEM", Blob::MlKemPublic, &pq_blob(s, pq::magic::KEM_PUBLIC, &unhex(ek)), 0);
        assert_eq!(r.err(), (!passes).then_some(UNSUCCESSFUL), "ek check");
    }
}

// ------------------------------------------------------------ ML-DSA

#[test]
fn acvp_mldsa_keygen() {
    for &(n, seed, pk, sk) in v::MLDSA_KEYGEN {
        let s = dsa_set(n);
        let (k, m) = import("ML-DSA", Blob::PqDsaSeed, &pq_blob(s, pq::magic::DSA_SEED, &unhex(seed)), 0).unwrap();
        let p = pq::parts(s, &m).unwrap();
        assert_eq!(sha256(p.public), pk, "keyGen pk");
        assert_eq!(sha256(p.private.unwrap()), sk, "keyGen sk");
        assert_eq!(asym::property(&k, Prop::KeyLength, 0), Ok(Answer::Dword(8 * s.private_len() as u32)));
        // The expanded key re-imported gives the same public key.
        let (_, m2) =
            import("ML-DSA", Blob::PqDsaPrivate, &pq_blob(s, pq::magic::DSA_PRIVATE, p.private.unwrap()), 0).unwrap();
        assert_eq!(pq::parts(s, &m2).unwrap().public, p.public);
    }
}

fn prehash(name: &str, msg: &[u8]) -> (Hash, Vec<u8>) {
    use digest::{Digest, ExtendableOutput, Update, XofReader};
    fn xof<D: Default + Update + ExtendableOutput>(msg: &[u8], n: usize) -> Vec<u8> {
        let mut d = D::default();
        d.update(msg);
        let mut out = std::vec![0u8; n];
        d.finalize_xof().read(&mut out);
        out
    }
    match name {
        "SHA256" => (Hash::Plain(HashAlg::Sha256), sha2::Sha256::digest(msg).to_vec()),
        "SHA384" => (Hash::Plain(HashAlg::Sha384), sha2::Sha384::digest(msg).to_vec()),
        "SHA512" => (Hash::Plain(HashAlg::Sha512), sha2::Sha512::digest(msg).to_vec()),
        "SHA3-256" => (Hash::Plain(HashAlg::Sha3_256), sha3::Sha3_256::digest(msg).to_vec()),
        "SHA3-384" => (Hash::Plain(HashAlg::Sha3_384), sha3::Sha3_384::digest(msg).to_vec()),
        "SHA3-512" => (Hash::Plain(HashAlg::Sha3_512), sha3::Sha3_512::digest(msg).to_vec()),
        "SHAKE128" => (Hash::Shake128, xof::<shake::Shake128>(msg, 32)),
        "SHAKE256" => (Hash::Shake256, xof::<shake::Shake256>(msg, 64)),
        _ => panic!("{name}"),
    }
}

#[test]
fn acvp_mldsa_sigver_through_minwine_verification() {
    let (mut pure, mut pre, mut mu) = (0, 0, 0);
    for &(n, mode, pk, msg, ctx, hash, sig, passes) in v::MLDSA_SIGVER {
        let s = dsa_set(n);
        let (k, m) = import("ML-DSA", Blob::PqDsaPublic, &pq_blob(s, pq::magic::DSA_PUBLIC, &unhex(pk)), 0).unwrap();
        assert_eq!(k.stage, Stage::Public);
        let (msg, ctx, sig) = (unhex(msg), unhex(ctx), unhex(sig));
        let r = match mode {
            "pure" => {
                pure += 1;
                pq::verify(s, &m, Mode::Pure(&ctx), &msg, &sig)
            }
            "prehash" => {
                pre += 1;
                let (h, ph) = prehash(hash, &msg);
                pq::verify(s, &m, Mode::PreHash(&ctx, h), &ph, &sig)
            }
            _ => {
                mu += 1;
                pq::verify(s, &m, Mode::Mu, &msg, &sig)
            }
        };
        assert_eq!(r.err(), (!passes).then_some(asym::INVALID_SIGNATURE), "sigVer {n} {mode} {hash}");
    }
    assert!(pure >= 9 && pre >= 9 && mu >= 9);
}

#[test]
fn mldsa_verification_argument_statuses() {
    let &(n, _, pk, msg, ctx, _, sig, _) = v::MLDSA_SIGVER.iter().find(|t| t.1 == "pure" && t.7).unwrap();
    let s = dsa_set(n);
    let (_, m) = import("ML-DSA", Blob::PqDsaPublic, &pq_blob(s, pq::magic::DSA_PUBLIC, &unhex(pk)), 0).unwrap();
    let (msg, ctx, sig) = (unhex(msg), unhex(ctx), unhex(sig));
    assert_eq!(pq::verify(s, &m, Mode::Pure(&ctx), &msg, &sig), Ok(()));
    assert_eq!(pq::verify(s, &m, Mode::Pure(&ctx), &msg, &sig[..sig.len() - 1]), Err(INVALID_PARAMETER));
    assert_eq!(pq::verify(s, &m, Mode::Pure(&[0; 256]), &msg, &sig), Err(INVALID_PARAMETER));
    assert_eq!(pq::verify(s, &m, Mode::Pure(&[]), &msg, &sig), Err(asym::INVALID_SIGNATURE));
    assert_eq!(pq::verify(s, &m, Mode::Mu, &msg[..63.min(msg.len())], &sig), Err(INVALID_PARAMETER));
    let sha1 = Hash::Plain(HashAlg::Sha1);
    assert_eq!(pq::verify(s, &m, Mode::PreHash(&ctx, sha1), &[0; 20], &sig), Err(NOT_SUPPORTED));
    let sha256 = Hash::Plain(HashAlg::Sha256);
    assert_eq!(pq::verify(s, &m, Mode::PreHash(&ctx, sha256), &[0; 31], &sig), Err(INVALID_PARAMETER));
    assert_eq!(pq::verify(s, &m, Mode::PreHash(&ctx, sha256), &[0; 32], &sig), Err(asym::INVALID_SIGNATURE));
    // The family of the handle.
    assert_eq!(Family::of_alg(tables::alg_index("ML-DSA").unwrap()), Some(Family::MlDsa));
}
