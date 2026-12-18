//! DPAPI in Windows' layout (M11, D959 to D961), no_std and without
//! allocation so the guest crypt32.dll and the host tests share it.
//!
//! - [`blob`]: `CryptProtectData`'s output, the DPAPI blob (provider
//!   `{df9d8cd0-1501-11d1-8c7a-00c04fc297eb}`, AES-256 and SHA-512), its
//!   session key, its sign, and the checks of `CryptUnprotectData`.
//! - [`masterkey`]: the master key file under `Microsoft\Protect\<SID>\`:
//!   its header, the master key record wrapped under a pre-key, the
//!   pre-keys of a user (the password hash and the SID) and of the machine
//!   (`DPAPI_SYSTEM`), and the local backup record.
//! - [`preferred`]: the `Preferred` file, the GUID and its expiry.
//! - [`memory`]: `CryptProtectMemory`'s size and flag rules and its cipher.
//! - [`kdf`]: the primitives: DPAPI's PBKDF2 variant, HMAC, AES-256-CBC.
//! - [`text`]: GUIDs and SIDs as text.
//!
//! The layouts and derivations follow the public descriptions of the
//! format (D959 names them); nothing here was observed on a native run,
//! except through the known-answer test of a master key that hashcat's
//! `-m 15900` self-test cracks (D959).

#![no_std]

pub mod blob;
mod cursor;
pub mod kdf;
pub mod masterkey;
pub mod memory;
pub mod preferred;
pub mod text;

#[cfg(test)]
mod tests;

pub use text::Guid;

/// `CALG_AES_256`, the blob's and master key's cipher.
pub const CALG_AES_256: u32 = 0x6610;
/// `CALG_SHA_512`, the blob's and master key's hash.
pub const CALG_SHA_512: u32 = 0x800E;

/// `ERROR_INVALID_DATA`: a blob whose sign does not match (a changed
/// byte, a wrong or missing entropy). Wine's tests record it for the
/// entropy cases on Windows.
pub const ERROR_INVALID_DATA: u32 = 13;
/// `ERROR_INVALID_PARAMETER`: a NULL argument, or input that is not a
/// DPAPI blob at all (inferred, D960).
pub const ERROR_INVALID_PARAMETER: u32 = 87;
/// `NTE_BAD_KEY_STATE`: the blob's master key is not there or does not
/// unwrap (inferred, D960).
pub const NTE_BAD_KEY_STATE: u32 = 0x8009_000B;
/// `NTE_BAD_ALGID`: a blob or master key with another algorithm than the
/// ones minwine writes (limit dpapi-algorithms, D960).
pub const NTE_BAD_ALGID: u32 = 0x8009_0008;

/// Overwrite secret bytes with zeros (not optimized away).
pub fn wipe(b: &mut [u8]) {
    zeroize::Zeroize::zeroize(b);
}

/// Why a structure was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not the structure: short, a length past its end, a wrong version
    /// or provider.
    Malformed,
    /// A cipher or hash other than AES-256 and SHA-512.
    Algorithm,
    /// The sign, the HMAC or the padding does not check: a changed byte,
    /// a wrong entropy.
    Integrity,
    /// The master key does not unwrap under the pre-key.
    Key,
}

impl Error {
    /// The Win32 error `CryptUnprotectData` leaves for it (D960).
    pub fn win32(self) -> u32 {
        match self {
            Error::Malformed => ERROR_INVALID_PARAMETER,
            Error::Algorithm => NTE_BAD_ALGID,
            Error::Integrity => ERROR_INVALID_DATA,
            Error::Key => NTE_BAD_KEY_STATE,
        }
    }
}
