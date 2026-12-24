//! Our ncrypt.dll (M11, D910): `NCryptFreeObject` and `NCryptGetProperty`,
//! the two functions Clair Obscur's msquic.dll imports.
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

use nt_types::Ptr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// `NTE_INVALID_HANDLE`.
const NTE_INVALID_HANDLE: u32 = 0x8009_0026;

/// `SECURITY_STATUS NCryptFreeObject(NCRYPT_HANDLE hObject)` (Learn):
/// `NTE_INVALID_HANDLE`, as no handle is valid.
#[unsafe(no_mangle)]
pub extern "system" fn NCryptFreeObject(_object: Ptr) -> u32 {
    NTE_INVALID_HANDLE
}

/// `SECURITY_STATUS NCryptGetProperty(NCRYPT_HANDLE hObject, LPCWSTR
/// pszProperty, PBYTE pbOutput, DWORD cbOutput, DWORD *pcbResult, DWORD
/// dwFlags)` (Learn): `NTE_INVALID_HANDLE`, checked before the other
/// arguments (inferred); nothing is written.
#[unsafe(no_mangle)]
pub extern "system" fn NCryptGetProperty(
    _object: Ptr,
    _property: Ptr,
    _output: Ptr,
    _cb_output: u32,
    _result: Ptr,
    _flags: u32,
) -> u32 {
    NTE_INVALID_HANDLE
}
