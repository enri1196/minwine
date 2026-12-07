//! The guest case `t46_trust`'s files (D739): signed images made here,
//! byte for byte the files in `tests/conformance/t46_trust/`. RSA PKCS #1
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

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/t46_trust")
}

#[test]
fn guest_case_fixtures() {
    let write = std::env::var_os("CERTS_WRITE_FIXTURES").is_some();
    for (name, bytes) in fixtures() {
        let p = dir().join(name);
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
}
