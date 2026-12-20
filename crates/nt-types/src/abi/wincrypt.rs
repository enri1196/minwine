//! CryptoAPI's and WinTrust's structures (`wincrypt.h`, `wintrust.h`), as
//! crypt32.dll and wintrust.dll read and write them (D739). Pointers are
//! guest addresses (`u64`).

crate::abi_struct! {
    #[layout(size = 16, plain)]
    /// `CRYPT_DATA_BLOB`, `CRYPT_INTEGER_BLOB`, `CERT_NAME_BLOB`,
    /// `CRYPT_OBJID_BLOB` and `CRYPT_ATTR_BLOB` (all `CRYPTOAPI_BLOB`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptBlob {
        pub cb_data: u32 = 0,
        pub pb_data: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, plain)]
    /// `CRYPT_BIT_BLOB`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptBitBlob {
        pub cb_data: u32 = 0,
        pub pb_data: u64 = 8,
        pub c_unused_bits: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 24, plain)]
    /// `CRYPT_ALGORITHM_IDENTIFIER`: the OID as a NUL-terminated dotted
    /// string, its parameters as their DER encoding.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptAlgorithmIdentifier {
        pub psz_obj_id: u64 = 0,
        pub parameters: CryptBlob = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 48, plain)]
    /// `CERT_PUBLIC_KEY_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertPublicKeyInfo {
        pub algorithm: CryptAlgorithmIdentifier = 0,
        pub public_key: CryptBitBlob = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, plain)]
    /// `CERT_EXTENSION`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertExtension {
        pub psz_obj_id: u64 = 0,
        pub f_critical: i32 = 8,
        pub value: CryptBlob = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 208, plain)]
    /// `CERT_INFO`: a certificate decoded. The serial number is
    /// little-endian; the names are their DER encodings.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertInfo {
        pub dw_version: u32 = 0,
        pub serial_number: CryptBlob = 8,
        pub signature_algorithm: CryptAlgorithmIdentifier = 24,
        pub issuer: CryptBlob = 48,
        pub not_before: u64 = 64,
        pub not_after: u64 = 72,
        pub subject: CryptBlob = 80,
        pub subject_public_key_info: CertPublicKeyInfo = 96,
        pub issuer_unique_id: CryptBitBlob = 144,
        pub subject_unique_id: CryptBitBlob = 168,
        pub c_extension: u32 = 192,
        pub rg_extension: u64 = 200,
    }
}

crate::abi_struct! {
    #[layout(size = 40, plain)]
    /// `CERT_CONTEXT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertContext {
        pub dw_cert_encoding_type: u32 = 0,
        pub pb_cert_encoded: u64 = 8,
        pub cb_cert_encoded: u32 = 16,
        pub p_cert_info: u64 = 24,
        pub h_cert_store: u64 = 32,
    }
}

crate::abi_struct! {
    #[layout(size = 24, plain)]
    /// `CRYPT_ATTRIBUTE`: the OID and `c_value` `CRYPT_ATTR_BLOB`s, each a
    /// value's DER encoding.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptAttribute {
        pub psz_obj_id: u64 = 0,
        pub c_value: u32 = 8,
        pub rg_value: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 16, plain)]
    /// `CRYPT_ATTRIBUTES`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptAttributes {
        pub c_attr: u32 = 0,
        pub rg_attr: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 136, plain)]
    /// `CMSG_SIGNER_INFO` (`CryptMsgGetParam(CMSG_SIGNER_INFO_PARAM)`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CmsgSignerInfo {
        pub dw_version: u32 = 0,
        pub issuer: CryptBlob = 8,
        pub serial_number: CryptBlob = 24,
        pub hash_algorithm: CryptAlgorithmIdentifier = 40,
        pub hash_encryption_algorithm: CryptAlgorithmIdentifier = 64,
        pub encrypted_hash: CryptBlob = 88,
        pub auth_attrs: CryptAttributes = 104,
        pub unauth_attrs: CryptAttributes = 120,
    }
}

crate::abi_struct! {
    #[layout(size = 88, plain)]
    /// `WINTRUST_DATA` (`wintrust.h`), with `pSignatureSettings` (Windows 8
    /// and later). The union is one pointer (`pFile` for
    /// `WTD_CHOICE_FILE`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WintrustData {
        pub cb_struct: u32 = 0,
        pub p_policy_callback_data: u64 = 8,
        pub p_sip_client_data: u64 = 16,
        pub dw_ui_choice: u32 = 24,
        pub fdw_revocation_checks: u32 = 28,
        pub dw_union_choice: u32 = 32,
        pub p_choice: u64 = 40,
        pub dw_state_action: u32 = 48,
        pub h_wvt_state_data: u64 = 56,
        pub pwsz_url_reference: u64 = 64,
        pub dw_prov_flags: u32 = 72,
        pub dw_ui_context: u32 = 76,
        pub p_signature_settings: u64 = 80,
    }
}

crate::abi_struct! {
    #[layout(size = 32, plain)]
    /// `WINTRUST_SIGNATURE_SETTINGS` (`wintrust.h`, Windows 8 and later,
    /// D1015): which signature `WinVerifyTrust` checks, and what it reports
    /// back.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WintrustSignatureSettings {
        pub cb_struct: u32 = 0,
        pub dw_index: u32 = 4,
        pub dw_flags: u32 = 8,
        pub c_secondary_sigs: u32 = 12,
        pub dw_verified_sig_index: u32 = 16,
        pub p_crypto_policy: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 16, plain)]
    /// `CERT_STRONG_SIGN_PARA` (`wincrypt.h`, D1015): the union is one
    /// pointer (`pszOID` for `CERT_STRONG_SIGN_OID_INFO_CHOICE`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CertStrongSignPara {
        pub cb_size: u32 = 0,
        pub dw_info_choice: u32 = 4,
        pub p_choice: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 24, plain)]
    /// `CRYPT_DECODE_PARA` (`wincrypt.h`, D1015): `cbSize`, then the
    /// `PFN_CRYPT_ALLOC` and `PFN_CRYPT_FREE` callbacks.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptDecodePara {
        pub cb_size: u32 = 0,
        pub pfn_alloc: u64 = 8,
        pub pfn_free: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 32, plain)]
    /// `WINTRUST_FILE_INFO`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WintrustFileInfo {
        pub cb_struct: u32 = 0,
        pub pcwsz_file_path: u64 = 8,
        pub h_file: u64 = 16,
        pub pg_known_subject: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `WIN_CERTIFICATE`'s header (`wintrust.h`): an entry of a PE's
    /// attribute certificate table; `bCertificate` follows.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WinCertificate {
        pub dw_length: u32 = 0,
        pub w_revision: u16 = 4,
        pub w_certificate_type: u16 = 6,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `BCRYPT_RSAKEY_BLOB` (`bcrypt.h`): the public exponent and the
    /// modulus follow, big-endian (an `RSAPUBLICBLOB` has no primes).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BcryptRsaKeyBlob {
        pub magic: u32 = 0,
        pub bit_length: u32 = 4,
        pub cb_public_exp: u32 = 8,
        pub cb_modulus: u32 = 12,
        pub cb_prime1: u32 = 16,
        pub cb_prime2: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// `BCRYPT_ECCKEY_BLOB` (`bcrypt.h`): X and Y follow, `cb_key` bytes each.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BcryptEccKeyBlob {
        pub magic: u32 = 0,
        pub cb_key: u32 = 4,
    }
}
