//! Our sfc.dll (M11, D1632): Windows Resource Protection. minwine protects no
//! file and no registry key: a program may replace any file of the prefix, and
//! nothing puts the old one back. (minwine's own DLLs are not files of the
//! prefix, and are loaded whatever is written there: D859, D1215.)

#![no_std]
#![allow(non_snake_case)]

use guest_common::handle::{HKey, Handle};
use guest_common::ptr::{GuestPtr, set_last_error};

guest_common::dll_entry!();

const FALSE: u32 = 0;

/// `BOOL SfcIsFileProtected(HANDLE RpcHandle, LPCWSTR ProtFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn SfcIsFileProtected(_rpc: Handle, _name: GuestPtr<u16>) -> u32 {
    FALSE
}

/// `BOOL SfcIsKeyProtected(HKEY KeyHandle, LPCWSTR SubKeyName, REGSAM KeySam)`
#[unsafe(no_mangle)]
pub extern "system" fn SfcIsKeyProtected(_key: HKey, _subkey: GuestPtr<u16>, _view: u32) -> u32 {
    FALSE
}

/// `BOOL SfcGetNextProtectedFile(HANDLE RpcHandle, PPROTECTED_FILE_DATA
/// ProtFileData)`: the list has no files.
#[unsafe(no_mangle)]
pub extern "system" fn SfcGetNextProtectedFile(_rpc: Handle, data: GuestPtr<u8>) -> u32 {
    const ERROR_NO_MORE_FILES: u32 = 18;
    const ERROR_INVALID_PARAMETER: u32 = 87;
    set_last_error(if data.is_null() { ERROR_INVALID_PARAMETER } else { ERROR_NO_MORE_FILES });
    FALSE
}
