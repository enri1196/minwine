//! The audit forms of the access checks and the messages of a server's own
//! objects (M11, D1281). Each needs `SeAuditPrivilege` enabled in the
//! process's primary token (Learn), which only services hold. No token here
//! holds it, so each fails with `ERROR_PRIVILEGE_NOT_HELD`, as it does for
//! an ordinary program on Windows. There is no security log to write to: a
//! process that held the privilege would get `ERROR_CALL_NOT_IMPLEMENTED`.
//!
//! Before that comes what run 51923981536 showed (D1331): a check with an
//! answer for each type needs types, and a close or delete whose opening asked
//! for no audit has nothing to do.

use guest_common::ptr;
use nt_types::{NtStatus, Ptr, SPtr};

use crate::base::{self, bool_of, fail};
use crate::imports;

const CALL_NOT_IMPLEMENTED: u32 = 120;
const INVALID_PARAMETER: u32 = 87;
const PRIVILEGE_NOT_HELD: u32 = 1314;
const TOKEN_QUERY: u32 = 8;
const SE_AUDIT_PRIVILEGE: u32 = 21;

/// Is `SeAuditPrivilege` enabled in the process's token?
fn may_audit() -> Result<bool, NtStatus> {
    let mut token = 0u64;
    let s = imports::NtOpenProcessToken(base::CURRENT_PROCESS, TOKEN_QUERY, ptr::addr_of(&mut token));
    if !NtStatus(s).is_success() {
        return Err(NtStatus(s));
    }
    // PRIVILEGE_SET of one: the count, the control, then the LUID and its
    // attributes.
    let (mut set, mut held) = ([1, 0, SE_AUDIT_PRIVILEGE, 0, 0], 0u8);
    let s = imports::NtPrivilegeCheck(token, ptr::addr_of(&mut set), ptr::addr_of(&mut held));
    base::close(token);
    if NtStatus(s).is_success() { Ok(held != 0) } else { Err(NtStatus(s)) }
}

fn refuse() -> u32 {
    match may_audit() {
        Ok(false) => fail(PRIVILEGE_NOT_HELD),
        Ok(true) => fail(CALL_NOT_IMPLEMENTED),
        Err(s) => bool_of(s.to_raw()),
    }
}

/// The answer of a check that has one for each of its types.
fn list(types: Ptr, count: u32) -> u32 {
    if types == 0 || count == 0 { fail(INVALID_PARAMETER) } else { refuse() }
}

/// The answer of the end of an object, or of its handle.
fn end(on_close: u32) -> u32 {
    if on_close == 0 { base::TRUE } else { refuse() }
}

macro_rules! audits {
    ($($name:ident($($a:ident: $t:ty),*) = $answer:expr;)*) => {$(
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name($($a: $t),*) -> u32 {
            let _ = ($($a,)*);
            $answer
        }
    )*};
}

audits! {
    AccessCheckAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, desired: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) = refuse();
    AccessCheckByTypeAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) = refuse();
    AccessCheckByTypeResultListAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) = list(types, count);
    AccessCheckByTypeResultListAndAuditAlarmByHandleW(subsystem: Ptr, id: Ptr, token: SPtr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr) = list(types, count);
    ObjectOpenAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, token: SPtr, desired: u32, granted: u32, privileges: Ptr, creation: u32, allowed: u32, on_close: Ptr) = refuse();
    ObjectCloseAuditAlarmW(subsystem: Ptr, id: Ptr, on_close: u32) = end(on_close);
    ObjectDeleteAuditAlarmW(subsystem: Ptr, id: Ptr, on_close: u32) = end(on_close);
    ObjectPrivilegeAuditAlarmW(subsystem: Ptr, id: Ptr, token: SPtr, desired: u32, privileges: Ptr, allowed: u32) = refuse();
}
