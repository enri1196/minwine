//! Images, certificates and timestamps made by the tests (D739).

use std::string::String;
use std::vec;
use std::vec::Vec;

use nt_types::abi::{CertContext, CertExtension, CertInfo, CmsgSignerInfo, CryptAttribute, CryptBlob, Plain};

use super::*;
use crate::asn1::{self, Tlv};
use crate::cert::Cert;
use crate::name::{self, Para};
use crate::pe::Image;
use crate::pkcs7::SignedData;
use crate::roots::{Anchor, PINNED, Usages};
use crate::trust::{Policy, Verdict, store_anchor, verify_file};
use crate::{CERT_KEY_IDENTIFIER_PROP_ID, CERT_SHA1_HASH_PROP_ID, Property, property, status};

fn anchor(root: &[u8]) -> Anchor<'_> {
    Anchor::new(Cert::parse(root).unwrap(), Usages::All)
}

fn verdict(file: &[u8], anchors: &[Anchor<'_>], flags: u32, now: i64) -> Verdict {
    verify_file(&mut Rc, file, anchors, &Policy::of_flags(flags, now))
}

#[test]
fn object_identifiers_match_their_dotted_forms() {
    for (o, dotted) in crate::oid::ALL {
        let mut s = String::new();
        asn1::write_dotted(o, &mut s).unwrap();
        assert_eq!(&s, dotted);
    }
}

#[test]
fn pinned_roots_match_their_readme() {
    let readme = include_str!("../../roots/README.md");
    for p in PINNED {
        let c = Cert::parse(p.der).unwrap();
        let sha1: String =
            Rc.digest(HashAlg::Sha1, &[p.der]).unwrap().as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let sha256: String =
            Rc.digest(HashAlg::Sha256, &[p.der]).unwrap().as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let row = readme.lines().find(|l| l.contains(&sha1)).unwrap_or_else(|| panic!("{sha1} not in the README"));
        assert!(row.contains(&sha256), "{row}");
        let mut usages = String::new();
        for (i, u) in p.usages.iter().enumerate() {
            if i > 0 {
                usages.push(' ');
            }
            asn1::write_dotted(u, &mut usages).unwrap();
        }
        assert!(row.trim_end_matches(" |").ends_with(&usages), "{row} / {usages}");
        // Self-signed, a CA, and valid today: only a root that is left with
        // the time stamps of its own time may have expired (D1207), and
        // Microsoft's own of before 2021 (D1631).
        assert!(c.is_self_issued() && crate::crypto::signed_by(&mut Rc, &c, &c));
        assert!(c.valid_at(now()) || p.usages == [oid::TIME_STAMPING] || sha1.starts_with("a43489159a52"));
    }
}

/// Only a signer that names the bare key type may leave its hash's name out
/// of the RSA signature (D1207); a certificate names both, and may not.
#[test]
fn a_bare_digest_is_for_a_bare_key_type() {
    struct Asked(Option<bool>);
    impl Crypto for Asked {
        type Hasher = RcHasher;
        fn hasher(&mut self, alg: HashAlg) -> Option<RcHasher> {
            Rc.hasher(alg)
        }
        fn verify(&mut self, _: &PublicKey<'_>, _: HashAlg, _: &[u8], _: &[u8], bare: bool) -> bool {
            self.0 = Some(bare);
            true
        }
    }
    let key = PublicKey::Rsa { n: &[0x80; 128], e: &[1, 0, 1] };
    let asked = |alg, digest| {
        let mut c = Asked(None);
        let alg = crate::cert::Algorithm { oid: alg, params: &[] };
        crate::crypto::verify_key(&mut c, Some(key), &alg, digest, &[b"data"], &[0; 128]).unwrap();
        c.0
    };
    assert_eq!(asked(oid::RSA_ENCRYPTION, Some(HashAlg::Sha1)), Some(true));
    assert_eq!(asked(oid::SHA1_WITH_RSA, Some(HashAlg::Sha1)), Some(false));
    assert_eq!(asked(oid::SHA256_WITH_RSA, None), Some(false));
}

#[test]
fn a_signed_image_verifies() {
    let pki = Pki::standard();
    let file = sign(&image(), &pki, &[&pki.leaf], Stamp::None);
    let roots = [anchor(&pki.root)];
    assert_eq!(verdict(&file, &roots, 0, now()), Verdict::of(0));
    // The digest the image module computes equals the simple one.
    let img = Image::parse(&file).unwrap();
    let mut h = Rc.hasher(HashAlg::Sha256).unwrap();
    assert!(img.digest(&mut h));
    assert_eq!(h.finish().as_bytes(), &simple_digest(&image(), HashAlg::Sha256)[..]);
    // The root in the message does not make it trusted by itself.
    let with_root = sign(&image(), &pki, &[&pki.leaf, &pki.root], Stamp::None);
    assert_eq!(verdict(&with_root, &roots, 0, now()), Verdict::of(0));
    assert_eq!(verdict(&with_root, &[], 0, now()), Verdict::of(status::CERT_E_UNTRUSTEDROOT));
}

#[test]
fn a_signed_cabinet_verifies() {
    let pki = Pki::standard();
    let roots = [anchor(&pki.root)];
    let file = signed_cabinet(&pki, b"folders, files and data");
    let of = |f: &[u8]| verdict(f, &roots, 0, now()).result;
    assert_eq!(of(&file), 0);
    let changed = |at: usize| {
        let mut f = file.clone();
        f[at] ^= 1;
        of(&f)
    };
    // The header, the body and what follows the signature count.
    for at in [8, 34, 39, 60, 70] {
        assert_eq!(changed(at), status::TRUST_E_BAD_DIGEST, "{at}");
    }
    assert_eq!(of(&[&file[..], b"x"].concat()), status::TRUST_E_BAD_DIGEST);
    // No signature, a table past the end, and too short for a header.
    let mut none = file.clone();
    none[44..52].fill(0);
    assert_eq!(of(&none), status::TRUST_E_NOSIGNATURE);
    assert_eq!(of(&file[..file.len() - 1]), status::TRUST_E_NOSIGNATURE);
    let mut far = file.clone();
    far[44..52].fill(0xFF);
    assert_eq!(of(&far), status::TRUST_E_NOSIGNATURE);
    assert_eq!(of(b"MSCF"), status::TRUST_E_SUBJECT_FORM_UNKNOWN);
    // Cut anywhere, and a signature's place that is out of range, before the
    // header's end, or wraps around: never trusted.
    for n in 0..file.len() {
        assert_ne!(of(&file[..n]), 0, "{n}");
    }
    let len = file.len() as u32;
    for (at, n) in [(0, 8), (1, 8), (59, 8), (60, len), (len, 1), (len - 1, 2), (u32::MAX, 1), (60, u32::MAX), (len, 0)]
    {
        let mut f = file.clone();
        f[44..48].copy_from_slice(&at.to_le_bytes());
        f[48..52].copy_from_slice(&n.to_le_bytes());
        assert_eq!(of(&f), status::TRUST_E_NOSIGNATURE, "{at} {n}");
    }
    // A cabinet's signature on an image is of another thing.
    let sig = crate::cabinet::Cabinet::parse(&file).unwrap().signature;
    assert_eq!(of(&embed(&image(), sig)), status::TRUST_E_NOSIGNATURE);
}

#[test]
fn failures_have_windows_statuses() {
    let pki = Pki::standard();
    let roots = [anchor(&pki.root)];
    let file = sign(&image(), &pki, &[&pki.leaf], Stamp::None);
    // Tampered: one byte of a section, then one byte of the headers.
    for at in [0x300, 0x10] {
        let mut t = file.clone();
        t[at] ^= 0x40;
        assert_eq!(verdict(&t, &roots, 0, now()), Verdict::of(status::TRUST_E_BAD_DIGEST), "{at:#x}");
    }
    // The checksum is not covered.
    let mut t = file.clone();
    t[CHECKSUM] ^= 0xFF;
    assert_eq!(verdict(&t, &roots, 0, now()), Verdict::of(0));
    // Unsigned, and not a PE (the Learn sample's pairs).
    assert_eq!(verdict(&image(), &roots, 0, now()), Verdict::no_signature(status::TRUST_E_NOSIGNATURE));
    assert_eq!(verdict(b"plain text", &roots, 0, now()), Verdict::of(status::TRUST_E_SUBJECT_FORM_UNKNOWN));
    // Untrusted root: another root issued the same names.
    let other =
        Pki::named(Key::other_root(), "minwine Untrusted Root", 0xB0, at(2024, 1, 1, 0, 0, 0), at(2049, 1, 1, 0, 0, 0));
    let o = sign(&image(), &other, &[&other.leaf, &other.root], Stamp::None);
    assert_eq!(verdict(&o, &roots, 0, now()), Verdict::of(status::CERT_E_UNTRUSTEDROOT));
    // No issuer at all: a partial chain.
    let no_root = sign(&image(), &other, &[&other.leaf], Stamp::None);
    assert_eq!(verdict(&no_root, &roots, 0, now()), Verdict::of(status::CERT_E_CHAINING));
    // The trusted root's name and key identifier, another key: the
    // issuer's signature does not verify.
    let forged = Pki::new(Key::other_root(), at(2024, 1, 1, 0, 0, 0), at(2049, 1, 1, 0, 0, 0));
    let f = sign(&image(), &forged, &[&forged.leaf], Stamp::None);
    assert_eq!(verdict(&f, &roots, 0, now()), Verdict::of(status::TRUST_E_CERT_SIGNATURE));
    // A corrupted signature.
    let mut bad = file.clone();
    let sd_at = file.len() - 80;
    let sig_byte = (sd_at..file.len()).find(|&i| file[i] != 0).unwrap();
    bad[sig_byte] ^= 1;
    assert_ne!(verdict(&bad, &roots, 0, now()).result, 0);
    // Not for code signing: a root that may only stamp time.
    let ts_only = [Anchor::new(Cert::parse(&pki.root).unwrap(), Usages::List(&[crate::oid::TIME_STAMPING]))];
    assert_eq!(verdict(&file, &ts_only, 0, now()), Verdict::of(status::CERT_E_WRONG_USAGE));
    assert_eq!(verdict(&file, &ts_only, crate::trust::WTD_NO_POLICY_USAGE_FLAG, now()), Verdict::of(0));
    // Hash only: no chain.
    assert_eq!(verdict(&file, &[], crate::trust::WTD_HASH_ONLY_FLAG, now()), Verdict::of(0));
}

#[test]
fn expiry_and_timestamps() {
    // A leaf of 2020; today it has expired.
    let pki = Pki::new(Key::root(), at(2020, 1, 1, 0, 0, 0), at(2021, 1, 1, 0, 0, 0));
    let roots = [anchor(&pki.root)];
    let plain = sign(&image(), &pki, &[&pki.leaf], Stamp::None);
    assert_eq!(verdict(&plain, &roots, 0, now()), Verdict::of(status::CERT_E_EXPIRED));
    assert_eq!(verdict(&plain, &roots, 0, at(2020, 6, 1, 0, 0, 0)), Verdict::of(0));
    // Stamped while it was valid: valid forever, unless the lifetime flag.
    for stamp in [Stamp::Rfc3161(at(2020, 6, 1, 12, 0, 0)), Stamp::Legacy(at(2020, 6, 1, 12, 0, 0))] {
        let f = sign(&image(), &pki, &[&pki.leaf], stamp);
        assert_eq!(verdict(&f, &roots, 0, now()), Verdict::of(0));
        assert_eq!(
            verdict(&f, &roots, crate::trust::WTD_LIFETIME_SIGNING_FLAG, now()),
            Verdict::of(status::CERT_E_EXPIRED)
        );
    }
    // Stamped after it expired.
    let late = sign(&image(), &pki, &[&pki.leaf], Stamp::Rfc3161(at(2022, 1, 1, 0, 0, 0)));
    assert_eq!(verdict(&late, &roots, 0, now()), Verdict::of(status::CERT_E_EXPIRED));
    // A timestamp whose authority is not trusted.
    let other = Pki::new(Key::other_root(), at(2020, 1, 1, 0, 0, 0), at(2021, 1, 1, 0, 0, 0));
    let mut mixed = Pki::new(Key::root(), at(2020, 1, 1, 0, 0, 0), at(2021, 1, 1, 0, 0, 0));
    mixed.tsa = other.tsa.clone();
    mixed.tsa_key = Key::p384(2);
    let f = sign(&image(), &mixed, &[&mixed.leaf], Stamp::Rfc3161(at(2020, 6, 1, 0, 0, 0)));
    assert_eq!(verdict(&f, &roots, 0, now()), Verdict::of(status::TRUST_E_TIME_STAMP));
}

#[test]
fn machine_root_store_blobs() {
    let pki = Pki::standard();
    let mut blob = Vec::new();
    for (id, data) in [(3u32, vec![0u8; 20]), (32, pki.root.clone())] {
        blob.extend_from_slice(&id.to_le_bytes());
        blob.extend_from_slice(&1u32.to_le_bytes());
        blob.extend_from_slice(&(data.len() as u32).to_le_bytes());
        blob.extend_from_slice(&data);
    }
    let a = store_anchor(&blob).unwrap();
    assert_eq!(a.cert.raw, &pki.root[..]);
    assert!(a.usages.allows(crate::oid::CODE_SIGNING));
    let file = sign(&image(), &pki, &[&pki.leaf], Stamp::None);
    assert_eq!(verdict(&file, &[a], 0, now()), Verdict::of(0));
    // A usage property restricts it.
    let eku = seq(&[oid_tlv(crate::oid::TIME_STAMPING)]);
    blob.extend_from_slice(&9u32.to_le_bytes());
    blob.extend_from_slice(&1u32.to_le_bytes());
    blob.extend_from_slice(&(eku.len() as u32).to_le_bytes());
    blob.extend_from_slice(&eku);
    let a = store_anchor(&blob).unwrap();
    assert_eq!(verdict(&file, &[a], 0, now()), Verdict::of(status::CERT_E_WRONG_USAGE));
    assert!(store_anchor(&blob[..20]).is_none());
}

#[test]
fn names_as_strings() {
    let pki = Pki::standard();
    let leaf = Cert::parse(&pki.leaf).unwrap();
    let s = |n: &[u8], t: u32| collect(|mut o| name::name_to_str(n, t, &mut o));
    assert_eq!(
        s(leaf.subject, name::CERT_X500_NAME_STR),
        "C=FR, S=Île-de-France, L=Paris, O=\"minwine+tests\", CN=minwine Test Publisher, E=test@example.invalid"
    );
    assert_eq!(
        s(
            leaf.subject,
            name::CERT_SIMPLE_NAME_STR | name::CERT_NAME_STR_REVERSE_FLAG | name::CERT_NAME_STR_SEMICOLON_FLAG
        ),
        "test@example.invalid; minwine Test Publisher; \"minwine+tests\"; Paris; Île-de-France; FR"
    );
    assert_eq!(
        s(leaf.issuer, name::CERT_OID_NAME_STR | name::CERT_NAME_STR_CRLF_FLAG),
        "2.5.4.6=XX\r\n2.5.4.10=minwine tests\r\n2.5.4.3=minwine Test Root"
    );
    assert_eq!(s(leaf.subject, name::CERT_X500_NAME_STR | name::CERT_NAME_STR_NO_QUOTING_FLAG).matches('"').count(), 0);
    // Quotes doubled, empty quoted, unknown types as OID., multi-valued RDNs.
    let odd = seq(&[
        set(&[seq(&[oid_tlv(crate::oid::CN), tlv(asn1::tag::UTF8_STRING, b"a \"b\"")])]),
        set(&[seq(&[oid_tlv(crate::oid::OU), tlv(asn1::tag::PRINTABLE_STRING, b"")])]),
        set(&[
            seq(&[oid_tlv(&[0x55, 0x04, 0x05]), tlv(asn1::tag::PRINTABLE_STRING, b"42")]),
            seq(&[oid_tlv(crate::oid::O), tlv(asn1::tag::BMP_STRING, &[0, b'X', 0, b'y'])]),
        ]),
        set(&[seq(&[oid_tlv(crate::oid::L), tlv(asn1::tag::OCTET_STRING, &[0xAB])])]),
    ]);
    assert_eq!(s(&odd, name::CERT_X500_NAME_STR), "CN=\"a \"\"b\"\"\", OU=\"\", OID.2.5.4.5=42 + O=Xy, L=#0401AB");
    assert_eq!(
        s(&odd, name::CERT_X500_NAME_STR | name::CERT_NAME_STR_NO_PLUS_FLAG),
        "CN=\"a \"\"b\"\"\", OU=\"\", OID.2.5.4.5=42 O=Xy, L=#0401AB"
    );
    // Malformed: nothing.
    assert_eq!(s(&[0x30, 0x03, 0x31], name::CERT_X500_NAME_STR), "");
}

#[test]
fn get_name_string_types() {
    let pki = Pki::standard();
    let leaf = Cert::parse(&pki.leaf).unwrap();
    let g = |c: &Cert<'_>, t: u32, f: u32, p: Para<'_>| collect(|mut o| name::get_name_string(c, t, f, p, &mut o));
    assert_eq!(g(&leaf, name::CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, Para::None), LEAF_NAME);
    assert_eq!(g(&leaf, name::CERT_NAME_FRIENDLY_DISPLAY_TYPE, 0, Para::None), LEAF_NAME);
    assert_eq!(g(&leaf, name::CERT_NAME_SIMPLE_DISPLAY_TYPE, name::CERT_NAME_ISSUER_FLAG, Para::None), ROOT_NAME);
    assert_eq!(g(&leaf, name::CERT_NAME_EMAIL_TYPE, 0, Para::None), "publisher@example.invalid");
    assert_eq!(g(&leaf, name::CERT_NAME_EMAIL_TYPE, name::CERT_NAME_ISSUER_FLAG, Para::None), "");
    assert_eq!(g(&leaf, name::CERT_NAME_DNS_TYPE, 0, Para::None), LEAF_NAME);
    assert_eq!(g(&leaf, name::CERT_NAME_URL_TYPE, 0, Para::None), "");
    assert_eq!(
        g(&leaf, name::CERT_NAME_RDN_TYPE, 0, Para::StrType(name::CERT_X500_NAME_STR)),
        collect(|mut o| name::name_to_str(leaf.subject, name::CERT_X500_NAME_STR, &mut o))
    );
    let mut buf = [0u8; 64];
    let l = name::encode_dotted(b"2.5.4.7", &mut buf).unwrap().to_vec();
    assert_eq!(g(&leaf, name::CERT_NAME_ATTR_TYPE, 0, Para::Oid(&l)), "Paris");
    assert_eq!(name::encode_dotted(b"1.2.840.113549.1.9.1", &mut buf).unwrap(), crate::oid::E);
    assert!(name::encode_dotted(b"2.5.x", &mut buf).is_none());
    assert_eq!(g(&leaf, name::CERT_NAME_UPN_TYPE, 0, Para::None), "");
    // SEARCH_ALL_NAMES only with the DNS type.
    assert_eq!(g(&leaf, name::CERT_NAME_SIMPLE_DISPLAY_TYPE, name::CERT_NAME_SEARCH_ALL_NAMES_FLAG, Para::None), "");
    assert_eq!(
        g(&leaf, name::CERT_NAME_DNS_TYPE, name::CERT_NAME_SEARCH_ALL_NAMES_FLAG, Para::None),
        "minwine Test Publisher\0"
    );
}

#[test]
fn properties() {
    let pki = Pki::standard();
    let leaf = Cert::parse(&pki.leaf).unwrap();
    assert_eq!(property(&mut Rc, &leaf, CERT_KEY_IDENTIFIER_PROP_ID), Property::Bytes(&[0xC1; 20]));
    let tsa = Cert::parse(&pki.tsa).unwrap();
    let Property::Digest(d) = property(&mut Rc, &tsa, CERT_KEY_IDENTIFIER_PROP_ID) else { panic!() };
    assert_eq!(d, Rc.digest(HashAlg::Sha1, &[tsa.spki]).unwrap());
    let Property::Digest(d) = property(&mut Rc, &leaf, CERT_SHA1_HASH_PROP_ID) else { panic!() };
    assert_eq!(d.as_bytes().len(), 20);
    assert_eq!(property(&mut Rc, &leaf, 11), Property::NotFound);
    assert_eq!(property(&mut Rc, &leaf, 14), Property::Unsupported);
}

#[test]
fn context_and_signer_info_layouts() {
    let pki = Pki::standard();
    let leaf = Cert::parse(&pki.leaf).unwrap();
    let base = 0x7000_0000u64;
    let mut out = vec![0u8; crate::layout::context_size(&leaf)];
    crate::layout::write_context(&leaf, base, 0x55, &mut out);
    let off = |addr: u64| (addr - base) as usize;
    let ctx = CertContext::read_from(&out).unwrap();
    assert_eq!(ctx.dw_cert_encoding_type, 0x10001);
    assert_eq!(&out[off(ctx.pb_cert_encoded)..][..ctx.cb_cert_encoded as usize], &pki.leaf[..]);
    assert_eq!(ctx.h_cert_store, 0x55);
    let info = CertInfo::read_from(&out[off(ctx.p_cert_info)..]).unwrap();
    assert_eq!(info.dw_version, 2);
    assert_eq!(&out[off(info.serial_number.pb_data)..][..4], &[0x01, 0x0D, 0xF0, 0x00]);
    assert_eq!(&out[off(info.subject.pb_data)..][..info.subject.cb_data as usize], leaf.subject);
    assert_eq!(&out[off(info.issuer.pb_data)..][..info.issuer.cb_data as usize], leaf.issuer);
    let cstr = |out: &[u8], addr: u64| {
        let s = &out[off(addr)..];
        String::from_utf8(s[..s.iter().position(|&b| b == 0).unwrap()].to_vec()).unwrap()
    };
    assert_eq!(cstr(&out, info.signature_algorithm.psz_obj_id), "1.2.840.113549.1.1.11");
    assert_eq!(cstr(&out, info.subject_public_key_info.algorithm.psz_obj_id), "1.2.840.10045.2.1");
    assert_eq!(info.subject_public_key_info.public_key.cb_data, 65);
    assert_eq!(info.not_before.ticks(), asn1::filetime(at_(2024)));
    assert_eq!(info.c_extension, 4);
    let e0 = CertExtension::read_from(&out[off(info.rg_extension)..]).unwrap();
    assert_eq!(cstr(&out, e0.psz_obj_id), "2.5.29.37");
    // The signer info of a signed image.
    let file = sign(&image(), &pki, &[&pki.leaf], Stamp::Rfc3161(at(2025, 1, 1, 0, 0, 0)));
    let img = Image::parse(&file).unwrap();
    let sd = SignedData::parse(img.signature).unwrap();
    let si = sd.signer(0).unwrap();
    let mut out = vec![0u8; crate::layout::signer_info_size(&si)];
    crate::layout::write_signer_info(&si, base, &mut out);
    let v = CmsgSignerInfo::read_from(&out).unwrap();
    assert_eq!(v.dw_version, 1);
    assert_eq!(&out[off(v.issuer.pb_data)..][..v.issuer.cb_data as usize], leaf.issuer);
    assert_eq!(&out[off(v.serial_number.pb_data)..][..v.serial_number.cb_data as usize], &[0x01, 0x0D, 0xF0, 0x00]);
    assert_eq!(v.auth_attrs.c_attr, 2);
    assert_eq!(v.unauth_attrs.c_attr, 1);
    let a = CryptAttribute::read_from(&out[off(v.unauth_attrs.rg_attr)..]).unwrap();
    assert_eq!(cstr(&out, a.psz_obj_id), "1.3.6.1.4.1.311.3.3.1");
    let val = CryptBlob::read_from(&out[off(a.rg_value)..]).unwrap();
    assert!(Tlv::whole(&out[off(val.pb_data)..][..val.cb_data as usize]).is_ok());
    // Every address points inside the block.
    assert!(out.len() < 4096);
}

fn at_(y: i64) -> i64 {
    at(y, 1, 1, 0, 0, 0)
}

#[test]
fn der_is_read_strictly() {
    // A long form for a short length is not DER.
    assert!(Tlv::whole(&[0x04, 0x81, 0x01, 0x00]).is_err());
    assert!(Tlv::whole(&[0x04, 0x01, 0x00]).is_ok());
    // Trailing bytes.
    assert!(Tlv::whole(&[0x05, 0x00, 0x00]).is_err());
    // Times: fractions in GeneralizedTime, the UTCTime pivot, bad dates.
    let t = |b: &[u8], tag| asn1::time(Tlv { tag, raw: b, value: b });
    assert_eq!(t(b"20200601120000.123Z", asn1::tag::GENERALIZED_TIME), Ok(at(2020, 6, 1, 12, 0, 0)));
    assert_eq!(t(b"491231235959Z", asn1::tag::UTC_TIME), Ok(at(2049, 12, 31, 23, 59, 59)));
    assert_eq!(t(b"500101000000Z", asn1::tag::UTC_TIME), Ok(at(1950, 1, 1, 0, 0, 0)));
    assert!(t(b"20210229000000Z", asn1::tag::GENERALIZED_TIME).is_err());
    assert_eq!(asn1::unix_of_filetime(asn1::filetime(now())), now());
}

#[test]
fn enhanced_and_intended_key_usages() {
    use crate::usage::{self, EXT_ONLY, PROP_ONLY};
    let pki = Pki::standard();
    let leaf = Cert::parse(&pki.leaf).unwrap();
    let root = Cert::parse(&pki.root).unwrap();
    let list = |e: &usage::Enhanced<'_>| e.purposes().map(<[u8]>::to_vec).collect::<Vec<_>>();
    // The extension alone; a property alone; neither: all uses.
    let e = usage::enhanced(&leaf, None, 0).unwrap();
    assert!(!e.all_uses());
    assert_eq!(list(&e), [crate::oid::CODE_SIGNING.to_vec()]);
    let both = seq(&[oid_tlv(crate::oid::TIME_STAMPING), oid_tlv(crate::oid::CODE_SIGNING)]);
    let e = usage::enhanced(&root, Some(&both), 0).unwrap();
    assert_eq!(list(&e), [crate::oid::TIME_STAMPING.to_vec(), crate::oid::CODE_SIGNING.to_vec()]);
    let e = usage::enhanced(&root, None, 0).unwrap();
    assert!(e.all_uses() && list(&e).is_empty());
    // Both: the purposes on both lists, possibly none.
    let e = usage::enhanced(&leaf, Some(&both), 0).unwrap();
    assert_eq!(list(&e), [crate::oid::CODE_SIGNING.to_vec()]);
    let ts = seq(&[oid_tlv(crate::oid::TIME_STAMPING)]);
    let e = usage::enhanced(&leaf, Some(&ts), 0).unwrap();
    assert!(!e.all_uses() && list(&e).is_empty());
    // One source only.
    assert_eq!(list(&usage::enhanced(&leaf, Some(&ts), EXT_ONLY).unwrap()), [crate::oid::CODE_SIGNING.to_vec()]);
    assert_eq!(list(&usage::enhanced(&leaf, Some(&ts), PROP_ONLY).unwrap()), [crate::oid::TIME_STAMPING.to_vec()]);
    assert_eq!(usage::enhanced(&root, None, EXT_ONLY).unwrap_err(), status::CRYPT_E_NOT_FOUND);
    assert_eq!(usage::enhanced(&leaf, None, PROP_ONLY).unwrap_err(), status::CRYPT_E_NOT_FOUND);
    assert_eq!(usage::enhanced(&leaf, None, EXT_ONLY | PROP_ONLY).unwrap_err(), status::E_INVALIDARG);
    assert_eq!(usage::enhanced(&root, Some(&[0x30, 0x01]), 0).unwrap_err(), status::CRYPT_E_ASN1_BADTAG);
    // The CERT_ENHKEY_USAGE block.
    let e = usage::enhanced(&root, Some(&both), 0).unwrap();
    let base = 0x5000_0000u64;
    let mut out = vec![0u8; crate::layout::enhkey_usage_size(e.purposes())];
    crate::layout::write_enhkey_usage(e.purposes(), base, &mut out);
    assert_eq!(u32::from_le_bytes(out[..4].try_into().unwrap()), 2);
    let rg = u64::from_le_bytes(out[8..16].try_into().unwrap());
    let off = |a: u64| (a - base) as usize;
    let cstr = |a: u64| {
        let s = &out[off(a)..];
        String::from_utf8(s[..s.iter().position(|&b| b == 0).unwrap()].to_vec()).unwrap()
    };
    let p0 = u64::from_le_bytes(out[off(rg)..off(rg) + 8].try_into().unwrap());
    let p1 = u64::from_le_bytes(out[off(rg) + 8..off(rg) + 16].try_into().unwrap());
    assert_eq!((cstr(p0), cstr(p1)), ("1.3.6.1.5.5.7.3.8".into(), "1.3.6.1.5.5.7.3.3".into()));
    let mut none = vec![0xEEu8; crate::layout::enhkey_usage_size(core::iter::empty())];
    crate::layout::write_enhkey_usage(core::iter::empty(), base, &mut none);
    assert_eq!(none, [0u8; 16]);
    // Key usage bits: digitalSignature | keyCertSign, and decipherOnly.
    assert_eq!(usage::key_usage_bits(&[0x03, 0x02, 0x01, 0x86]), Ok(&[0x86u8][..]));
    assert_eq!(usage::key_usage_bits(&[0x03, 0x03, 0x07, 0x80, 0x80]), Ok(&[0x80u8, 0x80][..]));
    assert_eq!(usage::key_usage_bits(&[0x04, 0x01, 0x00]), Err(status::CRYPT_E_ASN1_BADTAG));
    let mut buf = [0xFFu8; 4];
    usage::fill_intended(Some(&[0x86, 0x80]), &mut buf[..1]);
    assert_eq!(buf, [0x86, 0xFF, 0xFF, 0xFF]);
    usage::fill_intended(Some(&[0x86]), &mut buf);
    assert_eq!(buf, [0x86, 0, 0, 0]);
    usage::fill_intended(None, &mut buf);
    assert_eq!(buf, [0; 4]);
}
