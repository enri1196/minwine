//! The host side of `tests/guest-progs/m9_bcrypt_asym.c` (M9 Task 38, D621
//! items 5 and 6): the case's `R3` rows are native run r3's lines, exactly
//! as the awk line above them prints them ([`the_asym_case_embeds_r3`]), and
//! its `MW` rows are outputs of minwine's own code that Windows must accept
//! in the case's native run ([`the_asym_case_embeds_minwine_outputs`]): an
//! RSA 1024 key with PKCS#1 v1.5 and PSS signatures, PKCS#1 and OAEP
//! ciphertexts and a raw encryption; ECDSA signatures on eight curves; DSA
//! 1024 and 2048 signatures; ECDH, X25519 and DH private keys with a peer's
//! public key and the `TRUNCATE` value; ML-KEM-768 and Composite-ML-KEM
//! ciphertexts with their secrets (and the implicit-rejection secret of the
//! ciphertext with its first byte flipped); ML-DSA-44 signatures made with
//! the `ml-dsa` crate (pure with and without a context, external mu); and
//! the Composite-ML-DSA signatures of
//! [`crate::asym_composite_tests::minwine_signatures`]. Every key and every
//! randomized output comes from a fixed test source (SHA-256 of a label and
//! a counter), so the rows are the same on every run; each is checked here
//! with minwine's own code first.
//!
//! To rewrite the rows after a change: `CNG_WRITE_ASYM_CASE=1 cargo test -p
//! cng --lib asym_case_tests` (the C file's generator line).

use crate::asym::composite;
use crate::asym::rsa::{self, Crypt, Form, Scheme};
use crate::asym::{Blob, Family, Hash, Rng, dh, dsa, ecc, pq, secret};
use crate::curves::{self, MODELLED};
use crate::hash::HashAlg;
use std::string::String;
use std::vec::Vec;

const CASE: &str = include_str!("../../../tests/guest-progs/m9_bcrypt_asym.c");
const R3: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r3-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| std::format!("{x:02x}")).collect()
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| i as u8).collect()
}

/// A deterministic source: SHA-256 of `label` and a counter.
fn test_fill(label: &'static str) -> impl FnMut(&mut [u8]) -> u32 {
    use digest::Digest;
    let mut ctr = 0u64;
    move |dst: &mut [u8]| {
        for chunk in dst.chunks_mut(32) {
            let mut h = sha2::Sha256::new();
            h.update(b"m9_bcrypt_asym ");
            h.update(label.as_bytes());
            h.update(ctr.to_le_bytes());
            ctr += 1;
            chunk.copy_from_slice(&h.finalize()[..chunk.len()]);
        }
        0
    }
}

/// Run `f` with a fresh source over `label`.
fn with_rng<T>(label: &'static str, f: impl FnOnce(&mut Rng) -> T) -> T {
    let mut fill = test_fill(label);
    let mut rng = Rng::new(&mut fill);
    f(&mut rng)
}

const SHA256: Hash = Hash::Plain(HashAlg::Sha256);

// ------------------------------------------------------------ RSA

fn rsa_row() -> String {
    let m = with_rng("rsa1024", |r| rsa::generate(1024, r)).unwrap();
    let full = rsa::export(&m, Form::Full).unwrap();
    let public = rsa::export(&m, Form::Public).unwrap();
    let h = pattern(32);
    let pkcs1 = with_rng("rsa-pkcs1", |r| rsa::sign(&m, Scheme::Pkcs1(Some(SHA256)), &h, r)).unwrap();
    let pss = with_rng("rsa-pss", |r| rsa::sign(&m, Scheme::Pss(SHA256, 32), &h, r)).unwrap();
    assert_eq!(rsa::verify(&m, Scheme::Pkcs1(Some(SHA256)), &h, &pkcs1), Ok(()));
    assert_eq!(rsa::verify(&m, Scheme::Pss(SHA256, 32), &h, &pss), Ok(()));
    // PKCS#1 v1.5 signing is deterministic: Windows' signature with this key
    // must be these bytes.
    assert_eq!(with_rng("rsa-again", |r| rsa::sign(&m, Scheme::Pkcs1(Some(SHA256)), &h, r)).unwrap(), pkcs1);
    let msg = pattern(16);
    let oaep = Crypt::Oaep(SHA256, std::boxed::Box::new([]));
    let oaep_label = Crypt::Oaep(Hash::Plain(HashAlg::Sha1), b"label".to_vec().into_boxed_slice());
    let ct_pkcs1 = with_rng("rsa-enc-pkcs1", |r| rsa::encrypt(&m, &Crypt::Pkcs1, &msg, r)).unwrap();
    let ct_oaep = with_rng("rsa-enc-oaep", |r| rsa::encrypt(&m, &oaep, &msg, r)).unwrap();
    let ct_label = with_rng("rsa-enc-oaep-label", |r| rsa::encrypt(&m, &oaep_label, &msg, r)).unwrap();
    // Raw RSA of the probe's value (pattern with its first byte zeroed).
    let mut raw_in = pattern(128);
    raw_in[0] = 0;
    let raw = with_rng("rsa-raw", |r| rsa::encrypt(&m, &Crypt::Raw, &raw_in, r)).unwrap();
    with_rng("rsa-dec", |r| {
        assert_eq!(rsa::decrypt(&m, &Crypt::Pkcs1, &ct_pkcs1, r).unwrap(), msg);
        assert_eq!(rsa::decrypt(&m, &oaep, &ct_oaep, r).unwrap(), msg);
        assert_eq!(rsa::decrypt(&m, &oaep_label, &ct_label, r).unwrap(), msg);
        assert_eq!(rsa::decrypt(&m, &Crypt::Raw, &raw, r).unwrap(), raw_in);
    });
    std::format!(
        "mw-rsa1024 private={} public={} pkcs1-sha256={} pss-sha256-32={} pkcs1-ct={} oaep-sha256-ct={} \
         oaep-sha1-label-ct={} raw={}",
        hex(&full),
        hex(&public),
        hex(&pkcs1),
        hex(&pss),
        hex(&ct_pkcs1),
        hex(&ct_oaep),
        hex(&ct_label),
        hex(&raw)
    )
}

// ------------------------------------------------------------ ECDSA

/// The curves of the case's ECDSA rows: (BCrypt algorithm, curve name for
/// `ECCCurveName` or "-", modelled name, label, hash length).
const ECDSA: [(&str, &str, &str, &str, usize); 8] = [
    ("ECDSA_P256", "-", "nistP256", "ecdsa-p256", 32),
    ("ECDSA_P384", "-", "nistP384", "ecdsa-p384", 48),
    ("ECDSA_P521", "-", "nistP521", "ecdsa-p521", 64),
    ("ECDSA", "secP256k1", "secP256k1", "ecdsa-secP256k1", 32),
    ("ECDSA", "brainpoolP384r1", "brainpoolP384r1", "ecdsa-brainpoolP384r1", 48),
    ("ECDSA", "nistP192", "nistP192", "ecdsa-nistP192", 20),
    ("ECDSA", "secP160r1", "secP160r1", "ecdsa-secP160r1", 20),
    ("ECDSA", "brainpoolP512r1", "brainpoolP512r1", "ecdsa-brainpoolP512r1", 64),
];

fn ecdsa_rows() -> Vec<String> {
    let mut v = Vec::new();
    for (alg, curve, name, label, hlen) in ECDSA {
        let c = curves::by_name(name).unwrap();
        let id = MODELLED[c].id;
        let f = ecc::field_len(id);
        let m = with_rng(label, |r| ecc::generate(id, r)).unwrap();
        let public = ecc::export(Family::Ecdsa, c, &m, ecc::Form::Public).unwrap();
        let h = pattern(hlen);
        let sig = with_rng(label, |r| ecc::sign(id, &m[2 * f..3 * f], &h, r)).unwrap();
        assert_eq!(ecc::verify(id, &m[..2 * f], &h, &sig), Ok(()), "{name}");
        v.push(std::format!(
            "mw-{label} alg={alg} curve={curve} hlen={hlen} public={} sig={}",
            hex(&public),
            hex(&sig)
        ));
    }
    v
}

// ------------------------------------------------------------ DSA

fn dsa_rows() -> Vec<String> {
    let mut v = Vec::new();
    for (bits, hlen, label) in [(1024u32, 20usize, "dsa1024"), (2048, 32, "dsa2048")] {
        let m = with_rng(label, |r| dsa::generate(bits, None, r)).unwrap();
        let public = dsa::export(&m, false).unwrap();
        let h = pattern(hlen);
        let sig = with_rng(label, |r| dsa::sign(&m, &h, r)).unwrap();
        assert_eq!(dsa::verify(&m, &h, &sig), Ok(()), "{label}");
        v.push(std::format!("mw-{label} public={} hlen={hlen} sig={}", hex(&public), hex(&sig)));
    }
    v
}

// ------------------------------------------------------------ agreement

/// `BCryptDeriveKey(TRUNCATE)` of Z at its full length: Z reversed.
fn truncate(z: &[u8]) -> Vec<u8> {
    let plan = secret::Plan { how: secret::How::Truncate, out_len: z.len() as u32 };
    let mut out = std::vec![0u8; z.len()];
    secret::run(&plan, z, &[], &mut out);
    out
}

fn agree_rows() -> Vec<String> {
    let mut v = Vec::new();
    for (alg, curve, name, label) in [
        ("ECDH_P256", "-", "nistP256", "ecdh-p256"),
        ("ECDH_P384", "-", "nistP384", "ecdh-p384"),
        ("ECDH", "curve25519", "curve25519", "ecdh-curve25519"),
        ("ECDH", "secP256k1", "secP256k1", "ecdh-secP256k1"),
        ("ECDH", "brainpoolP256r1", "brainpoolP256r1", "ecdh-brainpoolP256r1"),
    ] {
        let c = curves::by_name(name).unwrap();
        let id = MODELLED[c].id;
        let f = ecc::field_len(id);
        let a = with_rng(label, |r| ecc::generate(id, r)).unwrap();
        let b = with_rng(label, |r| {
            ecc::generate(id, r).unwrap();
            ecc::generate(id, r)
        })
        .unwrap();
        let z = ecc::agree(id, &a[2 * f..3 * f], &b[..2 * f]).unwrap();
        assert_eq!(ecc::agree(id, &b[2 * f..3 * f], &a[..2 * f]).unwrap(), z, "{name}");
        let private = ecc::export(Family::Ecdh, c, &a, ecc::Form::Private).unwrap();
        let peer = ecc::export(Family::Ecdh, c, &b, ecc::Form::Public).unwrap();
        v.push(std::format!(
            "mw-agree-{label} alg={alg} curve={curve} private={} peer={} truncate={}",
            hex(&private),
            hex(&peer),
            hex(&truncate(&z))
        ));
    }
    // DH 2048 over RFC 7919's ffdhe2048 (the default group of a 2048-bit key).
    let a = with_rng("dh2048", |r| dh::generate(2048, None, r)).unwrap();
    let b = with_rng("dh2048-peer", |r| dh::generate(2048, Some(&a), r)).unwrap();
    let z = dh::agree(&a, &b).unwrap();
    assert_eq!(dh::agree(&b, &a).unwrap(), z);
    v.push(std::format!(
        "mw-agree-dh2048 alg=DH curve=- private={} peer={} truncate={}",
        hex(&dh::export(&a, true).unwrap()),
        hex(&dh::export(&b, false).unwrap()),
        hex(&truncate(&z))
    ));
    v
}

// ------------------------------------------------------------ ML-KEM

/// A ciphertext with its first byte flipped (the probe's tampering).
fn flipped(ct: &[u8]) -> Vec<u8> {
    let mut t = ct.to_vec();
    t[0] ^= 1;
    t
}

fn mlkem_rows() -> Vec<String> {
    let mut v = Vec::new();
    let s = pq::Set::MlKem768;
    let m = with_rng("mlkem768", |r| pq::generate(s, r)).unwrap();
    let seed = pq::export(s, &m, Blob::MlKemSeed).unwrap();
    let private = pq::export(s, &m, Blob::MlKemPrivate).unwrap();
    let (ct, secret) = with_rng("mlkem768-encaps", |r| pq::encapsulate(s, &m, r)).unwrap();
    assert_eq!(pq::decapsulate(s, &m, &ct).unwrap(), secret);
    let tampered = pq::decapsulate(s, &m, &flipped(&ct)).unwrap();
    assert_ne!(tampered, secret);
    v.push(std::format!(
        "mw-mlkem768 seed={} private={} ct={} secret={} tampered={}",
        hex(&seed),
        hex(&private),
        hex(&ct),
        hex(&secret),
        hex(&tampered)
    ));
    for (s, label) in [
        (composite::Set::MlKem768P256, "cmlkem-768-P256"),
        (composite::Set::MlKem768X25519, "cmlkem-768-X25519"),
        (composite::Set::MlKem1024P384, "cmlkem-1024-P384"),
    ] {
        let m = with_rng(label, |r| composite::generate(s, r)).unwrap();
        let seed = composite::export(s, &m, Blob::CompMlKemSeed).unwrap();
        let private = composite::export(s, &m, Blob::CompMlKemPrivate).unwrap();
        let (ct, secret) = with_rng(label, |r| composite::encapsulate(s, &m, r)).unwrap();
        assert_eq!(composite::decapsulate(s, &m, &ct).unwrap(), secret, "{label}");
        let tampered = composite::decapsulate(s, &m, &flipped(&ct)).unwrap();
        assert_ne!(tampered, secret);
        v.push(std::format!(
            "mw-{label} set={} seed={} private={} ct={} secret={} tampered={}",
            s.name(),
            hex(&seed),
            hex(&private),
            hex(&ct),
            hex(&secret),
            hex(&tampered)
        ));
    }
    v
}

// ------------------------------------------------------------ ML-DSA

/// ML-DSA-44 signatures made with the `ml-dsa` crate's deterministic
/// signing (FIPS 204 Algorithm 2 with rnd = 0): pure with an empty context,
/// pure with the context `minwine`, and external mu (μ of the message with
/// the empty context); the public key as minwine exports it from the seed.
fn mldsa_row() -> String {
    use ml_dsa::{MlDsa44, SigningKey};
    let seed: [u8; 32] = with_rng("mldsa44", |r| {
        let mut b = [0u8; 32];
        r.bytes(&mut b).unwrap();
        b
    });
    let m = pq::from_seed(pq::Set::MlDsa44, &seed).unwrap();
    let public = pq::export(pq::Set::MlDsa44, &m, Blob::PqDsaPublic).unwrap();
    let sk = SigningKey::<MlDsa44>::from_seed(&seed.into());
    let vk = ml_dsa::signature::Keypair::verifying_key(&sk);
    assert_eq!(&public[public.len() - 1312..], vk.encode().as_slice());
    let msg = b"minwine ml-dsa fixture".to_vec();
    let ctx = b"minwine".to_vec();
    let sig = sk.expanded_key().sign_deterministic(&msg, &[]).unwrap().encode();
    let sig_ctx = sk.expanded_key().sign_deterministic(&msg, &ctx).unwrap().encode();
    let mu = vk
        .compute_mu(
            |h| {
                digest::Update::update(h, &msg);
                Ok(())
            },
            &[],
        )
        .unwrap();
    let sig_mu = sk.expanded_key().sign_mu_deterministic(&mu).encode();
    // minwine verifies each (pure, pure with a context, external mu).
    let k = pq::Set::MlDsa44;
    assert_eq!(pq::verify(k, &m, pq::Mode::Pure(&[]), &msg, &sig), Ok(()));
    assert_eq!(pq::verify(k, &m, pq::Mode::Pure(&ctx), &msg, &sig_ctx), Ok(()));
    assert_eq!(pq::verify(k, &m, pq::Mode::Mu, &mu, &sig_mu), Ok(()));
    std::format!(
        "mw-mldsa44 public={} msg={} sig={} ctx={} sig-ctx={} mu={} sig-mu={}",
        hex(&public),
        hex(&msg),
        hex(&sig),
        hex(&ctx),
        hex(&sig_ctx),
        hex(&mu),
        hex(&sig_mu)
    )
}

/// The Composite-ML-DSA signatures of `minwine_signatures` (one row per
/// set: the empty context's signature and the context's).
fn cmldsa_rows() -> Vec<String> {
    let fx = crate::asym_composite_tests::minwine_signatures();
    let mut v = Vec::new();
    for pair in fx.chunks(2) {
        let (a, b) = (&pair[0], &pair[1]);
        assert!(a.ctx.is_empty() && !b.ctx.is_empty() && a.set == b.set && a.msg == b.msg);
        assert_eq!(a.public_blob, b.public_blob);
        v.push(std::format!(
            "mw-cmldsa-{} public={} msg={} sig={} ctx={} sig-ctx={}",
            a.set.name(),
            hex(&a.public_blob),
            hex(&a.msg),
            hex(&a.sig),
            hex(&b.ctx),
            hex(&b.sig)
        ));
    }
    v
}

/// Every `MW` row, in the case's order.
fn rows() -> Vec<String> {
    let mut v = std::vec![rsa_row()];
    v.extend(ecdsa_rows());
    v.extend(dsa_rows());
    v.extend(agree_rows());
    v.extend(mlkem_rows());
    v.push(mldsa_row());
    v.extend(cmldsa_rows());
    v
}

const MW_START: &str = "static const char *const MW[] = {\n";
const MW_END: &str = "};\n// END mw";

#[test]
fn the_asym_case_embeds_minwine_outputs() {
    let rows = rows();
    // Deterministic: the same twice.
    assert_eq!(rows, self::rows());
    let want: String = rows.iter().map(|r| std::format!("    \"{r}\",\n")).collect();
    let start = CASE.find(MW_START).unwrap() + MW_START.len();
    let end = CASE[start..].find(MW_END).unwrap() + start;
    if std::env::var_os("CNG_WRITE_ASYM_CASE").is_some() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/guest-progs/m9_bcrypt_asym.c");
        let now = std::fs::read_to_string(&path).unwrap();
        let s = now.find(MW_START).unwrap() + MW_START.len();
        let e = now[s..].find(MW_END).unwrap() + s;
        std::fs::write(&path, std::format!("{}{}{}", &now[..s], want, &now[e..])).unwrap();
        return;
    }
    assert!(
        CASE[start..end] == want,
        "the MW rows are stale: CNG_WRITE_ASYM_CASE=1 cargo test -p cng --lib asym_case_tests"
    );
}

#[test]
fn the_asym_case_embeds_r3() {
    // tests/guest-progs/m9_bcrypt_asym.c's R3 rows are r3's lines of the
    // replayed families, exactly as the awk line above them prints them.
    let awk = CASE.lines().find(|l| l.starts_with("//   awk -v F='")).unwrap();
    let fams: Vec<&str> = awk["//   awk -v F='".len()..].split('\'').next().unwrap().split_whitespace().collect();
    let start = CASE.find("static const char *const R3[] = {\n").unwrap() + "static const char *const R3[] = {\n".len();
    let end = CASE[start..].find("};\n// END r3").unwrap() + start;
    let rows: Vec<&str> = CASE[start..end].lines().collect();
    let mut want = Vec::new();
    let mut fam = "load";
    for l in R3.lines() {
        let l = l.trim_end_matches('\r');
        if let Some(b) = l.strip_prefix("observe begin-") {
            fam = b.split(' ').next().unwrap();
        }
        if let Some(rest) = l.strip_prefix("observe ")
            && fams.contains(&fam)
        {
            want.push(std::format!("    \"{}\",", rest.replace('\\', "\\\\").replace('"', "\\\"")));
        }
    }
    assert_eq!(rows.len(), want.len());
    for (a, b) in rows.iter().zip(&want) {
        assert_eq!(a, b);
    }
}

const R4: &str = include_str!(
    "../../../docs/m9-evidence/task38-bcrypt-asym-r4-windows/m9_bcrypt_asym_probe/m9_bcrypt_asym_probe-stdout.txt"
);
const R4_START: &str = "static const char *const R4C[] = {\n";
const R4_END: &str = "};\n// END r4";

#[test]
fn the_asym_case_embeds_r4_case1() {
    // tests/guest-progs/m9_bcrypt_asym.c's R4C rows are r4's lines of the
    // case1 family, as the awk line prints them with F=' case1 ' (D628
    // item 4).
    let mut want = String::new();
    let mut fam = "load";
    for l in R4.lines() {
        let l = l.trim_end_matches('\r');
        if let Some(b) = l.strip_prefix("observe begin-") {
            fam = b.split(' ').next().unwrap();
        }
        if let Some(rest) = l.strip_prefix("observe ")
            && fam == "case1"
        {
            want.push_str(&std::format!("    \"{}\",\n", rest.replace('\\', "\\\\").replace('"', "\\\"")));
        }
    }
    assert!(want.lines().count() > 20);
    if std::env::var_os("CNG_WRITE_ASYM_CASE").is_some() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/guest-progs/m9_bcrypt_asym.c");
        let now = std::fs::read_to_string(&path).unwrap();
        let s = now.find(R4_START).unwrap() + R4_START.len();
        let e = now[s..].find(R4_END).unwrap() + s;
        std::fs::write(&path, std::format!("{}{}{}", &now[..s], want, &now[e..])).unwrap();
        return;
    }
    let start = CASE.find(R4_START).unwrap() + R4_START.len();
    let end = CASE[start..].find(R4_END).unwrap() + start;
    assert!(
        CASE[start..end] == want,
        "the R4C rows are stale: CNG_WRITE_ASYM_CASE=1 cargo test -p cng --lib asym_case_tests"
    );
}
