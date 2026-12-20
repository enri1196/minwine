//! Nested (secondary) Authenticode signatures and the strong signature
//! policy (D1015), on images shaped like NVIDIA Streamline's plug-ins: a
//! primary signature whose signer carries one `szOID_NESTED_SIGNATURE`
//! attribute, its value a signature by a self-signed RSA certificate.

use std::vec::Vec;

use rsa::traits::PublicKeyParts;

use super::{Key, Pki, Rc, Stamp, image, now, rsa_signature, self_signed, sign, sign_nested};
use crate::bcrypt::{BLOB_MAX, rsa_public_blob};
use crate::cert::Cert;
use crate::crypto::HashAlg;
use crate::message::{Decoded, decode_content_info};
use crate::pe::Image;
use crate::pkcs7::SignedData;
use crate::roots::{Anchor, Usages};
use crate::status;
use crate::trust::{Policy, Strong, Verdict, secondaries, secondary_count, verify_file};

pub const NESTED_NAME: &str = "minwine Test Nested Root";

fn anchor(root: &[u8]) -> Anchor<'_> {
    Anchor { cert: Cert::parse(root).unwrap(), usages: Usages::All }
}

fn policy(index: u32, strong: Option<Strong>) -> Policy {
    let mut p = Policy::of_flags(0, now());
    p.index = index;
    p.strong = strong;
    p
}

/// [`image`] signed by `pki`'s leaf, one nested signature by `nested_cert`
/// (`nested_key`'s, self-signed) inside.
pub fn nested_file(pki: &Pki, nested_key: &Key, nested_cert: &[u8]) -> Vec<u8> {
    let img = image();
    let inner = rsa_signature(&img, nested_key, nested_cert);
    sign_nested(&img, pki, &[&pki.leaf], Stamp::None, &[&inner])
}

/// `BCRYPT_RSAKEY_BLOB` of an RSA test key, built from its parts.
pub fn expected_blob(key: &Key) -> Vec<u8> {
    let Key::Rsa(k) = key else { panic!("not RSA") };
    let n = k.as_ref().n().as_ref().to_be_bytes();
    let n: Vec<u8> = n.iter().copied().skip_while(|&b| b == 0).collect();
    let e: Vec<u8> = k.as_ref().e().to_be_bytes().iter().copied().skip_while(|&b| b == 0).collect();
    let mut b = Vec::new();
    b.extend_from_slice(b"RSA1");
    b.extend_from_slice(&(8 * n.len() as u32 - n[0].leading_zeros()).to_le_bytes());
    b.extend_from_slice(&(e.len() as u32).to_le_bytes());
    b.extend_from_slice(&(n.len() as u32).to_le_bytes());
    b.extend_from_slice(&[0; 8]);
    b.extend_from_slice(&e);
    b.extend_from_slice(&n);
    b
}

#[test]
fn secondary_signatures_are_counted() {
    let pki = Pki::standard();
    let key = Key::other_root();
    let cert = self_signed(&key, NESTED_NAME);
    let plain = sign(&image(), &pki, &[&pki.leaf], Stamp::None);
    assert_eq!(secondary_count(&plain), 0);
    assert_eq!(secondary_count(&nested_file(&pki, &key, &cert)), 1);
    let img = image();
    let inner = rsa_signature(&img, &key, &cert);
    let two = sign_nested(&img, &pki, &[&pki.leaf], Stamp::Rfc3161(now()), &[&inner, &inner]);
    assert_eq!(secondary_count(&two), 2);
    assert_eq!(secondary_count(&image()), 0);
    assert_eq!(secondary_count(b"plain text"), 0);
}

#[test]
fn each_signature_verifies_on_its_own_roots() {
    let pki = Pki::standard();
    let key = Key::other_root();
    let cert = self_signed(&key, NESTED_NAME);
    let file = nested_file(&pki, &key, &cert);
    let primary = [anchor(&pki.root)];
    let nested = [anchor(&cert)];
    let v = |roots: &[Anchor<'_>], index| verify_file(&mut Rc, &file, roots, &policy(index, None)).result;
    // The primary signature, as without settings.
    assert_eq!(v(&primary, 0), 0);
    // The primary message holds no root: a partial chain.
    assert_eq!(v(&nested, 0), status::CERT_E_CHAINING);
    // The nested one, by its own self-signed signer.
    assert_eq!(v(&nested, 1), 0);
    assert_eq!(v(&primary, 1), status::CERT_E_UNTRUSTEDROOT);
    // Past the last one.
    assert_eq!(v(&primary, 2), status::TRUST_E_NOSIGNATURE);
    assert_eq!(v(&primary, u32::MAX), status::TRUST_E_NOSIGNATURE);
    // Tampering breaks both digests.
    let mut t = file.clone();
    t[0x300] ^= 1;
    for (roots, i) in [(&primary, 0), (&nested, 1)] {
        assert_eq!(verify_file(&mut Rc, &t, roots, &policy(i, None)).result, status::TRUST_E_BAD_DIGEST);
    }
}

#[test]
fn the_strong_policy_takes_these_signatures() {
    let pki = Pki::standard();
    let key = Key::other_root();
    let cert = self_signed(&key, NESTED_NAME);
    let file = nested_file(&pki, &key, &cert);
    for s in [Strong::Sign, Strong::Key] {
        assert_eq!(verify_file(&mut Rc, &file, &[anchor(&pki.root)], &policy(0, Some(s))), Verdict::of(0));
        assert_eq!(verify_file(&mut Rc, &file, &[anchor(&cert)], &policy(1, Some(s))), Verdict::of(0));
    }
}

#[test]
fn strong_policy_rules() {
    assert_eq!(Strong::of_oid(b"1.3.6.1.4.1.311.72.1.1"), Some(Strong::Sign));
    assert_eq!(Strong::of_oid(b"1.3.6.1.4.1.311.72.2.1"), Some(Strong::Key));
    assert_eq!(Strong::of_oid(b"1.3.6.1.4.1.311.72.1"), None);
    assert_eq!(Strong::of_oid(b""), None);
    for (h, sign, key) in [
        (HashAlg::Md5, false, false),
        (HashAlg::Sha1, false, true),
        (HashAlg::Sha256, true, true),
        (HashAlg::Sha384, true, true),
        (HashAlg::Sha512, true, true),
    ] {
        assert_eq!(Strong::Sign.hash(h), sign, "{h:?}");
        assert_eq!(Strong::Key.hash(h), key, "{h:?}");
    }
    // RSA-2048 and P-256 keys pass.
    let pki = Pki::standard();
    assert!(Strong::key(&Cert::parse(&pki.root).unwrap()));
    assert!(Strong::key(&Cert::parse(&pki.leaf).unwrap()));
}

/// Streamline's walk from the file to the nested signer's key blob, on the
/// host: primary signer, its nested attribute, the inner message, its
/// signer's certificate, `CNG_RSA_PUBLIC_KEY_BLOB`.
pub fn nested_key_blob(file: &[u8]) -> Option<Vec<u8>> {
    let image = Image::parse(file).ok()?;
    let sd = SignedData::parse(image.signature).ok()?;
    let inner = secondaries(&sd.signer(0)?).next()?;
    let Ok(Decoded::Signed(inner)) = decode_content_info(inner) else { return None };
    let cert = inner.find_cert(inner.signer(0)?.sid)?;
    let mut out = [0u8; BLOB_MAX];
    rsa_public_blob(cert.key, &mut out).ok().map(|b| b.to_vec())
}

#[test]
fn the_nested_signers_key_decodes_as_a_cng_blob() {
    let pki = Pki::standard();
    let key = Key::other_root();
    let cert = self_signed(&key, NESTED_NAME);
    let blob = nested_key_blob(&nested_file(&pki, &key, &cert)).unwrap();
    assert_eq!(blob, expected_blob(&key));
    // Not an RSAPublicKey: a bare INTEGER, trailing bytes, a P-256 point.
    let mut out = [0u8; BLOB_MAX];
    assert_eq!(rsa_public_blob(&[0x02, 0x01, 0x05], &mut out), Err(status::CRYPT_E_ASN1_BADTAG));
    let c = Cert::parse(&cert).unwrap();
    let long = [c.key, &[0][..]].concat();
    assert_eq!(rsa_public_blob(&long, &mut out), Err(status::CRYPT_E_ASN1_BADTAG));
    let leaf = Cert::parse(&pki.leaf).unwrap();
    assert_eq!(rsa_public_blob(leaf.key, &mut out), Err(status::CRYPT_E_ASN1_BADTAG));
    // An exponent over 64 bits.
    let big = [0x30, 0x10, 0x02, 0x03, 0x00, 0xC0, 0x01, 0x02, 0x09, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    assert_eq!(rsa_public_blob(&big, &mut out), Err(status::ERROR_NOT_SUPPORTED));
    let small = [0x30, 0x08, 0x02, 0x03, 0x00, 0xC0, 0x01, 0x02, 0x01, 0x03];
    assert_eq!(
        rsa_public_blob(&small, &mut out),
        Ok(&[b"RSA1".as_slice(), &[16, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0], &[0; 8], &[3, 0xC0, 1]].concat()[..])
    );
}

#[test]
fn content_infos_decode_by_type() {
    let key = Key::other_root();
    let cert = self_signed(&key, NESTED_NAME);
    let inner = rsa_signature(&image(), &key, &cert);
    assert!(matches!(decode_content_info(&inner), Ok(Decoded::Signed(_))));
    // Trailing bytes are ignored.
    let padded = [&inner[..], &[0u8; 7][..]].concat();
    assert!(matches!(decode_content_info(&padded), Ok(Decoded::Signed(_))));
    // PKCS #7 data: another type.
    let data = [0x30, 0x0D, 0x06, 0x09, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01, 0xA0, 0x00];
    match decode_content_info(&data) {
        Ok(Decoded::Other(o)) => assert!(Decoded::is_pkcs7_type(o)),
        other => panic!("{other:?}"),
    }
    assert!(!Decoded::is_pkcs7_type(crate::oid::SPC_INDIRECT_DATA));
    assert_eq!(decode_content_info(&inner[..10]).unwrap_err(), crate::message::CRYPT_E_ASN1_EOD);
    assert_eq!(decode_content_info(&[0x02, 0x01, 0x00]).unwrap_err(), status::CRYPT_E_ASN1_BADTAG);
}
