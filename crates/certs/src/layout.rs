//! The blocks crypt32 hands out, as bytes for a given guest address
//! (D739 §3): a `CERT_CONTEXT` with its `CERT_INFO`, and a
//! `CMSG_SIGNER_INFO`, each followed by what it points to.

use nt_types::abi::{
    CertContext, CertExtension, CertInfo, CertPublicKeyInfo, CmsgSignerInfo, CryptAlgorithmIdentifier, CryptAttribute,
    CryptAttributes, CryptBitBlob, CryptBlob, Plain,
};

use crate::asn1;
use crate::cert::{Algorithm, Cert};
use crate::pkcs7::{Attribute, IndirectData, SignerId, SignerInfo};

/// `X509_ASN_ENCODING | PKCS_7_ASN_ENCODING`.
pub const ENCODING: u32 = 0x0001_0001;

/// Where the parts of a block go: a dry run counts, a real run writes into
/// `out` (`len` bytes long), each part's address being `base` plus its
/// offset.
struct Arena<'o> {
    out: Option<&'o mut [u8]>,
    base: u64,
    at: usize,
}

impl<'o> Arena<'o> {
    fn align(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }

    /// Room for `n` bytes, 8-aligned: its offset.
    fn reserve(&mut self, n: usize) -> usize {
        self.align();
        let at = self.at;
        self.at += n;
        at
    }

    fn addr(&self, at: usize) -> u64 {
        self.base + at as u64
    }

    fn put<T: Plain>(&mut self, at: usize, v: &T) {
        if let Some(o) = self.out.as_deref_mut() {
            v.write_to(&mut o[at..]);
        }
    }

    /// `b`'s copy: its blob (NULL for an empty one).
    fn bytes(&mut self, b: &[u8]) -> CryptBlob {
        if b.is_empty() {
            return CryptBlob::default();
        }
        let at = self.at;
        self.at += b.len();
        if let Some(o) = self.out.as_deref_mut() {
            o[at..at + b.len()].copy_from_slice(b);
        }
        CryptBlob { cb_data: b.len() as u32, pb_data: self.addr(at) }
    }

    /// `b` reversed (an integer made little-endian).
    fn reversed(&mut self, b: &[u8]) -> CryptBlob {
        let at = self.at;
        self.at += b.len();
        if let Some(o) = self.out.as_deref_mut() {
            for (d, s) in o[at..at + b.len()].iter_mut().zip(b.iter().rev()) {
                *d = *s;
            }
        }
        CryptBlob { cb_data: b.len() as u32, pb_data: if b.is_empty() { 0 } else { self.addr(at) } }
    }

    /// The OID's dotted form, NUL-terminated: its address.
    fn oid(&mut self, oid: &[u8]) -> u64 {
        let start = self.at;
        struct W<'w, 'o>(&'w mut Arena<'o>);
        impl core::fmt::Write for W<'_, '_> {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                let at = self.0.at;
                self.0.at += s.len();
                if let Some(o) = self.0.out.as_deref_mut() {
                    o[at..at + s.len()].copy_from_slice(s.as_bytes());
                }
                Ok(())
            }
        }
        let _ = asn1::write_dotted(oid, &mut W(self));
        self.bytes(&[0]);
        self.addr(start)
    }

    fn algorithm(&mut self, a: &Algorithm<'_>) -> CryptAlgorithmIdentifier {
        let psz_obj_id = self.oid(a.oid);
        CryptAlgorithmIdentifier { psz_obj_id, parameters: self.bytes(a.params) }
    }

    /// A span of the copy of `whole` at `copy`: its blob.
    fn within(&self, copy: CryptBlob, whole: &[u8], part: &[u8]) -> CryptBlob {
        if part.is_empty() {
            return CryptBlob::default();
        }
        let off = part.as_ptr() as usize - whole.as_ptr() as usize;
        debug_assert!(off + part.len() <= whole.len());
        CryptBlob { cb_data: part.len() as u32, pb_data: copy.pb_data + off as u64 }
    }
}

/// Write (or, with `out` `None`, measure) the context block of `cert` at
/// `base`, in store `store`: its size.
fn context(cert: &Cert<'_>, base: u64, store: u64, out: Option<&mut [u8]>) -> usize {
    let mut a = Arena { out, base, at: 0 };
    let ctx_at = a.reserve(CertContext::SIZE);
    let info_at = a.reserve(CertInfo::SIZE);
    let exts: usize = cert.extension_list().filter(|e| e.is_ok()).count();
    let ext_at = a.reserve(exts * CertExtension::SIZE);
    a.align();
    let enc = a.bytes(cert.raw);
    let serial = a.reversed(cert.serial);
    let signature_algorithm = a.algorithm(&cert.signature_algorithm);
    let key_algorithm = a.algorithm(&cert.key_algorithm);
    let bit = |a: &Arena<'_>, b: &[u8], unused: u8| {
        let blob = a.within(enc, cert.raw, b);
        CryptBitBlob { cb_data: blob.cb_data, pb_data: blob.pb_data, c_unused_bits: u32::from(unused) }
    };
    let uid = |a: &Arena<'_>, u: Option<(u8, &[u8])>| u.map_or(CryptBitBlob::default(), |(n, b)| bit(a, b, n));
    for (i, e) in cert.extension_list().filter_map(|e| e.ok()).enumerate() {
        let psz_obj_id = a.oid(e.oid);
        let x =
            CertExtension { psz_obj_id, f_critical: i32::from(e.critical), value: a.within(enc, cert.raw, e.value) };
        a.put(ext_at + i * CertExtension::SIZE, &x);
    }
    let info = CertInfo {
        dw_version: cert.version,
        serial_number: serial,
        signature_algorithm,
        issuer: a.within(enc, cert.raw, cert.issuer),
        not_before: asn1::filetime(cert.not_before),
        not_after: asn1::filetime(cert.not_after),
        subject: a.within(enc, cert.raw, cert.subject),
        subject_public_key_info: CertPublicKeyInfo {
            algorithm: key_algorithm,
            public_key: bit(&a, cert.key, cert.key_unused_bits),
        },
        issuer_unique_id: uid(&a, cert.issuer_uid),
        subject_unique_id: uid(&a, cert.subject_uid),
        c_extension: exts as u32,
        rg_extension: if exts == 0 { 0 } else { a.addr(ext_at) },
    };
    a.put(info_at, &info);
    let ctx = CertContext {
        dw_cert_encoding_type: ENCODING,
        pb_cert_encoded: enc.pb_data,
        cb_cert_encoded: enc.cb_data,
        p_cert_info: a.addr(info_at),
        h_cert_store: store,
    };
    a.put(ctx_at, &ctx);
    a.at
}

/// The size of `cert`'s context block.
pub fn context_size(cert: &Cert<'_>) -> usize {
    context(cert, 0, 0, None)
}

/// Write `cert`'s context block, for the address `base`, into `out`
/// (`context_size` bytes): the `CERT_CONTEXT` first, then its
/// `CERT_INFO`, its extensions, the encoded certificate and the strings.
pub fn write_context(cert: &Cert<'_>, base: u64, store: u64, out: &mut [u8]) {
    context(cert, base, store, Some(out));
}

nt_types::abi_struct! {
    #[layout(size = 16, plain)]
    /// `CERT_ENHKEY_USAGE` (`CTL_USAGE`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CtlUsage {
        pub c_usage_identifier: u32 = 0,
        pub rgpsz_usage_identifier: u64 = 8,
    }
}

/// Write (or measure) a `CERT_ENHKEY_USAGE` for `oids` at `base` (D904):
/// the structure (`rgpszUsageIdentifier` NULL with no purpose), the
/// pointer array, then each dotted OID with its NUL.
fn enhkey_usage<'a>(oids: impl Iterator<Item = &'a [u8]> + Clone, base: u64, out: Option<&mut [u8]>) -> usize {
    let mut a = Arena { out, base, at: 0 };
    let head = a.reserve(CtlUsage::SIZE);
    let n = oids.clone().count();
    let arr = a.reserve(8 * n);
    for (i, o) in oids.enumerate() {
        let p = a.oid(o);
        a.put(arr + 8 * i, &p);
    }
    let rg = if n == 0 { 0 } else { a.addr(arr) };
    a.put(head, &CtlUsage { c_usage_identifier: n as u32, rgpsz_usage_identifier: rg });
    a.at
}

/// The size of the `CERT_ENHKEY_USAGE` block for `oids`.
pub fn enhkey_usage_size<'a>(oids: impl Iterator<Item = &'a [u8]> + Clone) -> usize {
    enhkey_usage(oids, 0, None)
}

/// Write the `CERT_ENHKEY_USAGE` block for `oids`, for the address `base`,
/// into `out` (`enhkey_usage_size` bytes).
pub fn write_enhkey_usage<'a>(oids: impl Iterator<Item = &'a [u8]> + Clone, base: u64, out: &mut [u8]) {
    enhkey_usage(oids, base, Some(out));
}

fn attributes<'a>(a: &mut Arena<'_>, attrs: impl Iterator<Item = Attribute<'a>> + Clone) -> CryptAttributes {
    let n = attrs.clone().count();
    if n == 0 {
        return CryptAttributes::default();
    }
    let arr = a.reserve(n * CryptAttribute::SIZE);
    for (i, at) in attrs.enumerate() {
        let vals = at.values().count();
        let varr = a.reserve(vals * CryptBlob::SIZE);
        for (k, v) in at.values().enumerate() {
            let b = a.bytes(v.raw);
            a.put(varr + k * CryptBlob::SIZE, &b);
        }
        let psz_obj_id = a.oid(at.oid);
        let x = CryptAttribute { psz_obj_id, c_value: vals as u32, rg_value: if vals == 0 { 0 } else { a.addr(varr) } };
        a.put(arr + i * CryptAttribute::SIZE, &x);
    }
    CryptAttributes { c_attr: n as u32, rg_attr: a.addr(arr) }
}

fn signer_info(s: &SignerInfo<'_>, base: u64, out: Option<&mut [u8]>) -> usize {
    let mut a = Arena { out, base, at: 0 };
    let head = a.reserve(CmsgSignerInfo::SIZE);
    let auth_attrs = attributes(&mut a, s.signed());
    let unauth_attrs = attributes(&mut a, s.unsigned());
    a.align();
    let (issuer, serial_number) = match s.sid {
        SignerId::IssuerSerial { issuer, serial } => (a.bytes(issuer), a.reversed(serial)),
        // A key identifier signer has no issuer and serial; Windows puts
        // the identifier in a special name form (not modelled: empty).
        SignerId::KeyId(_) => (CryptBlob::default(), CryptBlob::default()),
    };
    let hash_algorithm = a.algorithm(&s.digest_algorithm);
    let hash_encryption_algorithm = a.algorithm(&s.signature_algorithm);
    let encrypted_hash = a.bytes(s.signature);
    let v = CmsgSignerInfo {
        dw_version: s.version as u32,
        issuer,
        serial_number,
        hash_algorithm,
        hash_encryption_algorithm,
        encrypted_hash,
        auth_attrs,
        unauth_attrs,
    };
    a.put(head, &v);
    a.at
}

/// The size of a `CMSG_SIGNER_INFO` block for `s`.
pub fn signer_info_size(s: &SignerInfo<'_>) -> usize {
    signer_info(s, 0, None)
}

/// Write `s`'s `CMSG_SIGNER_INFO` block, for the address `base`, into
/// `out` (`signer_info_size` bytes).
pub fn write_signer_info(s: &SignerInfo<'_>, base: u64, out: &mut [u8]) {
    signer_info(s, base, Some(out));
}

// ------------------------------------------- Authenticode content (D1027)

nt_types::abi_struct! {
    #[layout(size = 64, plain)]
    /// `SIP_INDIRECT_DATA` (`mssip.h`): `Data` is a
    /// `CRYPT_ATTRIBUTE_TYPE_VALUE` (the OID, then the value's encoding).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SipIndirectData {
        pub data_psz_obj_id: u64 = 0,
        pub data_value: CryptBlob = 8,
        pub digest_algorithm: CryptAlgorithmIdentifier = 24,
        pub digest: CryptBlob = 48,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, plain)]
    /// `CMSG_CTRL_VERIFY_SIGNATURE_EX_PARA` (`wincrypt.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CmsgCtrlVerifySignatureExPara {
        pub cb_size: u32 = 0,
        pub h_crypt_prov: u64 = 8,
        pub dw_signer_index: u32 = 16,
        pub dw_signer_type: u32 = 20,
        pub pv_signer: u64 = 24,
    }
}

/// Write (or measure) the `SIP_INDIRECT_DATA` of `d` at `base`
/// (`CryptDecodeObjectEx(SPC_INDIRECT_DATA_OBJID)`, D1027): the structure,
/// then the data's value encoding, the digest algorithm's parameters, the
/// digest and the two dotted OIDs, each part 8-aligned where it starts
/// (the order and the packing are inferred).
fn sip_indirect_data(d: &IndirectData<'_>, base: u64, out: Option<&mut [u8]>) -> usize {
    let mut a = Arena { out, base, at: 0 };
    let head = a.reserve(SipIndirectData::SIZE);
    a.align();
    let data_value = a.bytes(d.data_value);
    a.align();
    let digest_algorithm = a.algorithm(&d.digest_algorithm);
    a.align();
    let digest = a.bytes(d.digest);
    a.align();
    let data_psz_obj_id = a.oid(d.data_type);
    a.put(head, &SipIndirectData { data_psz_obj_id, data_value, digest_algorithm, digest });
    a.at
}

/// The size of the `SIP_INDIRECT_DATA` block for `d`.
pub fn sip_indirect_data_size(d: &IndirectData<'_>) -> usize {
    sip_indirect_data(d, 0, None)
}

/// Write `d`'s `SIP_INDIRECT_DATA` block, for the address `base`, into
/// `out` (`sip_indirect_data_size` bytes).
pub fn write_sip_indirect_data(d: &IndirectData<'_>, base: u64, out: &mut [u8]) {
    sip_indirect_data(d, base, Some(out));
}

// ------------------------------------------------------------- chains (D910)

nt_types::abi_struct! {
    #[layout(size = 72, plain)]
    /// `CERT_CHAIN_CONTEXT` (its `TrustStatus` and `ChainId` inline).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertChainContext {
        pub cb_size: u32 = 0,
        pub error_status: u32 = 4,
        pub info_status: u32 = 8,
        pub c_chain: u32 = 12,
        pub rgp_chain: u64 = 16,
        pub c_lower_quality_chain_context: u32 = 24,
        pub rgp_lower_quality_chain_context: u64 = 32,
        pub f_has_revocation_freshness_time: u32 = 40,
        pub dw_revocation_freshness_time: u32 = 44,
        pub dw_create_flags: u32 = 48,
        pub chain_id0: u32 = 52,
        pub chain_id1: u32 = 56,
        pub chain_id2: u32 = 60,
        pub chain_id3: u32 = 64,
    }
}

nt_types::abi_struct! {
    #[layout(size = 40, plain)]
    /// `CERT_SIMPLE_CHAIN`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertSimpleChain {
        pub cb_size: u32 = 0,
        pub error_status: u32 = 4,
        pub info_status: u32 = 8,
        pub c_element: u32 = 12,
        pub rgp_element: u64 = 16,
        pub p_trust_list_info: u64 = 24,
        pub f_has_revocation_freshness_time: u32 = 32,
        pub dw_revocation_freshness_time: u32 = 36,
    }
}

nt_types::abi_struct! {
    #[layout(size = 56, plain)]
    /// `CERT_CHAIN_ELEMENT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertChainElement {
        pub cb_size: u32 = 0,
        pub p_cert_context: u64 = 8,
        pub error_status: u32 = 16,
        pub info_status: u32 = 20,
        pub p_revocation_info: u64 = 24,
        pub p_issuance_usage: u64 = 32,
        pub p_application_usage: u64 = 40,
        pub pwsz_extended_error_info: u64 = 48,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, plain)]
    /// The head of `CERT_CHAIN_PARA`: `cbSize` and `RequestedUsage` (the
    /// rest is read only when `cbSize` covers it, and nothing there is used).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertChainParaHead {
        pub cb_size: u32 = 0,
        pub _pad0: u32 = 4,
        pub usage_type: u32 = 8,
        pub _pad1: u32 = 12,
        pub c_usage_identifier: u32 = 16,
        pub rgpsz_usage_identifier: u64 = 24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 88, plain)]
    /// `CERT_CHAIN_ENGINE_CONFIG` (Windows 7's, with the exclusive stores).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertChainEngineConfig {
        pub cb_size: u32 = 0,
        pub h_restricted_root: u64 = 8,
        pub h_restricted_trust: u64 = 16,
        pub h_restricted_other: u64 = 24,
        pub c_additional_store: u32 = 32,
        pub rgh_additional_store: u64 = 40,
        pub dw_flags: u32 = 48,
        pub dw_url_retrieval_timeout: u32 = 52,
        pub maximum_cached_certificates: u32 = 56,
        pub cycle_detection_modulus: u32 = 60,
        pub h_exclusive_root: u64 = 64,
        pub h_exclusive_trusted_people: u64 = 72,
        pub dw_exclusive_flags: u32 = 80,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, plain)]
    /// `CERT_CHAIN_POLICY_PARA`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertChainPolicyPara {
        pub cb_size: u32 = 0,
        pub dw_flags: u32 = 4,
        pub pv_extra_policy_para: u64 = 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, plain)]
    /// `CERT_CHAIN_POLICY_STATUS`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertChainPolicyStatus {
        pub cb_size: u32 = 0,
        pub dw_error: u32 = 4,
        pub l_chain_index: i32 = 8,
        pub l_element_index: i32 = 12,
        pub pv_extra_policy_status: u64 = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, plain)]
    /// `SSL_EXTRA_CERT_CHAIN_POLICY_PARA` (`HTTPSPolicyCallbackData`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SslExtraPolicyPara {
        pub cb_size: u32 = 0,
        pub dw_auth_type: u32 = 4,
        pub fdw_checks: u32 = 8,
        pub pwsz_server_name: u64 = 16,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, plain)]
    /// `CERT_CREATE_CONTEXT_PARA` (its first three members).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertCreateContextPara {
        pub cb_size: u32 = 0,
        pub pfn_free: u64 = 8,
        pub pv_free: u64 = 16,
    }
}

/// One element of a chain block: its context (a counted reference the
/// chain holds), its trust bits and its application usage (`None`: any).
#[derive(Clone, Copy, Debug)]
pub struct ChainItem<'u> {
    pub ctx: u64,
    pub error: u32,
    pub info: u32,
    pub usage: Option<&'u [&'u [u8]]>,
}

/// Write (or measure) a chain block at `base`: the `CERT_CHAIN_CONTEXT`
/// with one `CERT_SIMPLE_CHAIN` of `items` (leaf first), the element
/// array, the elements and their `CERT_ENHKEY_USAGE` blocks. The chain's
/// status is `status` (error, information); each `cbSize` is its
/// structure's size.
fn chain_context(
    items: &[ChainItem<'_>],
    status: (u32, u32),
    create_flags: u32,
    base: u64,
    out: Option<&mut [u8]>,
) -> usize {
    let mut a = Arena { out, base, at: 0 };
    let ctx_at = a.reserve(CertChainContext::SIZE);
    let chains_at = a.reserve(8);
    let simple_at = a.reserve(CertSimpleChain::SIZE);
    let n = items.len();
    let rg_at = a.reserve(8 * n);
    let el_at = a.reserve(CertChainElement::SIZE * n);
    for (i, it) in items.iter().enumerate() {
        let usage = match it.usage {
            Some(list) => {
                let head = a.reserve(CtlUsage::SIZE);
                let arr = a.reserve(8 * list.len());
                for (k, o) in list.iter().enumerate() {
                    let p = a.oid(o);
                    a.put(arr + 8 * k, &p);
                }
                let rg = if list.is_empty() { 0 } else { a.addr(arr) };
                a.put(head, &CtlUsage { c_usage_identifier: list.len() as u32, rgpsz_usage_identifier: rg });
                a.addr(head)
            }
            None => 0,
        };
        let el = CertChainElement {
            cb_size: CertChainElement::SIZE as u32,
            p_cert_context: it.ctx,
            error_status: it.error,
            info_status: it.info,
            p_application_usage: usage,
            ..CertChainElement::default()
        };
        let at = el_at + i * CertChainElement::SIZE;
        a.put(at, &el);
        let p = a.addr(at);
        a.put(rg_at + 8 * i, &p);
    }
    let simple = CertSimpleChain {
        cb_size: CertSimpleChain::SIZE as u32,
        error_status: status.0,
        info_status: status.1,
        c_element: n as u32,
        rgp_element: if n == 0 { 0 } else { a.addr(rg_at) },
        ..CertSimpleChain::default()
    };
    a.put(simple_at, &simple);
    let sp = a.addr(simple_at);
    a.put(chains_at, &sp);
    let ctx = CertChainContext {
        cb_size: CertChainContext::SIZE as u32,
        error_status: status.0,
        info_status: status.1,
        c_chain: 1,
        rgp_chain: a.addr(chains_at),
        dw_create_flags: create_flags,
        ..CertChainContext::default()
    };
    a.put(ctx_at, &ctx);
    a.at
}

/// The size of a chain block of `items`.
pub fn chain_context_size(items: &[ChainItem<'_>]) -> usize {
    chain_context(items, (0, 0), 0, 0, None)
}

/// Write the chain block of `items` for the address `base` into `out`
/// (`chain_context_size` bytes).
pub fn write_chain_context(items: &[ChainItem<'_>], status: (u32, u32), create_flags: u32, base: u64, out: &mut [u8]) {
    chain_context(items, status, create_flags, base, Some(out));
}

// ----------------------------------------------- wintrust's state (D954)

nt_types::abi_struct! {
    #[layout(size = 240, plain)]
    /// `CRYPT_PROVIDER_DATA` (`wintrust.h`, with Windows 8's `pSigState`
    /// and `pSigSettings`); the offsets of mingw-w64's header up to
    /// `dwUIStateFlags`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptProviderData {
        pub cb_struct: u32 = 0,
        pub p_wintrust_data: u64 = 8,
        pub f_opened_file: u32 = 16,
        pub h_wnd_parent: u64 = 24,
        pub pg_action_id: u64 = 32,
        pub h_prov: u64 = 40,
        pub dw_error: u32 = 48,
        pub dw_reg_security_settings: u32 = 52,
        pub dw_reg_policy_settings: u32 = 56,
        pub ps_pfns: u64 = 64,
        pub cdw_trust_step_errors: u32 = 72,
        pub padw_trust_step_errors: u64 = 80,
        pub ch_stores: u32 = 88,
        pub pah_stores: u64 = 96,
        pub dw_encoding: u32 = 104,
        pub h_msg: u64 = 112,
        pub cs_signers: u32 = 120,
        pub pas_signers: u64 = 128,
        pub cs_prov_priv_data: u32 = 136,
        pub pas_prov_priv_data: u64 = 144,
        pub dw_subject_choice: u32 = 152,
        pub p_pd_sip: u64 = 160,
        pub psz_usage_oid: u64 = 168,
        pub f_recall_with_state: u32 = 176,
        pub sft_system_time_low: u32 = 180,
        pub sft_system_time_high: u32 = 184,
        pub psz_ctl_signer_usage_oid: u64 = 192,
        pub dw_prov_flags: u32 = 200,
        pub dw_final_error: u32 = 204,
        pub p_request_usage: u64 = 208,
        pub dw_trust_pub_settings: u32 = 216,
        pub dw_ui_state_flags: u32 = 220,
        pub p_sig_state: u64 = 224,
        pub p_sig_settings: u64 = 232,
    }
}

nt_types::abi_struct! {
    #[layout(size = 64, plain)]
    /// `CRYPT_PROVIDER_SGNR`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptProviderSgnr {
        pub cb_struct: u32 = 0,
        pub sft_verify_as_of_low: u32 = 4,
        pub sft_verify_as_of_high: u32 = 8,
        pub cs_cert_chain: u32 = 12,
        pub pas_cert_chain: u64 = 16,
        pub dw_signer_type: u32 = 24,
        pub ps_signer: u64 = 32,
        pub dw_error: u32 = 40,
        pub cs_counter_signers: u32 = 44,
        pub pas_counter_signers: u64 = 48,
        pub p_chain_context: u64 = 56,
    }
}

nt_types::abi_struct! {
    #[layout(size = 88, plain)]
    /// `CRYPT_PROVIDER_CERT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptProviderCert {
        pub cb_struct: u32 = 0,
        pub p_cert: u64 = 8,
        pub f_commercial: u32 = 16,
        pub f_trusted_root: u32 = 20,
        pub f_self_signed: u32 = 24,
        pub f_test_cert: u32 = 28,
        pub dw_revoked_reason: u32 = 32,
        pub dw_confidence: u32 = 36,
        pub dw_error: u32 = 40,
        pub p_trust_list_context: u64 = 48,
        pub f_trust_list_signer_cert: u32 = 56,
        pub p_ctl_context: u64 = 64,
        pub dw_ctl_error: u32 = 72,
        pub f_is_cyclic: u32 = 76,
        pub p_chain_element: u64 = 80,
    }
}

/// `TRUSTERROR_MAX_STEPS`: the length of `padwTrustStepErrors`.
pub const TRUSTERROR_MAX_STEPS: usize = 38;

/// `CERT_CONFIDENCE_*` (`wintrust.h`).
pub mod confidence {
    pub const SIG: u32 = 0x1000_0000;
    pub const TIME: u32 = 0x0100_0000;
    pub const TIMENEST: u32 = 0x0010_0000;
    pub const AUTHIDEXT: u32 = 0x0001_0000;
}

/// One certificate of a signer's chain in the provider block: its context
/// and the `CRYPT_PROVIDER_CERT` members minwine sets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProviderCert {
    pub ctx: u64,
    pub trusted_root: bool,
    pub self_signed: bool,
    pub confidence: u32,
    pub error: u32,
}

/// What a `CRYPT_PROVIDER_DATA` block says (D954).
#[derive(Clone, Copy, Debug)]
pub struct ProviderView<'v, 'a> {
    /// The caller's `WINTRUST_DATA`.
    pub wintrust_data: u64,
    pub action: [u8; 16],
    pub prov_flags: u32,
    pub final_error: u32,
    /// Now, as a `FILETIME`.
    pub system_time: u64,
    /// The message's store and message handles (0 without a signature).
    pub store: u64,
    pub msg: u64,
    /// The signer, its error and the chain's time (a `FILETIME`).
    pub signer: Option<(&'v SignerInfo<'a>, u32, u64)>,
    pub certs: &'v [ProviderCert],
    /// The signer's `CERT_CHAIN_CONTEXT` (`pChainContext`, D1000), 0 for none.
    pub chain_context: u64,
    /// The signer's timestamp: its signer, its time (a `FILETIME`) and
    /// its chain, the signer's one countersigner.
    pub stamp: Option<(&'v SignerInfo<'a>, u64, &'v [ProviderCert])>,
}

/// `SGNR_TYPE_TIMESTAMP` (`wintrust.h`): a countersigner that is a
/// timestamp.
pub const SGNR_TYPE_TIMESTAMP: u32 = 0x10;

/// Write a `CRYPT_PROVIDER_SGNR` at `at`, its certificate array and its
/// `CMSG_SIGNER_INFO` after it.
#[allow(clippy::too_many_arguments)]
fn provider_sgnr(
    a: &mut Arena<'_>,
    at: usize,
    s: &SignerInfo<'_>,
    certs: &[ProviderCert],
    error: u32,
    time: u64,
    ty: u32,
    chain_context: u64,
) -> CryptProviderSgnr {
    let list = a.reserve(CryptProviderCert::SIZE * certs.len());
    for (i, c) in certs.iter().enumerate() {
        let pc = CryptProviderCert {
            cb_struct: CryptProviderCert::SIZE as u32,
            p_cert: c.ctx,
            f_trusted_root: u32::from(c.trusted_root),
            f_self_signed: u32::from(c.self_signed),
            dw_confidence: c.confidence,
            dw_error: c.error,
            ..CryptProviderCert::default()
        };
        a.put(list + i * CryptProviderCert::SIZE, &pc);
    }
    let n = signer_info_size(s);
    let info = a.reserve(n);
    let info_addr = a.addr(info);
    signer_info(s, info_addr, a.out.as_deref_mut().map(|o| &mut o[info..info + n]));
    let g = CryptProviderSgnr {
        cb_struct: CryptProviderSgnr::SIZE as u32,
        sft_verify_as_of_low: time as u32,
        sft_verify_as_of_high: (time >> 32) as u32,
        cs_cert_chain: certs.len() as u32,
        pas_cert_chain: if certs.is_empty() { 0 } else { a.addr(list) },
        dw_signer_type: ty,
        ps_signer: info_addr,
        dw_error: error,
        p_chain_context: chain_context,
        ..CryptProviderSgnr::default()
    };
    a.put(at, &g);
    g
}

/// Write (or measure) the provider block at `base`: the
/// `CRYPT_PROVIDER_DATA`, the action GUID, the step errors, the store
/// array, the signer with its `CRYPT_PROVIDER_CERT` array and its
/// `CMSG_SIGNER_INFO` block.
fn provider_data(v: &ProviderView<'_, '_>, base: u64, out: Option<&mut [u8]>) -> usize {
    let mut a = Arena { out, base, at: 0 };
    let head = a.reserve(CryptProviderData::SIZE);
    let guid = a.reserve(16);
    if let Some(o) = a.out.as_deref_mut() {
        o[guid..guid + 16].copy_from_slice(&v.action);
    }
    let steps = a.reserve(4 * TRUSTERROR_MAX_STEPS);
    let stores = if v.store != 0 { a.reserve(8) } else { 0 };
    if v.store != 0 {
        a.put(stores, &v.store);
    }
    let mut signers = 0;
    if let Some((s, error, time)) = v.signer {
        let sgnr = a.reserve(CryptProviderSgnr::SIZE);
        let mut g = provider_sgnr(&mut a, sgnr, s, v.certs, error, time, 0, v.chain_context);
        if let Some((ts, ttime, tcerts)) = v.stamp {
            let counter = a.reserve(CryptProviderSgnr::SIZE);
            provider_sgnr(&mut a, counter, ts, tcerts, 0, ttime, SGNR_TYPE_TIMESTAMP, 0);
            g.cs_counter_signers = 1;
            g.pas_counter_signers = a.addr(counter);
            a.put(sgnr, &g);
        }
        signers = a.addr(sgnr);
    }
    let d = CryptProviderData {
        cb_struct: CryptProviderData::SIZE as u32,
        p_wintrust_data: v.wintrust_data,
        pg_action_id: a.addr(guid),
        cdw_trust_step_errors: TRUSTERROR_MAX_STEPS as u32,
        padw_trust_step_errors: a.addr(steps),
        ch_stores: u32::from(v.store != 0),
        pah_stores: if v.store != 0 { a.addr(stores) } else { 0 },
        dw_encoding: ENCODING,
        h_msg: v.msg,
        cs_signers: u32::from(signers != 0),
        pas_signers: signers,
        f_recall_with_state: 1,
        sft_system_time_low: v.system_time as u32,
        sft_system_time_high: (v.system_time >> 32) as u32,
        dw_prov_flags: v.prov_flags,
        dw_final_error: v.final_error,
        ..CryptProviderData::default()
    };
    a.put(head, &d);
    a.at
}

/// The size of the provider block of `v`.
pub fn provider_data_size(v: &ProviderView<'_, '_>) -> usize {
    provider_data(v, 0, None)
}

/// Write the provider block of `v` for the address `base` into `out`
/// (`provider_data_size` bytes, zeroed).
pub fn write_provider_data(v: &ProviderView<'_, '_>, base: u64, out: &mut [u8]) {
    provider_data(v, base, Some(out));
}
