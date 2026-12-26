//! crypt32's handles, and the others it passes on, each as a type of its own
//! (D1340), and the owners of what it opens itself.

pub use guest_common::handle::Handle;

use crate::imports as k;

guest_common::handle_types! {
    /// `HCERTSTORE`: a certificate store, by the address of its [`Store`](crate::Store).
    HCertStore;
    /// `HCRYPTMSG`: a message, by the address of its [`Msg`](crate::Msg).
    HCryptMsg;
    /// `HCERTCHAINENGINE`: an engine of `CertCreateCertificateChainEngine`, or
    /// one of the default engines' small numbers.
    HCertChainEngine;
    /// `HCRYPTPROV` and `HCRYPTPROV_LEGACY`: no function here uses one.
    HCryptProv;
    /// `BCRYPT_ALG_HANDLE`: an open algorithm, or a pseudo-handle.
    HBcryptAlg;
    /// `BCRYPT_HASH_HANDLE`.
    HBcryptHash;
    /// `BCRYPT_KEY_HANDLE`.
    HBcryptKey;
}

/// `INVALID_HANDLE_VALUE`.
pub const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);
pub const HKEY_CURRENT_USER: Handle = Handle::from_wide(0xFFFF_FFFF_8000_0001);
pub const HKEY_LOCAL_MACHINE: Handle = Handle::from_wide(0xFFFF_FFFF_8000_0002);

/// An open file or token, closed when dropped.
pub struct Owned(pub Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

/// An open registry key, closed when dropped.
pub struct RegKey(pub Handle);

impl Drop for RegKey {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}
