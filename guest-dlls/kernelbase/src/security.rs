//! Read-only process tokens (D432): `OpenProcessToken`,
//! `GetTokenInformation` for `TokenIntegrityLevel`, and the two SID readers
//! Notepad++'s sender check uses. advapi32 forwards them here, as Windows'
//! does through the API sets.

use guest_common::ptr;
use nt_types::NtStatus;

use crate::base::{bool_of, fail};
use crate::imports;

/// `ERROR_CALL_NOT_IMPLEMENTED`: a token class minwine does not answer.
const CALL_NOT_IMPLEMENTED: u32 = 120;

/// OpenProcessToken (D432): through `NtOpenProcessToken`; only query rights
/// are granted.
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcessToken(process: u64, access: u32, token: u64) -> u32 {
    bool_of(imports::NtOpenProcessToken(process, access, token))
}

/// GetTokenInformation (D432): `TokenIntegrityLevel` only; a buffer too
/// small is ERROR_INSUFFICIENT_BUFFER with the size in `ReturnLength`, any
/// other class ERROR_CALL_NOT_IMPLEMENTED.
#[unsafe(no_mangle)]
pub extern "system" fn GetTokenInformation(token: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    let s = imports::NtQueryInformationToken(token, class, info, length, ret);
    if s == NtStatus::NOT_IMPLEMENTED.to_raw() {
        return fail(CALL_NOT_IMPLEMENTED);
    }
    bool_of(s)
}

/// GetSidSubAuthority: the address of the SID's sub-authority `n`, not
/// checked against its count (as on Windows); the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthority(sid: u64, n: u32) -> u64 {
    ptr::set_last_error(0);
    sid + 8 + 4 * u64::from(n)
}

/// GetSidSubAuthorityCount: the address of the SID's sub-authority count;
/// the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthorityCount(sid: u64) -> u64 {
    ptr::set_last_error(0);
    sid + 1
}
