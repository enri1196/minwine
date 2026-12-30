//! The trust anchors (D739 §5): the pinned roots, with the usages
//! Microsoft's `authroot.stl` gives them, and roots the caller adds (the
//! machine's root store).

use nt_types::abi::Plain;

use crate::asn1::{self, Children, Tlv, tag};
use crate::cert::Cert;
use crate::oid;

/// A pinned root: its certificate and its usages.
#[derive(Clone, Copy, Debug)]
pub struct Pinned {
    pub der: &'static [u8],
    pub usages: &'static [&'static [u8]],
}

/// 1.3.6.1.5.5.7.3.1 (server authentication).
const SERVER_AUTH: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01];
/// 1.3.6.1.5.5.7.3.2 (client authentication).
const CLIENT_AUTH: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x02];
/// 1.3.6.1.5.5.7.3.4 (e-mail protection).
const EMAIL: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x04];
/// 1.3.6.1.5.5.7.3.6 (IPsec tunnel).
const IPSEC_TUNNEL: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x06];
/// 1.3.6.1.5.5.7.3.7 (IPsec user).
const IPSEC_USER: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x07];
/// 1.3.6.1.4.1.311.10.3.4 (EFS).
const EFS: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x0A, 0x03, 0x04];

/// The pinned roots, as `roots/README.md` lists them.
pub const PINNED: &[Pinned] = &[
    Pinned { der: include_bytes!("../roots/globalsign-code-signing-root-r45.cer"), usages: &[oid::CODE_SIGNING] },
    Pinned { der: include_bytes!("../roots/globalsign-timestamping-root-r45.cer"), usages: &[oid::TIME_STAMPING] },
    Pinned {
        der: include_bytes!("../roots/certum-trusted-network-ca-2.cer"),
        usages: &[CLIENT_AUTH, oid::CODE_SIGNING, EMAIL, SERVER_AUTH],
    },
    Pinned {
        der: include_bytes!("../roots/certum-trusted-network-ca.cer"),
        usages: &[
            CLIENT_AUTH,
            oid::CODE_SIGNING,
            EFS,
            EMAIL,
            IPSEC_TUNNEL,
            IPSEC_USER,
            SERVER_AUTH,
            oid::TIME_STAMPING,
        ],
    },
    // Its usages that `authroot.stl` has not disallowed (D1012).
    Pinned {
        der: include_bytes!("../roots/entrust-net-certification-authority-2048.cer"),
        usages: &[CLIENT_AUTH, oid::CODE_SIGNING, EMAIL, oid::TIME_STAMPING],
    },
    // Mozilla's list, and so a host's bundle, no longer has it (D1207).
    Pinned {
        der: include_bytes!("../roots/digicert-assured-id-root-ca.cer"),
        usages: &[CLIENT_AUTH, oid::CODE_SIGNING, EMAIL, SERVER_AUTH, oid::TIME_STAMPING],
    },
    // Expired at the end of 2020: it answers for the time stamps before (D1207).
    Pinned { der: include_bytes!("../roots/thawte-timestamping-ca.cer"), usages: &[oid::TIME_STAMPING] },
    // Microsoft's own until 2020, under what it signed and stamped before (D1631).
    Pinned {
        der: include_bytes!("../roots/microsoft-root-authority.cer"),
        usages: &[oid::CODE_SIGNING, oid::TIME_STAMPING],
    },
];

/// What an anchor may be used for.
#[derive(Clone, Copy, Debug)]
pub enum Usages<'a> {
    /// Every usage (a root store entry without a usage property).
    All,
    /// These purposes' OIDs.
    List(&'a [&'a [u8]]),
    /// A `CERT_ENHKEY_USAGE_PROP_ID` value: the encoded `SEQUENCE OF OID`.
    Encoded(&'a [u8]),
}

impl Usages<'_> {
    pub fn allows(&self, purpose: &[u8]) -> bool {
        match self {
            Usages::All => true,
            Usages::List(l) => l.contains(&purpose),
            Usages::Encoded(e) => Tlv::whole(e)
                .and_then(|t| t.expect(tag::SEQUENCE))
                .map(|t| t.children().filter_map(|p| p.ok()).any(|p| asn1::oid(p).ok() == Some(purpose)))
                .unwrap_or(false),
        }
    }
}

/// A trusted root.
#[derive(Clone, Copy, Debug)]
pub struct Anchor<'a> {
    pub cert: Cert<'a>,
    pub usages: Usages<'a>,
    /// A public authority's, one of [`PINNED`]: no certificate below it may have
    /// an MD5 signature (D1635).
    pub is_public: bool,
}

impl<'a> Anchor<'a> {
    pub fn new(cert: Cert<'a>, usages: Usages<'a>) -> Anchor<'a> {
        Anchor { cert, usages, is_public: PINNED.iter().any(|p| p.der == cert.raw) }
    }
}

/// The pinned roots as anchors (each parses: `tests` checks it).
pub fn pinned() -> impl Iterator<Item = Anchor<'static>> + Clone {
    PINNED.iter().filter_map(|p| Some(Anchor::new(Cert::parse(p.der).ok()?, Usages::List(p.usages))))
}

/// `CERT_CERT_PROP_ID`.
pub const CERT_CERT_PROP_ID: u32 = 32;
/// `CERT_ENHKEY_USAGE_PROP_ID`.
pub const CERT_ENHKEY_USAGE_PROP_ID: u32 = 9;

nt_types::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// One property record's header in a serialized certificate element
    /// (inferred: the form of a system store's `Blob` values).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PropHeader {
        pub id: u32 = 0,
        pub encoding: u32 = 4,
        pub length: u32 = 8,
    }
}

/// A root store entry's `Blob` value (a serialized certificate element:
/// `{property id, 1, length, bytes}` records, inferred): the certificate
/// and its usage property, if any.
pub fn store_element(blob: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    let mut rest = blob;
    let (mut cert, mut usage) = (None, None);
    while let Some(h) = PropHeader::read_from(rest) {
        let tail = &rest[PropHeader::SIZE..];
        let len = h.length as usize;
        let data = tail.get(..len)?;
        match h.id {
            CERT_CERT_PROP_ID => cert = Some(data),
            CERT_ENHKEY_USAGE_PROP_ID => usage = Some(data),
            _ => {}
        }
        rest = &tail[len..];
    }
    Some((cert?, usage))
}

/// The usage purposes of an encoded `SEQUENCE OF OID`, checked.
pub fn usage_list_ok(e: &[u8]) -> bool {
    Tlv::whole(e)
        .and_then(|t| t.expect(tag::SEQUENCE))
        .map(|t| Children::new(t.value).all(|p| p.is_ok_and(|p| asn1::oid(p).is_ok())))
        .unwrap_or(false)
}
