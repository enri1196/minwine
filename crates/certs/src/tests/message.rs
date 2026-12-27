//! `CryptVerifyMessageSignature`'s check and WinTrust's provider block
//! (D954), on messages and images made here.

use std::string::ToString;
use std::vec;
use std::vec::Vec;

use nt_types::abi::{CmsgSignerInfo, Plain};

use super::*;
use crate::cert::Cert;
use crate::layout::{
    CryptProviderCert, CryptProviderData, CryptProviderSgnr, ProviderCert, ProviderView, SGNR_TYPE_TIMESTAMP,
    TRUSTERROR_MAX_STEPS, provider_data_size, write_provider_data,
};
use crate::message::{CRYPT_E_ASN1_EOD, CRYPT_E_NO_SIGNER, CRYPT_E_UNEXPECTED_MSG_TYPE, Give, decode, give};
use crate::pe::Image;
use crate::roots::{Anchor, Usages};
use crate::status;
use crate::trust::{Policy, provider};

/// `szOID_RSA_data`.
const DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01];

/// How a test message is signed.
#[derive(Clone, Copy)]
enum Signed {
    /// With the content-type and message-digest attributes.
    Attributes,
    /// The signature over the content itself.
    Plain,
}

/// A PKCS #7 SignedData of `inner` (a content element's encoding) of type
/// `ty`, signed by `pki`'s leaf (P-256, SHA-256), holding `certs`.
fn message_of(pki: &Pki, ty: &[u8], inner: &[u8], how: Signed, certs: &[&[u8]]) -> Vec<u8> {
    let sha256 = seq(&[oid_tlv(oid::SHA256), tlv(tag::NULL, &[])]);
    let value = crate::asn1::Tlv::whole(inner).unwrap().value.to_vec();
    let leaf = Cert::parse(&pki.leaf).unwrap();
    let sid = seq(&[leaf.issuer.to_vec(), uint(leaf.serial)]);
    let mut si = vec![small(1), sid, sha256.clone()];
    match how {
        Signed::Attributes => {
            let attrs = vec![
                seq(&[oid_tlv(oid::CONTENT_TYPE), set(&[oid_tlv(ty)])]),
                seq(&[
                    oid_tlv(oid::MESSAGE_DIGEST),
                    set(&[octets(Rc.digest(HashAlg::Sha256, &[&value]).unwrap().as_bytes())]),
                ]),
            ];
            let signed = set(&attrs);
            let signature = pki.leaf_key.sign(HashAlg::Sha256, &signed);
            let mut implicit = signed;
            implicit[0] = tag::context(0);
            si.extend([implicit, pki.leaf_key.sig_alg(HashAlg::Sha256), octets(&signature)]);
        }
        Signed::Plain => {
            let signature = pki.leaf_key.sign(HashAlg::Sha256, &value);
            si.extend([pki.leaf_key.sig_alg(HashAlg::Sha256), octets(&signature)]);
        }
    }
    let all: Vec<Vec<u8>> = certs.iter().map(|c| c.to_vec()).collect();
    let sd = seq(&[
        small(1),
        set(&[sha256]),
        seq(&[oid_tlv(ty), explicit(0, inner)]),
        tlv(tag::context(0), &all.concat()),
        set(&[seq(&si)]),
    ]);
    seq(&[oid_tlv(oid::SIGNED_DATA), explicit(0, &sd)])
}

fn data_message(pki: &Pki, content: &[u8], how: Signed) -> Vec<u8> {
    message_of(pki, DATA, &octets(content), how, &[&pki.root, &pki.leaf])
}

/// The first offset of `needle` in `hay`.
fn find(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).position(|w| w == needle).unwrap()
}

#[test]
fn a_signed_message_verifies_and_gives_its_content() {
    let pki = Pki::standard();
    for how in [Signed::Attributes, Signed::Plain] {
        let blob = data_message(&pki, b"minwine message", how);
        let m = decode(&blob, 0).unwrap();
        assert_eq!(m.content(), b"minwine message");
        let cert = m.signer_cert().unwrap();
        assert_eq!(cert.raw, &pki.leaf[..]);
        assert_eq!(m.signer_cert_index(), Some(1));
        assert_eq!(m.verify(&mut Rc, &cert), Ok(()));
        // Padding after the message is ignored (a WIN_CERTIFICATE's).
        let mut padded = blob.clone();
        padded.extend_from_slice(&[0; 7]);
        assert!(decode(&padded, 0).unwrap().verify(&mut Rc, &cert).is_ok());
        // Another certificate's key: an RSA key for an ECDSA signature is
        // an algorithm the key does not do; another P-256 key a wrong
        // signature.
        let root = Cert::parse(&pki.root).unwrap();
        assert_eq!(m.verify(&mut Rc, &root), Err(status::NTE_BAD_ALGID));
        let other_key = Key::p256(9);
        let other = Spec::new(5, cn("x"), cn("y"), &other_key).sign(&Key::root());
        assert_eq!(m.verify(&mut Rc, &Cert::parse(&other).unwrap()), Err(status::NTE_BAD_SIGNATURE));
    }
}

#[test]
fn another_content_type_gives_its_whole_encoding() {
    // Authenticode's content: a SEQUENCE, digested without its header and
    // handed out with it (D954 rule 4).
    let pki = Pki::standard();
    let inner = seq(&[seq(&[oid_tlv(oid::SPC_PE_IMAGE_DATA)]), seq(&[octets(&[7; 32])])]);
    let blob = message_of(&pki, oid::SPC_INDIRECT_DATA, &inner, Signed::Attributes, &[&pki.leaf]);
    let m = decode(&blob, 0).unwrap();
    assert_eq!(m.content(), &inner[..]);
    assert!(m.verify(&mut Rc, &m.signer_cert().unwrap()).is_ok());
}

#[test]
fn tampering_fails_with_windows_statuses() {
    let pki = Pki::standard();
    let blob = data_message(&pki, b"minwine message", Signed::Attributes);
    let leaf = Cert::parse(&pki.leaf).unwrap();
    // The content: the digest no longer matches.
    let mut c = blob.clone();
    let at = find(&c, b"minwine message");
    c[at] ^= 1;
    assert_eq!(decode(&c, 0).unwrap().verify(&mut Rc, &leaf), Err(status::CRYPT_E_HASH_VALUE));
    // Without attributes the signature covers the content.
    let mut p = data_message(&pki, b"minwine message", Signed::Plain);
    let at = find(&p, b"minwine message");
    p[at] ^= 1;
    assert_eq!(decode(&p, 0).unwrap().verify(&mut Rc, &leaf), Err(status::NTE_BAD_SIGNATURE));
    // The signature: its last byte (an ECDSA s) changed.
    let m = decode(&blob, 0).unwrap();
    let sig = m.signer.signature;
    let at = find(&blob, sig) + sig.len() - 1;
    let mut s = blob.clone();
    s[at] ^= 1;
    assert_eq!(decode(&s, 0).unwrap().verify(&mut Rc, &leaf), Err(status::NTE_BAD_SIGNATURE));
}

#[test]
fn bad_messages_and_indices_fail_with_windows_statuses() {
    let pki = Pki::standard();
    let blob = data_message(&pki, b"minwine message", Signed::Attributes);
    assert_eq!(decode(&blob, 1).err(), Some(CRYPT_E_NO_SIGNER));
    assert_eq!(decode(&blob, u32::MAX).err(), Some(CRYPT_E_NO_SIGNER));
    // Cut short, empty, or a length past the end: the end of the data.
    assert_eq!(decode(&blob[..blob.len() - 10], 0).err(), Some(CRYPT_E_ASN1_EOD));
    assert_eq!(decode(&[], 0).err(), Some(CRYPT_E_ASN1_EOD));
    assert_eq!(decode(&[0x30], 0).err(), Some(CRYPT_E_ASN1_EOD));
    assert_eq!(decode(&[0x30, 0x84, 0xFF, 0xFF, 0xFF, 0xFF, 0], 0).err(), Some(CRYPT_E_ASN1_EOD));
    // Not a SEQUENCE, or garbage inside one.
    assert_eq!(decode(&[0x04, 0x01, 0x00], 0).err(), Some(status::CRYPT_E_ASN1_BADTAG));
    assert_eq!(decode(&[0x30, 0x03, 0x02, 0x01, 0x00], 0).err(), Some(status::CRYPT_E_ASN1_BADTAG));
    // A ContentInfo of another type is not a signed message.
    let data = seq(&[oid_tlv(DATA), explicit(0, &octets(b"x"))]);
    assert_eq!(decode(&data, 0).err(), Some(CRYPT_E_UNEXPECTED_MSG_TYPE));
    // No certificates: no signer certificate to find.
    let bare = message_of(&pki, DATA, &octets(b"x"), Signed::Attributes, &[]);
    assert!(decode(&bare, 0).unwrap().signer_cert().is_none());
}

#[test]
fn the_size_protocol() {
    assert_eq!(give(0, false, 15), Give::SizeOnly);
    assert_eq!(give(u32::MAX, false, 15), Give::SizeOnly);
    assert_eq!(give(14, true, 15), Give::MoreData);
    assert_eq!(give(0, true, 15), Give::MoreData);
    assert_eq!(give(15, true, 15), Give::Write);
    assert_eq!(give(u32::MAX, true, 15), Give::Write);
    assert_eq!(give(0, true, 0), Give::Write);
}

#[test]
fn the_provider_block_points_at_its_parts() {
    let pki = Pki::standard();
    let file = sign(&image(), &pki, &[&pki.leaf], Stamp::None);
    let anchors = [Anchor { cert: Cert::parse(&pki.root).unwrap(), usages: Usages::All }];
    let image = Image::parse(&file).unwrap();
    let p = provider(&mut Rc, &image, &anchors, &Policy::of_flags(0, now())).unwrap();
    let els = p.chain.elements();
    assert_eq!(els.len(), 2);
    assert_eq!(els[0].cert.raw, &pki.leaf[..]);
    assert_eq!(els[1].cert.raw, &pki.root[..]);
    assert!(p.chain.anchor.is_some());
    assert_eq!(p.time, now());
    let certs = [
        ProviderCert { ctx: 0x1111, confidence: 0x1000_0000, ..ProviderCert::default() },
        ProviderCert { ctx: 0x2222, trusted_root: true, self_signed: true, ..ProviderCert::default() },
    ];
    let view = ProviderView {
        wintrust_data: 0x7777,
        opened_file: true,
        action: [9; 16],
        prov_flags: 0x1000,
        final_error: 0,
        system_time: 0x0123_4567_89AB_CDEF,
        store: 0x5555,
        msg: 0x6666,
        signer: Some((&p.signer, 0, crate::asn1::filetime(p.time))),
        certs: &certs,
        chain_context: 0x4444,
        stamp: None,
    };
    let base = 0x10_0000u64;
    let size = provider_data_size(&view);
    let mut out = vec![0u8; size];
    write_provider_data(&view, base, &mut out);
    let at = |a: u64| (a - base) as usize;
    let d = CryptProviderData::read_from(&out).unwrap();
    assert_eq!(d.cb_struct, 240);
    assert_eq!(d.f_opened_file, 1);
    assert_eq!((d.p_wintrust_data, d.h_msg, d.dw_prov_flags, d.f_recall_with_state), (0x7777, 0x6666, 0x1000, 1));
    assert_eq!((d.sft_system_time_low, d.sft_system_time_high), (0x89AB_CDEF, 0x0123_4567));
    assert_eq!(&out[at(d.pg_action_id)..at(d.pg_action_id) + 16], &[9; 16]);
    assert_eq!(d.cdw_trust_step_errors as usize, TRUSTERROR_MAX_STEPS);
    assert_eq!(d.ch_stores, 1);
    assert_eq!(u64::from_le_bytes(out[at(d.pah_stores)..at(d.pah_stores) + 8].try_into().unwrap()), 0x5555);
    assert_eq!(d.cs_signers, 1);
    let g = CryptProviderSgnr::read_from(&out[at(d.pas_signers)..]).unwrap();
    assert_eq!((g.cb_struct, g.cs_cert_chain, g.cs_counter_signers), (64, 2, 0));
    assert_eq!(g.p_chain_context, 0x4444);
    let ft = crate::asn1::filetime(now());
    assert_eq!((g.sft_verify_as_of_low, g.sft_verify_as_of_high), (ft as u32, (ft >> 32) as u32));
    let c0 = CryptProviderCert::read_from(&out[at(g.pas_cert_chain)..]).unwrap();
    let c1 = CryptProviderCert::read_from(&out[at(g.pas_cert_chain) + 88..]).unwrap();
    assert_eq!((c0.cb_struct, c0.p_cert, c0.dw_confidence, c0.f_trusted_root), (88, 0x1111, 0x1000_0000, 0));
    assert_eq!((c1.p_cert, c1.f_trusted_root, c1.f_self_signed), (0x2222, 1, 1));
    let si = CmsgSignerInfo::read_from(&out[at(g.ps_signer)..]).unwrap();
    assert_eq!(si.dw_version, 1);
    assert_eq!(si.auth_attrs.c_attr, 2);
    // Every pointer stays inside the block.
    assert!(at(g.ps_signer) < size && at(si.hash_algorithm.psz_obj_id) < size);
}

#[test]
fn a_timestamp_is_the_signers_countersigner() {
    let pki = Pki::standard();
    let anchors = [Anchor { cert: Cert::parse(&pki.root).unwrap(), usages: Usages::All }];
    let at = now() - 86_400;
    for stamp in [Stamp::Rfc3161(at), Stamp::Legacy(at)] {
        let file = sign(&image(), &pki, &[&pki.leaf], stamp);
        let image = Image::parse(&file).unwrap();
        let p = provider(&mut Rc, &image, &anchors, &Policy::of_flags(0, now())).unwrap();
        // The chain is checked at the timestamp's time.
        assert_eq!(p.time, at);
        let t = p.stamp.unwrap();
        assert_eq!(t.time, at);
        assert_eq!(t.chain.elements()[0].cert.raw, &pki.tsa[..]);
        let tcerts = [ProviderCert { ctx: 0x3333, ..ProviderCert::default() }];
        let view = ProviderView {
            wintrust_data: 0,
            opened_file: false,
            action: [0; 16],
            prov_flags: 0,
            final_error: 0,
            system_time: 0,
            store: 0,
            msg: 0,
            signer: Some((&p.signer, 0, crate::asn1::filetime(p.time))),
            certs: &[],
            chain_context: 0x8888,
            stamp: Some((&t.signer, crate::asn1::filetime(t.time), &tcerts)),
        };
        let base = 0x20_0000u64;
        let mut out = vec![0u8; provider_data_size(&view)];
        write_provider_data(&view, base, &mut out);
        let d = CryptProviderData::read_from(&out).unwrap();
        assert_eq!((d.ch_stores, d.pah_stores, d.f_opened_file), (0, 0, 0));
        let g = CryptProviderSgnr::read_from(&out[(d.pas_signers - base) as usize..]).unwrap();
        assert_eq!((g.cs_cert_chain, g.pas_cert_chain, g.cs_counter_signers, g.dw_signer_type), (0, 0, 1, 0));
        let c = CryptProviderSgnr::read_from(&out[(g.pas_counter_signers - base) as usize..]).unwrap();
        assert_eq!((c.dw_signer_type, c.cs_cert_chain, c.cs_counter_signers), (SGNR_TYPE_TIMESTAMP, 1, 0));
        // The signer's chain context is the signer's, not the timestamp's.
        assert_eq!((g.p_chain_context, c.p_chain_context), (0x8888, 0));
        let ft = crate::asn1::filetime(at);
        assert_eq!((c.sft_verify_as_of_low, c.sft_verify_as_of_high), (ft as u32, (ft >> 32) as u32));
        let cc = CryptProviderCert::read_from(&out[(c.pas_cert_chain - base) as usize..]).unwrap();
        assert_eq!(cc.p_cert, 0x3333);
        let si = CmsgSignerInfo::read_from(&out[(c.ps_signer - base) as usize..]).unwrap();
        assert!(si.auth_attrs.c_attr >= 1);
    }
    // No timestamp: no countersigner.
    let file = sign(&image(), &pki, &[&pki.leaf], Stamp::None);
    let p = provider(&mut Rc, &Image::parse(&file).unwrap(), &anchors, &Policy::of_flags(0, now())).unwrap();
    assert!(p.stamp.is_none());
}

// ------------------------------------------- CryptMsgControl's pieces (D1027)

/// `oid`'s dotted string.
fn dotted(oid: &[u8]) -> std::string::String {
    let mut s = std::string::String::new();
    crate::asn1::write_dotted(oid, &mut s).unwrap();
    s
}

#[test]
fn a_public_key_info_verifies_as_its_certificate_does() {
    use crate::message::key_of_info;
    let pki = Pki::standard();
    let blob = data_message(&pki, b"minwine message", Signed::Attributes);
    let m = decode(&blob, 0).unwrap();
    for der in [&pki.leaf, &pki.root] {
        let c = Cert::parse(der).unwrap();
        let mut buf = [0u8; 64];
        let d = dotted(c.key_algorithm.oid);
        let key = key_of_info(d.as_bytes(), &mut buf, c.key_algorithm.params, u32::from(c.key_unused_bits), c.key);
        assert!(key.is_some());
        assert_eq!(key, PublicKey::of(&c));
        assert_eq!(m.verify_key(&mut Rc, key), m.verify(&mut Rc, &c));
    }
    let leaf = Cert::parse(&pki.leaf).unwrap();
    let mut buf = [0u8; 64];
    let d = dotted(leaf.key_algorithm.oid);
    let key = key_of_info(d.as_bytes(), &mut buf, leaf.key_algorithm.params, 0, leaf.key);
    assert_eq!(m.verify_key(&mut Rc, key), Ok(()));
    // A malformed OID string, unused bits in the key, or no key at all.
    let mut buf = [0u8; 64];
    assert!(key_of_info(b"1.2.", &mut buf, leaf.key_algorithm.params, 0, leaf.key).is_none());
    let mut buf = [0u8; 64];
    assert!(key_of_info(d.as_bytes(), &mut buf, leaf.key_algorithm.params, 1, leaf.key).is_none());
    let mut buf = [0u8; 64];
    assert!(key_of_info(d.as_bytes(), &mut buf, leaf.key_algorithm.params, 256, leaf.key).is_none());
    assert_eq!(m.verify_key(&mut Rc, None), Err(status::NTE_BAD_ALGID));
    // A changed signature fails as with the certificate.
    let sig = m.signer.signature;
    let at = find(&blob, sig) + sig.len() - 1;
    let mut s = blob.clone();
    s[at] ^= 1;
    assert_eq!(decode(&s, 0).unwrap().verify_key(&mut Rc, key), Err(status::NTE_BAD_SIGNATURE));
}

#[test]
fn a_signer_is_found_by_issuer_and_serial() {
    use crate::message::signer_index;
    let pki = Pki::standard();
    let blob = data_message(&pki, b"minwine message", Signed::Plain);
    let sd = decode(&blob, 0).unwrap().sd;
    let leaf = Cert::parse(&pki.leaf).unwrap();
    assert_eq!(signer_index(&sd, leaf.issuer, leaf.serial), Some(0));
    // The serial compared as an integer: leading zero octets do not count.
    let mut padded = vec![0, 0];
    padded.extend_from_slice(leaf.serial);
    assert_eq!(signer_index(&sd, leaf.issuer, &padded), Some(0));
    let root = Cert::parse(&pki.root).unwrap();
    assert_eq!(signer_index(&sd, root.issuer, root.serial), None);
    assert_eq!(signer_index(&sd, leaf.subject, leaf.serial), None);
}

/// An Authenticode `SpcIndirectDataContent` for a PE: `SpcPeImageData`
/// (flags and an empty file link), then SHA-256 and the digest.
fn indirect_content(digest: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let value = seq(&[tlv(0x03, &[0]), tlv(0xA0, &tlv(0xA2, &tlv(0x80, &[])))]);
    let content = seq(&[
        seq(&[oid_tlv(oid::SPC_PE_IMAGE_DATA), value.clone()]),
        seq(&[seq(&[oid_tlv(oid::SHA256), tlv(tag::NULL, &[])]), octets(digest)]),
    ]);
    (content, value)
}

#[test]
fn the_content_param_gives_the_indirect_data_encoding() {
    let pki = Pki::standard();
    let (inner, _) = indirect_content(&[7; 32]);
    let blob = message_of(&pki, oid::SPC_INDIRECT_DATA, &inner, Signed::Attributes, &[&pki.leaf]);
    let sd = decode(&blob, 0).unwrap().sd;
    assert_eq!(crate::message::content_of(&sd), &inner[..]);
    // The data type's: an OCTET STRING's octets.
    let data = data_message(&pki, b"minwine message", Signed::Plain);
    assert_eq!(crate::message::content_of(&decode(&data, 0).unwrap().sd), b"minwine message");
}

#[test]
fn sip_indirect_data_points_into_its_block() {
    use crate::layout::{SipIndirectData, sip_indirect_data_size, write_sip_indirect_data};
    use crate::pkcs7::IndirectData;
    let digest = [0x5A; 32];
    let (content, value) = indirect_content(&digest);
    let d = IndirectData::parse(crate::asn1::Tlv::whole(&content).unwrap()).unwrap();
    assert_eq!(d.data_type, oid::SPC_PE_IMAGE_DATA);
    assert_eq!(d.data_value, &value[..]);
    assert_eq!(d.digest, &digest[..]);
    let n = sip_indirect_data_size(&d);
    let base = 0x7_0000_1000u64;
    let mut out = vec![0xCCu8; n];
    write_sip_indirect_data(&d, base, &mut out);
    let s = SipIndirectData::read_from(&out[..SipIndirectData::SIZE]).unwrap();
    let at = |p: u64| usize::try_from(p - base).unwrap();
    let cstr = |p: u64| {
        let o = at(p);
        let end = o + out[o..].iter().position(|&b| b == 0).unwrap();
        std::str::from_utf8(&out[o..end]).unwrap().to_string()
    };
    assert_eq!(cstr(s.data_psz_obj_id), "1.3.6.1.4.1.311.2.1.15");
    assert_eq!(s.data_value.cb_data as usize, value.len());
    let v = at(s.data_value.pb_data);
    assert_eq!(&out[v..v + value.len()], &value[..]);
    assert_eq!(cstr(s.digest_algorithm.psz_obj_id), "2.16.840.1.101.3.4.2.1");
    assert_eq!(s.digest_algorithm.parameters.cb_data, 2);
    let p = at(s.digest_algorithm.parameters.pb_data);
    assert_eq!(&out[p..p + 2], &[tag::NULL, 0]);
    assert_eq!(s.digest.cb_data, 32);
    let g = at(s.digest.pb_data);
    assert_eq!(&out[g..g + 32], &digest[..]);
    // Everything lies inside the block, each part 8-aligned.
    for p in [s.data_psz_obj_id, s.data_value.pb_data, s.digest_algorithm.psz_obj_id, s.digest.pb_data] {
        assert!(at(p) >= SipIndirectData::SIZE && at(p) < n);
        assert_eq!(p % 8, 0);
    }
    // Written again for another address, only the pointers change.
    let mut again = vec![0xCCu8; n];
    write_sip_indirect_data(&d, base + 0x100, &mut again);
    assert_eq!(out[SipIndirectData::SIZE..], again[SipIndirectData::SIZE..]);
    // No value: an empty blob, no pointer.
    let bare = seq(&[seq(&[oid_tlv(oid::SPC_PE_IMAGE_DATA)]), seq(&[seq(&[oid_tlv(oid::SHA256)]), octets(&digest)])]);
    let d = IndirectData::parse(crate::asn1::Tlv::whole(&bare).unwrap()).unwrap();
    assert!(d.data_value.is_empty());
    let mut out = vec![0u8; sip_indirect_data_size(&d)];
    write_sip_indirect_data(&d, base, &mut out);
    let s = SipIndirectData::read_from(&out[..SipIndirectData::SIZE]).unwrap();
    assert_eq!(s.data_value.cb_data, 0);
    assert_eq!(s.digest_algorithm.parameters.cb_data, 0);
}
