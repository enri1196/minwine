//! Object identifiers as their DER content octets (generated once from
//! their dotted forms; `tests` checks each against `const-oid`'s parse).

/// 1.2.840.113549.1.1.1
pub const RSA_ENCRYPTION: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
/// 1.2.840.113549.1.1.4
pub const MD5_WITH_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x04];
/// 1.2.840.113549.1.1.5
pub const SHA1_WITH_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x05];
/// 1.3.14.3.2.29 (`szOID_OIWSEC_sha1RSASign`): the same algorithm by the name
/// that Microsoft's certificates of before 2006 have (D1631).
pub const OIW_SHA1_WITH_RSA: &[u8] = &[0x2B, 0x0E, 0x03, 0x02, 0x1D];
/// 1.2.840.113549.1.1.11
pub const SHA256_WITH_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0B];
/// 1.2.840.113549.1.1.12
pub const SHA384_WITH_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0C];
/// 1.2.840.113549.1.1.13
pub const SHA512_WITH_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0D];
/// 1.2.840.10045.2.1
pub const EC_PUBLIC_KEY: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
/// 1.2.840.10045.3.1.7
pub const P256: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
/// 1.3.132.0.34
pub const P384: &[u8] = &[0x2B, 0x81, 0x04, 0x00, 0x22];
/// 1.3.132.0.35
pub const P521: &[u8] = &[0x2B, 0x81, 0x04, 0x00, 0x23];
/// 1.2.840.10045.4.1
pub const ECDSA_SHA1: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x01];
/// 1.2.840.10045.4.3.2
pub const ECDSA_SHA256: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02];
/// 1.2.840.10045.4.3.3
pub const ECDSA_SHA384: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x03];
/// 1.2.840.10045.4.3.4
pub const ECDSA_SHA512: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x04];
/// 1.2.840.113549.2.5
pub const MD5: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x02, 0x05];
/// 1.3.14.3.2.26
pub const SHA1: &[u8] = &[0x2B, 0x0E, 0x03, 0x02, 0x1A];
/// 2.16.840.1.101.3.4.2.1
pub const SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
/// 2.16.840.1.101.3.4.2.2
pub const SHA384: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02];
/// 2.16.840.1.101.3.4.2.3
pub const SHA512: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03];
/// 1.2.840.113549.1.7.2
pub const SIGNED_DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02];
/// 1.2.840.113549.1.9.3
pub const CONTENT_TYPE: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x03];
/// 1.2.840.113549.1.9.4
pub const MESSAGE_DIGEST: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x04];
/// 1.2.840.113549.1.9.5
pub const SIGNING_TIME: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x05];
/// 1.2.840.113549.1.9.6
pub const COUNTER_SIGNATURE: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x06];
/// 1.2.840.113549.1.9.16.1.4
pub const TST_INFO: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x10, 0x01, 0x04];
/// 1.3.6.1.4.1.311.3.3.1
pub const RFC3161_COUNTER_SIGN: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x03, 0x03, 0x01];
/// 1.3.6.1.4.1.311.2.1.4
pub const SPC_INDIRECT_DATA: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x04];
/// 1.3.6.1.4.1.311.2.1.15
pub const SPC_PE_IMAGE_DATA: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x0F];
/// 1.3.6.1.4.1.311.2.1.25: what a cabinet's signature names as its data.
pub const SPC_CAB_DATA: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x19];
/// 1.3.6.1.4.1.311.2.4.1 (`szOID_NESTED_SIGNATURE`, D1015): an
/// Authenticode signer's secondary signatures.
pub const NESTED_SIGNATURE: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x04, 0x01];
/// 1.3.6.1.5.5.7.3.3
pub const CODE_SIGNING: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x03];
/// 1.3.6.1.5.5.7.3.8
pub const TIME_STAMPING: &[u8] = &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x08];
/// 1.3.6.1.4.1.311.10.3.13
pub const LIFETIME_SIGNING: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x0A, 0x03, 0x0D];
/// 2.5.29.14
pub const SUBJECT_KEY_ID: &[u8] = &[0x55, 0x1D, 0x0E];
/// 2.5.29.17
pub const SUBJECT_ALT_NAME: &[u8] = &[0x55, 0x1D, 0x11];
/// 2.5.29.18
pub const ISSUER_ALT_NAME: &[u8] = &[0x55, 0x1D, 0x12];
/// 2.5.29.19
pub const BASIC_CONSTRAINTS: &[u8] = &[0x55, 0x1D, 0x13];
/// 2.5.29.35
pub const AUTHORITY_KEY_ID: &[u8] = &[0x55, 0x1D, 0x23];
/// 2.5.29.37
pub const EXT_KEY_USAGE: &[u8] = &[0x55, 0x1D, 0x25];
/// 2.5.29.7
pub const SUBJECT_ALT_NAME_OLD: &[u8] = &[0x55, 0x1D, 0x07];
/// 2.5.29.8
pub const ISSUER_ALT_NAME_OLD: &[u8] = &[0x55, 0x1D, 0x08];
/// 2.5.4.3
pub const CN: &[u8] = &[0x55, 0x04, 0x03];
/// 2.5.4.4
pub const SN: &[u8] = &[0x55, 0x04, 0x04];
/// 2.5.4.6
pub const C: &[u8] = &[0x55, 0x04, 0x06];
/// 2.5.4.7
pub const L: &[u8] = &[0x55, 0x04, 0x07];
/// 2.5.4.8
pub const S: &[u8] = &[0x55, 0x04, 0x08];
/// 2.5.4.9
pub const STREET: &[u8] = &[0x55, 0x04, 0x09];
/// 2.5.4.10
pub const O: &[u8] = &[0x55, 0x04, 0x0A];
/// 2.5.4.11
pub const OU: &[u8] = &[0x55, 0x04, 0x0B];
/// 2.5.4.12
pub const T: &[u8] = &[0x55, 0x04, 0x0C];
/// 2.5.4.42
pub const G: &[u8] = &[0x55, 0x04, 0x2A];
/// 2.5.4.43
pub const I: &[u8] = &[0x55, 0x04, 0x2B];
/// 1.2.840.113549.1.9.1
pub const E: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x01];
/// 0.9.2342.19200300.100.1.25
pub const DC: &[u8] = &[0x09, 0x92, 0x26, 0x89, 0x93, 0xF2, 0x2C, 0x64, 0x01, 0x19];
/// 1.3.6.1.4.1.311.20.2.3
pub const UPN: &[u8] = &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x14, 0x02, 0x03];

/// Every constant here with its dotted form, for the test.
#[cfg(test)]
pub const ALL: &[(&[u8], &str)] = &[
    (RSA_ENCRYPTION, "1.2.840.113549.1.1.1"),
    (MD5_WITH_RSA, "1.2.840.113549.1.1.4"),
    (SHA1_WITH_RSA, "1.2.840.113549.1.1.5"),
    (OIW_SHA1_WITH_RSA, "1.3.14.3.2.29"),
    (SHA256_WITH_RSA, "1.2.840.113549.1.1.11"),
    (SHA384_WITH_RSA, "1.2.840.113549.1.1.12"),
    (SHA512_WITH_RSA, "1.2.840.113549.1.1.13"),
    (EC_PUBLIC_KEY, "1.2.840.10045.2.1"),
    (P256, "1.2.840.10045.3.1.7"),
    (P384, "1.3.132.0.34"),
    (P521, "1.3.132.0.35"),
    (ECDSA_SHA1, "1.2.840.10045.4.1"),
    (ECDSA_SHA256, "1.2.840.10045.4.3.2"),
    (ECDSA_SHA384, "1.2.840.10045.4.3.3"),
    (ECDSA_SHA512, "1.2.840.10045.4.3.4"),
    (MD5, "1.2.840.113549.2.5"),
    (SHA1, "1.3.14.3.2.26"),
    (SHA256, "2.16.840.1.101.3.4.2.1"),
    (SHA384, "2.16.840.1.101.3.4.2.2"),
    (SHA512, "2.16.840.1.101.3.4.2.3"),
    (SIGNED_DATA, "1.2.840.113549.1.7.2"),
    (CONTENT_TYPE, "1.2.840.113549.1.9.3"),
    (MESSAGE_DIGEST, "1.2.840.113549.1.9.4"),
    (SIGNING_TIME, "1.2.840.113549.1.9.5"),
    (COUNTER_SIGNATURE, "1.2.840.113549.1.9.6"),
    (TST_INFO, "1.2.840.113549.1.9.16.1.4"),
    (RFC3161_COUNTER_SIGN, "1.3.6.1.4.1.311.3.3.1"),
    (SPC_INDIRECT_DATA, "1.3.6.1.4.1.311.2.1.4"),
    (SPC_PE_IMAGE_DATA, "1.3.6.1.4.1.311.2.1.15"),
    (SPC_CAB_DATA, "1.3.6.1.4.1.311.2.1.25"),
    (NESTED_SIGNATURE, "1.3.6.1.4.1.311.2.4.1"),
    (CODE_SIGNING, "1.3.6.1.5.5.7.3.3"),
    (TIME_STAMPING, "1.3.6.1.5.5.7.3.8"),
    (LIFETIME_SIGNING, "1.3.6.1.4.1.311.10.3.13"),
    (SUBJECT_KEY_ID, "2.5.29.14"),
    (SUBJECT_ALT_NAME, "2.5.29.17"),
    (ISSUER_ALT_NAME, "2.5.29.18"),
    (BASIC_CONSTRAINTS, "2.5.29.19"),
    (AUTHORITY_KEY_ID, "2.5.29.35"),
    (EXT_KEY_USAGE, "2.5.29.37"),
    (SUBJECT_ALT_NAME_OLD, "2.5.29.7"),
    (ISSUER_ALT_NAME_OLD, "2.5.29.8"),
    (CN, "2.5.4.3"),
    (SN, "2.5.4.4"),
    (C, "2.5.4.6"),
    (L, "2.5.4.7"),
    (S, "2.5.4.8"),
    (STREET, "2.5.4.9"),
    (O, "2.5.4.10"),
    (OU, "2.5.4.11"),
    (T, "2.5.4.12"),
    (G, "2.5.4.42"),
    (I, "2.5.4.43"),
    (E, "1.2.840.113549.1.9.1"),
    (DC, "0.9.2342.19200300.100.1.25"),
    (UPN, "1.3.6.1.4.1.311.20.2.3"),
];
