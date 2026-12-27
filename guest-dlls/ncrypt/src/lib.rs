//! Our ncrypt.dll (M11, D910, D1420): `NCryptFreeObject` and
//! `NCryptGetProperty`, the two functions Clair Obscur's msquic.dll imports.
//!
//! An NCrypt handle comes from a key storage provider
//! (`NCryptOpenStorageProvider`, `NCryptOpenKey`, `NCryptCreatePersistedKey`)
//! or from `CryptAcquireCertificatePrivateKey`. minwine exports none of the
//! first, and no certificate has a key for the last (D904, D910), so no
//! handle exists: every value is one Learn's `NTE_INVALID_HANDLE` answers.
//! msquic calls both only on a key `CryptAcquireCertificatePrivateKey`
//! gave it.

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::GuestPtr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::handle_types! {
    /// An `NCRYPT_HANDLE`: a provider's, a key's or a secret's.
    HNcrypt;
}

/// The `SECURITY_STATUS` codes that these functions answer (`winerror.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SecurityStatus {
    /// `NTE_INVALID_HANDLE`.
    InvalidHandle = 0x8009_0026,
}

/// `SECURITY_STATUS NCryptFreeObject(NCRYPT_HANDLE hObject)` (Learn):
/// `NTE_INVALID_HANDLE`, as no handle is valid.
#[unsafe(no_mangle)]
pub extern "system" fn NCryptFreeObject(_object: HNcrypt) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}

/// `SECURITY_STATUS NCryptGetProperty(NCRYPT_HANDLE hObject, LPCWSTR
/// pszProperty, PBYTE pbOutput, DWORD cbOutput, DWORD *pcbResult, DWORD
/// dwFlags)` (Learn): `NTE_INVALID_HANDLE`, checked before the other
/// arguments (inferred); nothing is written.
#[unsafe(no_mangle)]
pub extern "system" fn NCryptGetProperty(
    _object: HNcrypt,
    _property: GuestPtr<u16>,
    _output: GuestPtr<u8>,
    _output_size: u32,
    _result: GuestPtr<u32>,
    _flags: u32,
) -> SecurityStatus {
    SecurityStatus::InvalidHandle
}
