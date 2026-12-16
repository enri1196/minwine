//! `CertGetCertificateChain`'s built chains, their trust bits and blocks,
//! and the base and SSL policies (D910).

use std::vec;
use std::vec::Vec;

use nt_types::abi::Plain;

use super::*;
use crate::cert::Cert;
use crate::chain::{self, Want, error, info};
use crate::layout::{self, CertChainContext, CertChainElement, CertSimpleChain, ChainItem};
use crate::policy::{self, flags};
use crate::roots::{Anchor, Usages};
use crate::status;

const SERVER_AUTH: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01];
const CLIENT_AUTH: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x02];

/// A root, an intermediate CA and a server leaf for `*.example.test` and
/// `example.test`.
struct Web {
    root: Vec<u8>,
    ca: Vec<u8>,
    leaf: Vec<u8>,
}

fn web(leaf_until: i64, leaf_eku: Vec<&'static [u8]>, san: Option<Vec<u8>>) -> Web {
    let root_key = Key::root();
    let ca_key = Key::p384(7);
    let leaf_key = Key::p256(9);
    let mut r = Spec::new(1, cn("Web Root"), cn("Web Root"), &root_key);
    r.ca = Some((true, None));
    r.ski = Some(vec![0xA1; 20]);
    let root = r.sign(&root_key);
    let mut c = Spec::new(2, cn("Web Root"), cn("Web CA"), &ca_key);
    c.ca = Some((true, Some(0)));
    c.ski = Some(vec![0xB2; 20]);
    c.aki = Some(vec![0xA1; 20]);
    c.eku = vec![SERVER_AUTH, CLIENT_AUTH];
    let ca = c.sign(&root_key);
    let mut l = Spec::new(3, cn("Web CA"), cn("www.example.test"), &leaf_key);
    l.not_after = leaf_until;
    l.aki = Some(vec![0xB2; 20]);
    l.eku = leaf_eku;
    l.san = san;
    let leaf = l.sign(&ca_key);
    Web { root, ca, leaf }
}

fn dns_san() -> Vec<u8> {
    [tlv(0x82, b"*.example.test"), tlv(0x82, b"example.test")].concat()
}

fn standard_web() -> Web {
    web(at(2049, 1, 1, 0, 0, 0), vec![SERVER_AUTH], Some(dns_san()))
}

fn build<'a>(leaf: &'a [u8], bag: &[&'a [u8]], anchors: &[Anchor<'a>], time: i64) -> chain::Built<'a> {
    let leaf = Cert::parse(leaf).unwrap();
    let bag = bag.iter().map(|&b| Cert::parse(b).unwrap());
    chain::build(&mut Rc, &leaf, bag, anchors, Want { time, purpose: None })
}

fn errors(b: &chain::Built<'_>) -> Vec<u32> {
    b.elements().iter().map(|e| e.error).collect()
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn a_trusted_chain_has_its_three_elements_and_no_error() {
    let web = standard_web();
    let anchors = [Anchor { cert: Cert::parse(&web.root).unwrap(), usages: Usages::All }];
    let b = build(&web.leaf, &[&web.ca], &anchors, now());
    assert_eq!(b.elements().len(), 3);
    assert_eq!(b.elements()[0].cert.raw, &web.leaf[..]);
    assert_eq!(b.elements()[1].cert.raw, &web.ca[..]);
    assert_eq!(b.elements()[2].cert.raw, &web.root[..]);
    assert_eq!(errors(&b), [0, 0, 0]);
    assert_eq!(b.elements()[0].info, info::HAS_KEY_MATCH_ISSUER | info::HAS_PREFERRED_ISSUER);
    assert_eq!(b.elements()[1].info, info::HAS_KEY_MATCH_ISSUER | info::HAS_PREFERRED_ISSUER);
    assert_eq!(b.elements()[2].info, info::IS_SELF_SIGNED | info::HAS_KEY_MATCH_ISSUER | info::HAS_PREFERRED_ISSUER);
    assert_eq!((b.error(), b.info()), (0, info::HAS_PREFERRED_ISSUER));
    assert!(b.anchor.is_some());
    assert_eq!(policy::base(&errors(&b), 0), None);
}

#[test]
fn an_untrusted_root_and_a_missing_issuer() {
    let web = standard_web();
    let b = build(&web.leaf, &[&web.ca, &web.root], &[], now());
    assert_eq!(errors(&b), [0, 0, error::UNTRUSTED_ROOT]);
    assert_eq!(b.info(), info::HAS_PREFERRED_ISSUER);
    assert_eq!(policy::base(&errors(&b), 0), Some((status::CERT_E_UNTRUSTEDROOT, 2)));
    assert_eq!(policy::base(&errors(&b), flags::ALLOW_UNKNOWN_CA), None);
    let b = build(&web.leaf, &[], &[], now());
    assert_eq!(errors(&b), [error::PARTIAL_CHAIN]);
    assert_eq!(b.elements()[0].info, 0);
    assert_eq!(b.info(), 0);
    assert_eq!(policy::base(&errors(&b), flags::ALLOW_UNKNOWN_CA), Some((status::CERT_E_CHAINING, 0)));
}

#[test]
fn time_usage_and_revocation_bits_and_their_policy_flags() {
    let web = web(at(2025, 1, 1, 0, 0, 0), vec![oid::CODE_SIGNING], Some(dns_san()));
    let anchors = [Anchor { cert: Cert::parse(&web.root).unwrap(), usages: Usages::All }];
    let mut b = build(&web.leaf, &[&web.ca], &anchors, now());
    assert_eq!(errors(&b), [error::NOT_TIME_VALID, 0, 0]);
    policy::apply_usage(&mut b, &[SERVER_AUTH], true);
    assert_eq!(errors(&b), [error::NOT_TIME_VALID | error::NOT_VALID_FOR_USAGE, 0, 0]);
    assert_eq!(policy::base(&errors(&b), 0), Some((status::CERT_E_EXPIRED, 0)));
    assert_eq!(policy::base(&errors(&b), flags::IGNORE_NOT_TIME_VALID), Some((status::CERT_E_WRONG_USAGE, 0)));
    let ignore = flags::IGNORE_NOT_TIME_VALID | flags::IGNORE_WRONG_USAGE;
    assert_eq!(policy::base(&errors(&b), ignore), None);
    policy::apply_revocation(&mut b, policy::REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT);
    let rev = error::REVOCATION_STATUS_UNKNOWN | error::OFFLINE_REVOCATION;
    assert_eq!(errors(&b)[1..], [rev, 0]);
    assert_eq!(policy::base(&errors(&b), ignore), Some((policy::CRYPT_E_REVOCATION_OFFLINE, 0)));
    let end = ignore | flags::IGNORE_END_REV_UNKNOWN;
    assert_eq!(policy::base(&errors(&b), end), Some((policy::CRYPT_E_REVOCATION_OFFLINE, 1)));
    assert_eq!(policy::base(&errors(&b), ignore | flags::IGNORE_ALL_REV_UNKNOWN), None);
    // Both client and server authentication (AND): the CA allows both, the
    // leaf neither.
    let web = standard_web();
    let anchors = [Anchor { cert: Cert::parse(&web.root).unwrap(), usages: Usages::All }];
    let mut b = build(&web.leaf, &[&web.ca], &anchors, now());
    policy::apply_usage(&mut b, &[SERVER_AUTH, CLIENT_AUTH], false);
    assert_eq!(errors(&b), [error::NOT_VALID_FOR_USAGE, 0, 0]);
    let mut b = build(&web.leaf, &[&web.ca], &anchors, now());
    policy::apply_usage(&mut b, &[SERVER_AUTH, CLIENT_AUTH], true);
    assert_eq!(errors(&b), [0, 0, 0]);
    // A root store entry limited to client authentication.
    let limited = [Anchor { cert: Cert::parse(&web.root).unwrap(), usages: Usages::List(&[CLIENT_AUTH]) }];
    let mut b = build(&web.leaf, &[&web.ca], &limited, now());
    policy::apply_usage(&mut b, &[SERVER_AUTH], true);
    assert_eq!(errors(&b), [0, 0, error::NOT_VALID_FOR_USAGE]);
}

#[test]
fn application_usages_are_what_every_issuer_allows() {
    let web = web(at(2049, 1, 1, 0, 0, 0), vec![SERVER_AUTH, oid::CODE_SIGNING], None);
    let anchors = [Anchor { cert: Cert::parse(&web.root).unwrap(), usages: Usages::All }];
    let b = build(&web.leaf, &[&web.ca], &anchors, now());
    let get = |i| {
        let mut v = Vec::new();
        let some = policy::app_usage(&b, i, &mut |o| v.push(o.to_vec()));
        (some, v)
    };
    assert_eq!(get(0), (true, vec![SERVER_AUTH.to_vec()]));
    assert_eq!(get(1), (true, vec![SERVER_AUTH.to_vec(), CLIENT_AUTH.to_vec()]));
    assert_eq!(get(2), (false, vec![]));
}

#[test]
fn ssl_names() {
    let std_web = standard_web();
    let leaf = Cert::parse(&std_web.leaf).unwrap();
    for (host, want) in [
        ("www.example.test", true),
        ("WWW.Example.TEST.", true),
        ("example.test", true),
        ("a.b.example.test", false),
        ("example.org", false),
        ("", false),
    ] {
        assert_eq!(policy::ssl_name_matches(&leaf, &w(host)), want, "{host}");
    }
    // No alternative name: the common name.
    let plain = web(at(2049, 1, 1, 0, 0, 0), vec![SERVER_AUTH], None);
    let leaf = Cert::parse(&plain.leaf).unwrap();
    assert!(policy::ssl_name_matches(&leaf, &w("www.example.test")));
    assert!(!policy::ssl_name_matches(&leaf, &w("example.test")));
    // A wildcard over one label only.
    let narrow = web(at(2049, 1, 1, 0, 0, 0), vec![SERVER_AUTH], Some(tlv(0x82, b"*.test")));
    let leaf = Cert::parse(&narrow.leaf).unwrap();
    assert!(!policy::ssl_name_matches(&leaf, &w("example.test")));
    assert_eq!(policy::ssl_flags(0x80 | 0x100 | 0x200 | 0x2000), 0xF00 | 0x10 | 0x20 | 0x1);
}

#[test]
fn a_chain_block_lays_out_its_elements() {
    let usages: [&[u8]; 1] = [SERVER_AUTH];
    let items = [
        ChainItem { ctx: 0x1000, error: 0x10, info: 0x102, usage: Some(&usages) },
        ChainItem { ctx: 0x2000, error: 0, info: 0x10C, usage: None },
    ];
    let base = 0x7_0000u64;
    let size = layout::chain_context_size(&items);
    let mut out = vec![0u8; size];
    layout::write_chain_context(&items, (0x10, 0x100), 0x4000_0000, base, &mut out);
    let at = |addr: u64| (addr - base) as usize;
    let ctx = CertChainContext::read_from(&out).unwrap();
    assert_eq!((ctx.cb_size, ctx.error_status, ctx.info_status, ctx.c_chain), (72, 0x10, 0x100, 1));
    assert_eq!(ctx.dw_create_flags, 0x4000_0000);
    let simple_addr = u64::from_le_bytes(out[at(ctx.rgp_chain)..][..8].try_into().unwrap());
    let simple = CertSimpleChain::read_from(&out[at(simple_addr)..]).unwrap();
    assert_eq!((simple.cb_size, simple.c_element, simple.error_status), (40, 2, 0x10));
    let el = |i: usize| {
        let p = u64::from_le_bytes(out[at(simple.rgp_element) + 8 * i..][..8].try_into().unwrap());
        CertChainElement::read_from(&out[at(p)..]).unwrap()
    };
    let (e0, e1) = (el(0), el(1));
    assert_eq!((e0.cb_size, e0.p_cert_context, e0.error_status, e0.info_status), (56, 0x1000, 0x10, 0x102));
    assert_eq!((e1.p_cert_context, e1.info_status, e1.p_application_usage), (0x2000, 0x10C, 0));
    let u = layout::CtlUsage::read_from(&out[at(e0.p_application_usage)..]).unwrap();
    assert_eq!(u.c_usage_identifier, 1);
    let s = u64::from_le_bytes(out[at(u.rgpsz_usage_identifier)..][..8].try_into().unwrap());
    assert_eq!(&out[at(s)..at(s) + 18], b"1.3.6.1.5.5.7.3.1\0");
}
