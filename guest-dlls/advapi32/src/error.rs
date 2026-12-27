//! The errors of advapi32's functions (D1421): Windows' codes, and the
//! CryptoAPI's, which are `HRESULT`s that the last error holds.

use cng::capi;

pub use guest_common::win32::Win32;

use crate::imports as k;

pub const BAD_NETPATH: Win32 = Win32(53);
pub const NO_MORE_FILES: Win32 = Win32(18);
pub const FILENAME_EXCED_RANGE: Win32 = Win32(206);
pub const BADKEY: Win32 = Win32(1010);
pub const UNKNOWN_REVISION: Win32 = Win32(1305);
pub const NO_SUCH_PRIVILEGE: Win32 = Win32(1313);
pub const PRIVILEGE_NOT_HELD: Win32 = Win32(1314);
pub const NONE_MAPPED: Win32 = Win32(1332);
pub const INVALID_ACL: Win32 = Win32(1336);
pub const INVALID_SID: Win32 = Win32(1337);
pub const INVALID_SECURITY_DESCR: Win32 = Win32(1338);
pub const RPC_S_SERVER_UNAVAILABLE: Win32 = Win32(1722);
pub const RPC_X_NULL_REF_POINTER: Win32 = Win32(1780);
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
