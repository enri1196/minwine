//! Pseudo-handles and the classification of a handle value (D569 items 3
//! and 4, D574 items 6 and 7).
//!
//! 26100 honours the values 0x1 to 0x4A1 in steps of 0x10 (75 values, the
//! matrix's `pseudo` records that answer a name), and none from 0x4B1 to
//! 0x2001 (`pseudo-wide`, D589 item 7). Which algorithm, HMAC open and
//! chaining mode each value stands for comes from the runs' `pseudo`
//! records (the name, and an HMAC open's object length), the SDK's
//! `bcrypt.h` names cross-checking 0x1 to 0x441; llvm-mingw's header calls
//! 0x451 `BCRYPT_AES_KWP_ALG_HANDLE`, which 26100 answers as SHAKE128 (D588
//! item 3). The host tests check each against the record's name and object
//! length.

use crate::open::flags;
use crate::state::State;
use crate::tables;

/// minwine's own: `BCryptGenerateKeyPair` with this value makes the RSA key of
/// advapi32's `CryptGenKey`, from 384 bits (D1335). Every other function
/// refuses it, as Windows does any value it does not know.
pub const CAPI_RSA: u64 = 0x4D57_3841;

/// (value, algorithm, HMAC, chaining mode name or "").
pub const PSEUDO: [(u64, &str, bool, &str); 75] = [
    (0x001, "MD2", false, ""),
    (0x011, "MD4", false, ""),
    (0x021, "MD5", false, ""),
    (0x031, "SHA1", false, ""),
    (0x041, "SHA256", false, ""),
    (0x051, "SHA384", false, ""),
    (0x061, "SHA512", false, ""),
    (0x071, "RC4", false, ""),
    (0x081, "RNG", false, ""),
    (0x091, "MD5", true, ""),
    (0x0A1, "SHA1", true, ""),
    (0x0B1, "SHA256", true, ""),
    (0x0C1, "SHA384", true, ""),
    (0x0D1, "SHA512", true, ""),
    (0x0E1, "RSA", false, ""),
    (0x0F1, "ECDSA", false, ""),
    (0x101, "AES-CMAC", false, ""),
    (0x111, "AES-GMAC", false, ""),
    (0x121, "MD2", true, ""),
    (0x131, "MD4", true, ""),
    (0x141, "3DES", false, "ChainingModeCBC"),
    (0x151, "3DES", false, "ChainingModeECB"),
    (0x161, "3DES", false, "ChainingModeCFB"),
    (0x171, "3DES_112", false, "ChainingModeCBC"),
    (0x181, "3DES_112", false, "ChainingModeECB"),
    (0x191, "3DES_112", false, "ChainingModeCFB"),
    (0x1A1, "AES", false, "ChainingModeCBC"),
    (0x1B1, "AES", false, "ChainingModeECB"),
    (0x1C1, "AES", false, "ChainingModeCFB"),
    (0x1D1, "AES", false, "ChainingModeCCM"),
    (0x1E1, "AES", false, "ChainingModeGCM"),
    (0x1F1, "DES", false, "ChainingModeCBC"),
    (0x201, "DES", false, "ChainingModeECB"),
    (0x211, "DES", false, "ChainingModeCFB"),
    (0x221, "DESX", false, "ChainingModeCBC"),
    (0x231, "DESX", false, "ChainingModeECB"),
    (0x241, "DESX", false, "ChainingModeCFB"),
    (0x251, "RC2", false, "ChainingModeCBC"),
    (0x261, "RC2", false, "ChainingModeECB"),
    (0x271, "RC2", false, "ChainingModeCFB"),
    (0x281, "DH", false, ""),
    (0x291, "ECDH", false, ""),
    (0x2A1, "ECDH_P256", false, ""),
    (0x2B1, "ECDH_P384", false, ""),
    (0x2C1, "ECDH_P521", false, ""),
    (0x2D1, "DSA", false, ""),
    (0x2E1, "ECDSA_P256", false, ""),
    (0x2F1, "ECDSA_P384", false, ""),
    (0x301, "ECDSA_P521", false, ""),
    (0x311, "RSA_SIGN", false, ""),
    (0x321, "CAPI_KDF", false, ""),
    (0x331, "PBKDF2", false, ""),
    (0x341, "SP800_108_CTR_HMAC", false, ""),
    (0x351, "SP800_56A_CONCAT", false, ""),
    (0x361, "TLS1_1_KDF", false, ""),
    (0x371, "TLS1_2_KDF", false, ""),
    (0x381, "XTS-AES", false, ""),
    (0x391, "HKDF", false, ""),
    (0x3A1, "CHACHA20_POLY1305", false, ""),
    (0x3B1, "SHA3-256", false, ""),
    (0x3C1, "SHA3-384", false, ""),
    (0x3D1, "SHA3-512", false, ""),
    (0x3E1, "SHA3-256", true, ""),
    (0x3F1, "SHA3-384", true, ""),
    (0x401, "SHA3-512", true, ""),
    (0x411, "CSHAKE128", false, ""),
    (0x421, "CSHAKE256", false, ""),
    (0x431, "KMAC128", false, ""),
    (0x441, "KMAC256", false, ""),
    (0x451, "SHAKE128", false, ""),
    (0x461, "SHAKE256", false, ""),
    (0x471, "ML-DSA", false, ""),
    (0x481, "ML-KEM", false, ""),
    (0x491, "Composite-ML-DSA", false, ""),
    (0x4A1, "Composite-ML-KEM", false, ""),
];

/// What a handle value is, before any memory is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// NULL: `STATUS_INVALID_HANDLE`.
    Null,
    /// An honoured pseudo-handle and its fixed state.
    Pseudo(State),
    /// Another value with low nibble 1 (0x4B1 to 0x2001, 0x100000041, ...):
    /// `STATUS_INVALID_HANDLE`, nothing read.
    Unknown,
    /// Anything else is read as an object: a wrong tag is
    /// `STATUS_INVALID_HANDLE`, unmapped memory faults (small values such as
    /// 0x2 or 0x10 included).
    Pointer,
}

/// The state of pseudo-handle `v`, if 26100 honours it.
pub fn state(v: u64) -> Option<State> {
    let &(_, name, hmac, mode) = PSEUDO.iter().find(|p| p.0 == v)?;
    let alg = tables::alg_index(name)?;
    let mut s = State::open(alg, if hmac { flags::HMAC } else { 0 });
    if !mode.is_empty() {
        s.mode = crate::state::MODES.iter().position(|&m| m == mode)? as u32 + 1;
    }
    Some(s)
}

/// Classify handle value `v`.
pub fn classify(v: u64) -> Kind {
    if v == 0 {
        Kind::Null
    } else if v & 0xF == 1 {
        state(v).map_or(Kind::Unknown, Kind::Pseudo)
    } else {
        Kind::Pointer
    }
}

/// The status a handle of kind `k` gets before any memory is read, for
/// `BCryptCloseAlgorithmProvider` (`close-null`, `pseudo-* close=`): every
/// kind but a pointer is `STATUS_INVALID_HANDLE`, and a pseudo-handle keeps
/// working after it.
pub fn close_status(k: Kind) -> Option<u32> {
    match k {
        Kind::Pointer => None,
        _ => Some(crate::status::INVALID_HANDLE),
    }
}

/// The same for `BCryptSetProperty`: a pseudo-handle's state is shared and
/// cannot be set, `STATUS_ACCESS_DENIED` (`setprop pseudo-AES_CBC`).
pub fn set_status(k: Kind) -> Option<u32> {
    match k {
        Kind::Pseudo(_) => Some(crate::status::ACCESS_DENIED),
        Kind::Pointer => None,
        _ => Some(crate::status::INVALID_HANDLE),
    }
}

/// The state of an object whose first word is `tag` and whose other words
/// follow ([`crate::AlgorithmObject`]); `None` (`STATUS_INVALID_HANDLE`)
/// when it is not a live algorithm object (a zeroed or filled block, a
/// closed handle, a hash or key handle).
pub fn object_state(tag: u32, words: [u32; 5], curve: u64) -> Option<State> {
    if tag != crate::tag::ALGORITHM {
        return None;
    }
    State::from_words(words[0], words[1], words[2], words[3], words[4], curve)
}
