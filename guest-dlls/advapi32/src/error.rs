//! The errors of advapi32's functions (D1421): Windows' codes, and the
//! CryptoAPI's, which are `HRESULT`s that the last error holds.

use cng::capi;

pub use guest_common::win32::Win32;

use crate::imports as k;

pub const BAD_NETPATH: Win32 = Win32(53);
pub const BADKEY: Win32 = Win32(1010);
pub const INVALID_TRANSACTION: Win32 = Win32(6700);

macro_rules! crypto {
    ($($name:ident),* $(,)?) => { $( pub const $name: Win32 = Win32(capi::$name); )* };
}

crypto! {
    NTE_BAD_ALGID, NTE_BAD_DATA, NTE_BAD_FLAGS, NTE_BAD_KEY, NTE_BAD_KEYSET, NTE_BAD_KEYSET_PARAM, NTE_BAD_KEY_STATE,
    NTE_BAD_LEN, NTE_BAD_PROV_TYPE, NTE_BAD_SIGNATURE, NTE_BAD_TYPE, NTE_BAD_UID, NTE_EXISTS, NTE_FAIL, NTE_NO_KEY,
    NTE_NO_MEMORY, NTE_PERM, NTE_PROV_TYPE_NOT_DEF,
}

/// Set the last error: the FALSE or NULL of a function that failed.
pub fn fail(e: Win32) -> u32 {
    k::SetLastError(e);
    0
}

/// The `BOOL` of a result, with the last error set.
pub fn done(r: Result<(), Win32>) -> u32 {
    match r {
        Ok(()) => 1,
        Err(e) => fail(e),
    }
}
