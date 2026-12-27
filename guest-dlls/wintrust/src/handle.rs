//! wintrust's handles, each as a type of its own (D1362), and the owners of
//! what it gets from kernelbase and crypt32: each gives it back when dropped.

pub use guest_common::handle::Handle;

use certs::layout::{CertChainContext, CryptProviderData};
use nt_types::abi::CertContext;

use crate::imports as k;
use crate::ptr::GuestPtr;

guest_common::handle_types! {
    /// `hWVTStateData`: what `WTD_STATEACTION_VERIFY` keeps, by the address of
    /// its `CRYPT_PROVIDER_DATA` (as Windows' is, inferred, D954).
    HWvtState;
    /// `HCERTSTORE`.
    HCertStore;
    /// `HCRYPTMSG`.
    HCryptMsg;
    /// `HCERTCHAINENGINE`: only the default one is used here.
    HCertChainEngine;
    /// `HCRYPTPROV_LEGACY`: no function here uses one.
    HCryptProv;
    /// `BCRYPT_ALG_HANDLE`: a pseudo-handle.
    HBcryptAlg;
    /// `BCRYPT_HASH_HANDLE`.
    HBcryptHash;
    /// `BCRYPT_KEY_HANDLE`.
    HBcryptKey;
}

impl HWvtState {
    pub fn data(self) -> GuestPtr<CryptProviderData> {
        GuestPtr::new(self.wide())
    }
}

/// `INVALID_HANDLE_VALUE`.
pub const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);

/// An open file or section.
pub struct Owned(pub Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

/// A store of crypt32's.
pub struct Store(pub HCertStore);

impl Drop for Store {
    fn drop(&mut self) {
        k::CertCloseStore(self.0, 0);
    }
}

/// A message of crypt32's.
pub struct Message(pub HCryptMsg);

impl Drop for Message {
    fn drop(&mut self) {
        k::CryptMsgClose(self.0);
    }
}

/// A counted reference to a certificate context.
pub struct Certificate(pub GuestPtr<CertContext>);

impl Drop for Certificate {
    fn drop(&mut self) {
        k::CertFreeCertificateContext(self.0);
    }
}

/// A counted reference to a chain context.
pub struct Chain(pub GuestPtr<CertChainContext>);

impl Drop for Chain {
    fn drop(&mut self) {
        k::CertFreeCertificateChain(self.0);
    }
}
