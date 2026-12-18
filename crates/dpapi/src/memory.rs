//! `CryptProtectMemory` and `CryptUnprotectMemory` (D961): in place, on a
//! multiple of `CRYPTPROTECTMEMORY_BLOCK_SIZE` bytes, AES-256-CBC with a
//! zero IV under a key of the flag's scope. The process key is random per
//! process; the boot key is random per boot, shared by every process of
//! the prefix; the logon key is HMAC-SHA-512 under the boot key of the
//! user's SID, so a process of another user gets another key.

use crate::kdf::{self, AES256_KEY, BLOCK};
use crate::{ERROR_INVALID_PARAMETER, Error};

/// `CRYPTPROTECTMEMORY_BLOCK_SIZE`.
pub const BLOCK_SIZE: u32 = BLOCK as u32;
/// `CRYPTPROTECTMEMORY_SAME_PROCESS`, `_CROSS_PROCESS`, `_SAME_LOGON`.
pub const SAME_PROCESS: u32 = 0;
pub const CROSS_PROCESS: u32 = 1;
pub const SAME_LOGON: u32 = 2;

/// Whose key a call uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Process,
    Boot,
    Logon,
}

/// The checks of both calls: the size first, then the flags; each
/// failure `ERROR_INVALID_PARAMETER` (inferred, D961).
pub fn check(cb: u32, flags: u32) -> Result<Scope, u32> {
    if !cb.is_multiple_of(BLOCK_SIZE) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    match flags {
        SAME_PROCESS => Ok(Scope::Process),
        CROSS_PROCESS => Ok(Scope::Boot),
        SAME_LOGON => Ok(Scope::Logon),
        _ => Err(ERROR_INVALID_PARAMETER),
    }
}

/// The logon key for the user whose binary SID is `sid`.
pub fn logon_key(boot: &[u8; AES256_KEY], sid: &[u8]) -> [u8; AES256_KEY] {
    let h = kdf::hmac_sha512(boot, &[b"CryptProtectMemory SAME_LOGON", sid]);
    let mut k = [0u8; AES256_KEY];
    k.copy_from_slice(&h[..AES256_KEY]);
    k
}

/// Encrypt or decrypt `data` (a multiple of 16 bytes) in place.
pub fn crypt(key: &[u8; AES256_KEY], data: &mut [u8], encrypt: bool) -> Result<(), Error> {
    if !data.len().is_multiple_of(BLOCK) {
        return Err(Error::Malformed);
    }
    if encrypt {
        kdf::cbc_encrypt(key, &[0; BLOCK], data);
    } else {
        kdf::cbc_decrypt(key, &[0; BLOCK], data);
    }
    Ok(())
}
