//! CryptoAPI's and WinTrust's structures (`wincrypt.h`, `wintrust.h`), as
//! crypt32.dll and wintrust.dll read and write them (D739). Pointers are
//! guest addresses (`u64`).

use super::FileTime;
use crate::Ptr;

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, plain)]
    /// `CRYPT_DATA_BLOB`, `CRYPT_INTEGER_BLOB`, `CERT_NAME_BLOB`,
    /// `CRYPT_OBJID_BLOB` and `CRYPT_ATTR_BLOB` (all `CRYPTOAPI_BLOB`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptBlob {
        pub cb_data: u32 = 0 | 0x0,
        pub pb_data: Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xc, plain)]
    /// `CRYPT_BIT_BLOB`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptBitBlob {
        pub cb_data: u32 = 0 | 0x0,
        pub pb_data: Ptr = 8 | 0x4,
        pub c_unused_bits: u32 = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xc, plain)]
    /// `CRYPT_ALGORITHM_IDENTIFIER`: the OID as a NUL-terminated dotted
    /// string, its parameters as their DER encoding.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptAlgorithmIdentifier {
        pub psz_obj_id: Ptr = 0 | 0x0,
        pub parameters: CryptBlob = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x18, plain)]
    /// `CERT_PUBLIC_KEY_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertPublicKeyInfo {
        pub algorithm: CryptAlgorithmIdentifier = 0 | 0x0,
        pub public_key: CryptBitBlob = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, plain)]
    /// `CERT_EXTENSION`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertExtension {
        pub psz_obj_id: Ptr = 0 | 0x0,
        pub f_critical: i32 = 8 | 0x4,
        pub value: CryptBlob = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 208, x86 = 0x70, plain)]
    /// `CERT_INFO`: a certificate decoded. The serial number is
    /// little-endian; the names are their DER encodings.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertInfo {
        pub dw_version: u32 = 0 | 0x0,
        pub serial_number: CryptBlob = 8 | 0x4,
        pub signature_algorithm: CryptAlgorithmIdentifier = 24 | 0xc,
        pub issuer: CryptBlob = 48 | 0x18,
        pub not_before: FileTime = 64 | 0x20,
        pub not_after: FileTime = 72 | 0x28,
        pub subject: CryptBlob = 80 | 0x30,
        pub subject_public_key_info: CertPublicKeyInfo = 96 | 0x38,
        pub issuer_unique_id: CryptBitBlob = 144 | 0x50,
        pub subject_unique_id: CryptBitBlob = 168 | 0x5c,
        pub c_extension: u32 = 192 | 0x68,
        pub rg_extension: Ptr = 200 | 0x6c,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 0x14, plain)]
    /// `CERT_CONTEXT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertContext {
        pub dw_cert_encoding_type: u32 = 0 | 0x0,
        pub pb_cert_encoded: Ptr = 8 | 0x4,
        pub cb_cert_encoded: u32 = 16 | 0x8,
        pub p_cert_info: Ptr = 24 | 0xc,
        pub h_cert_store: Ptr = 32 | 0x10,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xc, plain)]
    /// `CRYPT_ATTRIBUTE`: the OID and `c_value` `CRYPT_ATTR_BLOB`s, each a
    /// value's DER encoding.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptAttribute {
        pub psz_obj_id: Ptr = 0 | 0x0,
        pub c_value: u32 = 8 | 0x4,
        pub rg_value: Ptr = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, plain)]
    /// `CRYPT_ATTRIBUTES`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptAttributes {
        pub c_attr: u32 = 0 | 0x0,
        pub rg_attr: Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 136, x86 = 0x44, plain)]
    /// `CMSG_SIGNER_INFO` (`CryptMsgGetParam(CMSG_SIGNER_INFO_PARAM)`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CmsgSignerInfo {
        pub dw_version: u32 = 0 | 0x0,
        pub issuer: CryptBlob = 8 | 0x4,
        pub serial_number: CryptBlob = 24 | 0xc,
        pub hash_algorithm: CryptAlgorithmIdentifier = 40 | 0x14,
        pub hash_encryption_algorithm: CryptAlgorithmIdentifier = 64 | 0x20,
        pub encrypted_hash: CryptBlob = 88 | 0x2c,
        pub auth_attrs: CryptAttributes = 104 | 0x34,
        pub unauth_attrs: CryptAttributes = 120 | 0x3c,
    }
}

crate::abi_struct! {
    #[layout(size = 88, x86 = 0x34, plain)]
    /// `WINTRUST_DATA` (`wintrust.h`), with `pSignatureSettings` (Windows 8
    /// and later). The union is one pointer (`pFile` for
    /// `WTD_CHOICE_FILE`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WintrustData {
        pub cb_struct: u32 = 0 | 0x0,
        pub p_policy_callback_data: Ptr = 8 | 0x4,
        pub p_sip_client_data: Ptr = 16 | 0x8,
        pub dw_ui_choice: u32 = 24 | 0xc,
        pub fdw_revocation_checks: u32 = 28 | 0x10,
        pub dw_union_choice: u32 = 32 | 0x14,
        pub p_choice: Ptr = 40 | 0x18,
        pub dw_state_action: u32 = 48 | 0x1c,
        pub h_wvt_state_data: Ptr = 56 | 0x20,
        pub pwsz_url_reference: Ptr = 64 | 0x24,
        pub dw_prov_flags: u32 = 72 | 0x28,
        pub dw_ui_context: u32 = 76 | 0x2c,
        pub p_signature_settings: Ptr = 80 | 0x30,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x18, plain)]
    /// `WINTRUST_SIGNATURE_SETTINGS` (`wintrust.h`, Windows 8 and later,
    /// D1015): which signature `WinVerifyTrust` checks, and what it reports
    /// back.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WintrustSignatureSettings {
        pub cb_struct: u32 = 0 | 0x0,
        pub dw_index: u32 = 4 | 0x4,
        pub dw_flags: u32 = 8 | 0x8,
        pub c_secondary_sigs: u32 = 12 | 0xc,
        pub dw_verified_sig_index: u32 = 16 | 0x10,
        pub p_crypto_policy: Ptr = 24 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0xc, plain)]
    /// `CERT_STRONG_SIGN_PARA` (`wincrypt.h`, D1015): the union is one
    /// pointer (`pszOID` for `CERT_STRONG_SIGN_OID_INFO_CHOICE`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertStrongSignPara {
        pub cb_size: u32 = 0 | 0x0,
        pub dw_info_choice: u32 = 4 | 0x4,
        pub p_choice: Ptr = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0xc, plain)]
    /// `CRYPT_DECODE_PARA` (`wincrypt.h`, D1015): `cbSize`, then the
    /// `PFN_CRYPT_ALLOC` and `PFN_CRYPT_FREE` callbacks.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptDecodePara {
        pub cb_size: u32 = 0 | 0x0,
        pub pfn_alloc: Ptr = 8 | 0x4,
        pub pfn_free: Ptr = 16 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 0x10, plain)]
    /// `WINTRUST_FILE_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WintrustFileInfo {
        pub cb_struct: u32 = 0 | 0x0,
        pub pcwsz_file_path: Ptr = 8 | 0x4,
        pub h_file: Ptr = 16 | 0x8,
        pub pg_known_subject: Ptr = 24 | 0xc,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `WIN_CERTIFICATE`'s header (`wintrust.h`): an entry of a PE's
    /// attribute certificate table; `bCertificate` follows.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WinCertificate {
        pub dw_length: u32 = 0 | 0x0,
        pub w_revision: u16 = 4 | 0x4,
        pub w_certificate_type: u16 = 6 | 0x6,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 0x18, no_padding, plain)]
    /// `BCRYPT_RSAKEY_BLOB` (`bcrypt.h`): the public exponent and the
    /// modulus follow, big-endian (an `RSAPUBLICBLOB` has no primes).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BcryptRsaKeyBlob {
        pub magic: u32 = 0 | 0x0,
        pub bit_length: u32 = 4 | 0x4,
        pub cb_public_exp: u32 = 8 | 0x8,
        pub cb_modulus: u32 = 12 | 0xc,
        pub cb_prime1: u32 = 16 | 0x10,
        pub cb_prime2: u32 = 20 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `BCRYPT_ECCKEY_BLOB` (`bcrypt.h`): X and Y follow, `cb_key` bytes each.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BcryptEccKeyBlob {
        pub magic: u32 = 0 | 0x0,
        pub cb_key: u32 = 4 | 0x4,
    }
}
