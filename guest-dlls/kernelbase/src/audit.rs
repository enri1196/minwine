//! The audit forms of the access checks and the messages of a server's own
//! objects (M11, D1175). Each needs `SeAuditPrivilege` enabled in the
//! process's primary token (Learn), which only services hold. No token here
//! holds it, so each fails with `ERROR_PRIVILEGE_NOT_HELD`, as it does for
//! an ordinary program on Windows. There is no security log to write to: a
//! process that held the privilege would get `ERROR_CALL_NOT_IMPLEMENTED`.

use guest_common::ptr;
use nt_types::{NtStatus, Ptr, SPtr};

use crate::base::{self, bool_of, fail};
use crate::imports;

const CALL_NOT_IMPLEMENTED: u32 = 120;
const PRIVILEGE_NOT_HELD: u32 = 1314;
/// `TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES`.
const TOKEN_ACCESS: u32 = 0x28;
const SE_AUDIT_PRIVILEGE: u32 = 21;
const SE_PRIVILEGE_ENABLED: u32 = 2;

/// Is `SeAuditPrivilege` enabled in the process's token? Asked without
/// changing it (`rtl::privilege::is_enabled`).
fn may_audit() -> Result<bool, NtStatus> {
    let (mut token, mut old, mut need) = (0u64, 0u32, 0u32);
    let s = imports::NtOpenProcessToken(base::CURRENT_PROCESS, TOKEN_ACCESS, ptr::addr_of(&mut token));
    if !NtStatus(s).is_success() {
        return Err(NtStatus(s));
    }
    // TOKEN_PRIVILEGES of one, and room for the count of the previous ones.
    let mut new = [1, SE_AUDIT_PRIVILEGE, 0, SE_PRIVILEGE_ENABLED];
    let s = imports::NtAdjustPrivilegesToken(
        token,
        0,
        ptr::addr_of(&mut new),
        size_of::<u32>() as u32,
        ptr::addr_of(&mut old),
        ptr::addr_of(&mut need),
    );
    base::close(token);
    rtl::privilege::is_enabled(NtStatus(s))
}

fn refuse() -> u32 {
    match may_audit() {
        Ok(false) => fail(PRIVILEGE_NOT_HELD),
        Ok(true) => fail(CALL_NOT_IMPLEMENTED),
        Err(s) => bool_of(s.to_raw()),
    }
}

macro_rules! audits {
    ($($name:ident($($a:ident: $t:ty),*);)*) => {$(
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name($($a: $t),*) -> u32 {
            let _ = ($($a,)*);
            refuse()
        }
    )*};
}

audits! {
    AccessCheckAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, desired: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr);
    AccessCheckByTypeAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr);
    AccessCheckByTypeResultListAndAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr);
    AccessCheckByTypeResultListAndAuditAlarmByHandleW(subsystem: Ptr, id: Ptr, token: SPtr, type_name: Ptr, name: Ptr, sd: Ptr, principal: Ptr, desired: u32, audit: u32, flags: u32, types: Ptr, count: u32, mapping: Ptr, creation: u32, granted: Ptr, status: Ptr, on_close: Ptr);
    ObjectOpenAuditAlarmW(subsystem: Ptr, id: Ptr, type_name: Ptr, name: Ptr, sd: Ptr, token: SPtr, desired: u32, granted: u32, privileges: Ptr, creation: u32, allowed: u32, on_close: Ptr);
    ObjectCloseAuditAlarmW(subsystem: Ptr, id: Ptr, on_close: u32);
    ObjectDeleteAuditAlarmW(subsystem: Ptr, id: Ptr, on_close: u32);
    ObjectPrivilegeAuditAlarmW(subsystem: Ptr, id: Ptr, token: SPtr, desired: u32, privileges: Ptr, allowed: u32);
}
