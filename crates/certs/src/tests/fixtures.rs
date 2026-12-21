//! The guest cases `t46_trust`'s (D739), `m11_nested_signature`'s
//! (D1015) and `m11_authenticode_blob`'s (D1027) files: signed images made here, byte for byte the files in
//! their `tests/conformance/` directories. RSA PKCS #1
//! v1.5 and ECDSA (RFC 6979) signatures are deterministic, so the files
//! are reproducible. `CERTS_WRITE_FIXTURES=1 cargo test -p certs fixtures`
//! writes them; without it the test checks the committed ones.

use std::path::PathBuf;
use std::vec::Vec;

use super::*;
use crate::cert::Cert;
use crate::roots::{Anchor, Usages};
use crate::trust::{Policy, verify_file};

/// Every fixture: its file name and bytes.
fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let pki = Pki::standard();
    let expired = Pki::new(Key::root(), at(2020, 1, 1, 0, 0, 0), at(2021, 1, 1, 0, 0, 0));
    let other =
        Pki::named(Key::other_root(), "minwine Untrusted Root", 0xB0, at(2024, 1, 1, 0, 0, 0), at(2049, 1, 1, 0, 0, 0));
    let valid = sign(&image(), &pki, &[&pki.leaf, &pki.root], Stamp::None);
    let mut tampered = valid.clone();
    tampered[0x300] ^= 0x40;
    std::vec![
        ("root.cer", pki.root.clone()),
        ("valid.bin", valid),
        ("tampered.bin", tampered),
        ("unsigned.bin", image()),
        ("expired.bin", sign(&image(), &expired, &[&expired.leaf, &expired.root], Stamp::None)),
        (
            "stamped.bin",
            sign(&image(), &expired, &[&expired.leaf, &expired.root], Stamp::Rfc3161(at(2020, 6, 1, 12, 0, 0))),
        ),
        ("untrusted.bin", sign(&image(), &other, &[&other.leaf, &other.root], Stamp::None)),
    ]
}

/// `m11_nested_signature`'s: the test root, an image signed under it with
/// one nested signature by a self-signed RSA certificate (Streamline's
/// shape), and that certificate's key as `CNG_RSA_PUBLIC_KEY_BLOB`.
fn nested_fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let pki = Pki::standard();
    let key = Key::other_root();
    let cert = self_signed(&key, super::nested::NESTED_NAME);
    std::vec![
        ("root.cer", pki.root.clone()),
        ("nested.bin", super::nested::nested_file(&pki, &key, &cert)),
        ("nested-key.bin", super::nested::expected_blob(&key)),
    ]
}

/// `m11_authenticode_blob`'s (D1027): `t46_trust`'s valid image.
fn authenticode_fixtures() -> Vec<(&'static str, Vec<u8>)> {
    fixtures().into_iter().filter(|(name, _)| *name == "valid.bin").collect()
}

fn dir() -> PathBuf {
    case_dir("t46_trust")
}

fn case_dir(case: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance").join(case)
}

#[test]
fn guest_case_fixtures() {
    let write = std::env::var_os("CERTS_WRITE_FIXTURES").is_some();
    let all = fixtures().into_iter().map(|f| ("t46_trust", f));
    let all = all.chain(nested_fixtures().into_iter().map(|f| ("m11_nested_signature", f)));
    for (case, (name, bytes)) in all.chain(authenticode_fixtures().into_iter().map(|f| ("m11_authenticode_blob", f))) {
        let p = case_dir(case).join(name);
        if write {
            std::fs::write(&p, &bytes).unwrap();
        } else {
            let have = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert!(
                have == bytes,
                "{name} differs from what the test makes: CERTS_WRITE_FIXTURES=1 cargo test -p certs fixtures"
            );
        }
    }
}

/// What the guest case expects of each file, with its root trusted the
/// way the machine's store holds it.
#[test]
fn guest_case_verdicts() {
    let files = fixtures();
    let get = |n: &str| files.iter().find(|(f, _)| *f == n).unwrap().1.clone();
    let root = get("root.cer");
    let trusted = [Anchor { cert: Cert::parse(&root).unwrap(), usages: Usages::All }];
    let v =
        |f: &str, anchors: &[Anchor<'_>]| verify_file(&mut Rc, &get(f), anchors, &Policy::of_flags(0, now())).result;
    assert_eq!(v("valid.bin", &[]), crate::status::CERT_E_UNTRUSTEDROOT);
    assert_eq!(v("valid.bin", &trusted), 0);
    assert_eq!(v("tampered.bin", &trusted), crate::status::TRUST_E_BAD_DIGEST);
    assert_eq!(v("unsigned.bin", &trusted), crate::status::TRUST_E_NOSIGNATURE);
    assert_eq!(v("expired.bin", &trusted), crate::status::CERT_E_EXPIRED);
    assert_eq!(v("stamped.bin", &trusted), 0);
    assert_eq!(v("untrusted.bin", &trusted), crate::status::CERT_E_UNTRUSTEDROOT);
    // The thumbprint the case names the registry key after.
    let sha1: std::string::String =
        Rc.digest(HashAlg::Sha1, &[&root]).unwrap().as_bytes().iter().map(|b| std::format!("{b:02X}")).collect();
    let src = std::fs::read_to_string(dir().join("../../guest-progs/t46_trust.c")).unwrap();
    assert!(src.contains(&sha1), "t46_trust.c must name the root's thumbprint {sha1}");
    let src = std::fs::read_to_string(dir().join("../../guest-progs/m11_nested_signature.c")).unwrap();
    assert!(src.contains(&sha1), "m11_nested_signature.c must name the root's thumbprint {sha1}");
}

/// What `m11_nested_signature` expects, its root trusted as in
/// [`guest_case_verdicts`].
#[test]
fn nested_case_verdicts() {
    let files = nested_fixtures();
    let get = |n: &str| files.iter().find(|(f, _)| *f == n).unwrap().1.clone();
    let root = get("root.cer");
    let file = get("nested.bin");
    let trusted = [Anchor { cert: Cert::parse(&root).unwrap(), usages: Usages::All }];
    let v = |index, strong| {
        let mut p = Policy::of_flags(0, now());
        p.index = index;
        p.strong = strong;
        verify_file(&mut Rc, &file, &trusted, &p).result
    };
    assert_eq!(crate::trust::secondary_count(&file), 1);
    assert_eq!(v(0, None), 0);
    assert_eq!(v(0, Some(crate::trust::Strong::Sign)), 0);
    assert_eq!(v(1, None), crate::status::CERT_E_UNTRUSTEDROOT);
    assert_eq!(v(2, None), crate::status::TRUST_E_NOSIGNATURE);
    assert_eq!(super::nested::nested_key_blob(&file).unwrap(), get("nested-key.bin"));
}
