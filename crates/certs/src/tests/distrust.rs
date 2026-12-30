//! Untrusted certificates and MD5 signatures below a public root (D1635). The
//! listed certificates themselves are not at hand: a test's own is listed
//! beside them, for its thread.

use std::cell::RefCell;
use std::vec::Vec;

use super::*;
use crate::cert::Cert;
use crate::chain::{self, Want, error};
use crate::policy;
use crate::roots::{Anchor, Usages};
use crate::status;
use crate::trust::{Policy, verify_file};

std::thread_local! {
    static LISTED: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
}

pub fn is_listed(thumbprint: &[u8]) -> bool {
    LISTED.with_borrow(|l| l.iter().any(|t| t == thumbprint))
}

fn list(cert: &[u8]) {
    let thumbprint = Rc.digest(HashAlg::Sha1, &[cert]).unwrap().as_bytes().to_vec();
    LISTED.with_borrow_mut(|l| l.push(thumbprint));
}

/// The standard PKI with an authority between its root and its leaf, each
/// signed with a hash of its own.
fn with_authority(authority: HashAlg, leaf: HashAlg) -> (Pki, Vec<u8>) {
    let (root_key, key) = (Key::root(), Key::other_root());
    let mut pki = Pki::standard();
    let mut a = Spec::new(5, cn(ROOT_NAME), cn("minwine Test Authority"), &key);
    a.ca = Some((true, None));
    let between = a.sign_with(&root_key, authority);
    let mut l = Spec::new(6, cn("minwine Test Authority"), cn(LEAF_NAME), &pki.leaf_key);
    l.eku = vec![oid::CODE_SIGNING];
    pki.leaf = l.sign_with(&key, leaf);
    (pki, between)
}

/// `WinVerifyTrust`'s result, and the chain's error bits and base policy, for a
/// file of `pki`'s leaf with `between` in its message.
fn judged(pki: &Pki, between: &[u8], is_public: bool) -> (u32, Vec<u32>, u32) {
    let anchors = [Anchor { is_public, ..Anchor::new(Cert::parse(&pki.root).unwrap(), Usages::All) }];
    let file = sign(&image(), pki, &[&pki.leaf, between], Stamp::None);
    let verdict = verify_file(&mut Rc, &file, &anchors, &Policy::of_flags(0, now())).result;
    let bag = [Cert::parse(between).unwrap()];
    let leaf = Cert::parse(&pki.leaf).unwrap();
    let want = Want { time: now(), purpose: None };
    let built = chain::build(&mut Rc, &leaf, bag.into_iter(), &anchors, want);
    let errors: Vec<u32> = built.elements().iter().map(|e| e.error).collect();
    let base = policy::base(&errors, 0).map_or(0, |(code, _)| code);
    (verdict, errors, base)
}

#[test]
fn a_chain_through_an_untrusted_certificate_fails() {
    let (pki, between) = with_authority(HashAlg::Sha256, HashAlg::Sha256);
    assert_eq!(judged(&pki, &between, true), (0, vec![0, 0, 0], 0));
    list(&between);
    let distrust = status::TRUST_E_EXPLICIT_DISTRUST;
    assert_eq!(judged(&pki, &between, true), (distrust, vec![0, error::EXPLICIT_DISTRUST, 0], distrust));
    // Under a root of the user's own too.
    assert_eq!(judged(&pki, &between, false).0, distrust);
    // A distrusted leaf, and a distrusted root.
    let pki = Pki::standard();
    list(&pki.leaf);
    let roots = [Anchor::new(Cert::parse(&pki.root).unwrap(), Usages::All)];
    let v = |pki: &Pki, roots: &[Anchor<'_>]| {
        let file = sign(&image(), pki, &[&pki.leaf], Stamp::None);
        verify_file(&mut Rc, &file, roots, &Policy::of_flags(0, now())).result
    };
    assert_eq!(v(&pki, &roots), distrust);
    LISTED.take();
    assert_eq!(v(&pki, &roots), 0);
    list(&pki.root);
    assert_eq!(v(&pki, &roots), distrust);
    LISTED.take();
    // A time stamp by a distrusted authority.
    list(&pki.tsa);
    let file = sign(&image(), &pki, &[&pki.leaf], Stamp::Rfc3161(now() - 60));
    let v = verify_file(&mut Rc, &file, &roots, &Policy::of_flags(0, now())).result;
    assert_eq!(v, status::TRUST_E_TIME_STAMP);
}

/// The unsigned copy of the algorithm changed: another thumbprint, and no
/// longer a certificate that its issuer signed.
#[test]
fn an_untrusted_certificate_cannot_take_another_thumbprint() {
    let (pki, between) = with_authority(HashAlg::Sha256, HashAlg::Sha256);
    list(&between);
    let c = Cert::parse(&between).unwrap();
    let bits = tlv(tag::BIT_STRING, &[&[0u8][..], c.signature].concat());
    let changed = seq(&[c.tbs.to_vec(), seq(&[oid_tlv(oid::SHA256_WITH_RSA)]), bits]);
    assert!(Cert::parse(&changed).is_ok());
    let (verdict, ..) = judged(&pki, &changed, true);
    assert_eq!(verdict, status::TRUST_E_CERT_SIGNATURE);
}

#[test]
fn an_md5_signature_below_a_public_root_is_refused() {
    let weak = error::HAS_WEAK_SIGNATURE | error::NOT_SIGNATURE_VALID;
    let refused = status::TRUST_E_CERT_SIGNATURE;
    // The authority's, and the leaf's.
    let (pki, between) = with_authority(HashAlg::Md5, HashAlg::Sha256);
    assert_eq!(judged(&pki, &between, true), (refused, vec![0, weak, 0], refused));
    // Below the user's own root it counts, as Learn has it.
    assert_eq!(judged(&pki, &between, false), (0, vec![0, 0, 0], 0));
    let (pki, between) = with_authority(HashAlg::Sha256, HashAlg::Md5);
    assert_eq!(judged(&pki, &between, true), (refused, vec![weak, 0, 0], refused));
    // SHA-1 still counts: the DirectX cabinets' signers have it.
    let (pki, between) = with_authority(HashAlg::Sha1, HashAlg::Sha1);
    assert_eq!(judged(&pki, &between, true), (0, vec![0, 0, 0], 0));
    // An MD5 authority that is distrusted says so first.
    let (pki, between) = with_authority(HashAlg::Md5, HashAlg::Sha256);
    list(&between);
    assert_eq!(judged(&pki, &between, true).0, status::TRUST_E_EXPLICIT_DISTRUST);
}

/// An MD5 time stamping certificate, under a public root.
#[test]
fn an_md5_time_stamp_below_a_public_root_is_refused() {
    let mut pki = Pki::standard();
    let mut t = Spec::new(3, cn(ROOT_NAME), cn("minwine Test TSA"), &pki.tsa_key);
    t.eku = vec![oid::TIME_STAMPING];
    pki.tsa = t.sign_with(&Key::root(), HashAlg::Md5);
    let root = Anchor::new(Cert::parse(&pki.root).unwrap(), Usages::All);
    for stamp in [Stamp::Rfc3161(now() - 60), Stamp::Legacy(now() - 60)] {
        let file = sign(&image(), &pki, &[&pki.leaf], stamp);
        let v = |is_public| {
            let roots = [Anchor { is_public, ..root }];
            verify_file(&mut Rc, &file, &roots, &Policy::of_flags(0, now())).result
        };
        assert_eq!((v(true), v(false)), (status::TRUST_E_TIME_STAMP, 0));
    }
}

/// Every pinned root is public, also when the machine's store has it, and a
/// root whose own signature is MD5 stays one.
#[test]
fn the_pinned_roots_are_public() {
    assert!(crate::roots::pinned().all(|a| a.is_public));
    let of = |der| Anchor::new(Cert::parse(der).unwrap(), Usages::All).is_public;
    assert!(crate::roots::PINNED.iter().all(|p| of(p.der)));
    assert!(!of(&Pki::standard().root));
}
