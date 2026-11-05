//! The path-root query of `api-ms-win-core-path-l1-1-0` (D179). The rule
//! itself is `crt::pathroot`; this file only reads the guest's string and
//! writes the result.

use guest_common::ptr::{self, read_u16, write_u64};

/// `HRESULT` values this function returns.
const S_OK: u32 = 0;
const E_INVALIDARG: u32 = 0x8007_0057;

/// `HRESULT PathCchSkipRoot(PCWSTR pszPath, PCWSTR *ppszRootEnd)`. On success
/// `*ppszRootEnd` points past the root. A NULL argument is `E_INVALIDARG`;
/// the documentation names no code for it (D179).
#[unsafe(no_mangle)]
pub extern "system" fn PathCchSkipRoot(path: u64, end: u64) -> u32 {
    if path == 0 || end == 0 {
        return E_INVALIDARG;
    }
    let n = ptr::wcslen(path);
    let len = crt::pathroot::root_len_by(n, |i| read_u16(path + 2 * i as u64));
    write_u64(end, path + 2 * len as u64);
    S_OK
}
