//! bcrypt.dll's handles, each kind as a type of its own (D1341), and the
//! owner of the kernel handles it opens itself.
//!
//! A handle the program gives may be one of Windows' pseudo-handles (an
//! algorithm only), one of this DLL's objects ([`crate::object`]), the
//! router's stand-in for a third-party provider's object
//! ([`crate::router`]), or any other value: its type says what the export
//! asks for, not that it is one.

pub use guest_common::handle::{HModule, Handle};
pub use guest_common::handles::Key as HandleValue;

use crate::imports as im;

guest_common::handle_types! {
    /// `BCRYPT_HANDLE`: any of the four below, for the property functions.
    HBcryptObject;
    /// `BCRYPT_ALG_HANDLE`: an algorithm provider.
    HBcryptAlg;
    /// `BCRYPT_HASH_HANDLE`.
    HBcryptHash;
    /// `BCRYPT_KEY_HANDLE`.
    HBcryptKey;
    /// `BCRYPT_SECRET_HANDLE`: an agreement's shared secret.
    HBcryptSecret;
    /// A handle that a third-party provider gave the router, which only that
    /// provider can use.
    HProvider;
}

/// An open kernel handle, closed when dropped.
pub struct Owned(pub Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        im::NtClose(self.0);
    }
}

/// The `VOID *pPaddingInfo` of a cipher or signature call: which structure
/// it is depends on the key and the flags, so whoever knows casts it.
pub enum Padding {}
