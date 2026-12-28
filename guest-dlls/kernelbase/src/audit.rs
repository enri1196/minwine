//! The audit forms of the access checks and the messages of a server's own
//! objects (M11, D1281). Each needs `SeAuditPrivilege` enabled in the
//! process's primary token (Learn), which only services hold. No token here
//! holds it, so each fails with `ERROR_PRIVILEGE_NOT_HELD`, as it does for
//! an ordinary program on Windows. There is no security log to write to: a
//! process that held the privilege would get `ERROR_CALL_NOT_IMPLEMENTED`.
//!
//! Before that comes what run 51923981536 showed (D1401): a check with an
//! answer for each type needs types, and a close or delete whose opening asked
//! for no audit has nothing to do.

use nt_types::abi::SecurityDescriptor;
use nt_types::token::ObjectTypeList;

use crate::answer::*;
use crate::handle::Handle;
use crate::nt::{CURRENT_PROCESS, Param, Sid, imports as ntdll};
use crate::owned::Owned;
use crate::ptr::GuestPtr;
use crate::security::{GenericMapping, LuidAndAttributes, PrivilegeSet};
use crate::tokens::TOKEN_QUERY;

const SE_AUDIT_PRIVILEGE: u32 = 21;

/// Is `SeAuditPrivilege` enabled in the process's token?
fn may_audit() -> N<bool> {
    let mut token = Handle::NULL;
    success(ntdll::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, GuestPtr::of(&mut token)))?;
    let token = Owned::new(token);
    let mut set = PrivilegeSet {
        count: 1,
        control: 0,
        first: LuidAndAttributes { luid: [SE_AUDIT_PRIVILEGE, 0], attributes: 0 },
    };
    let mut held = 0u8;
    success(ntdll::NtPrivilegeCheck(token.handle(), GuestPtr::of(&mut set), GuestPtr::of(&mut held)))?;
    Ok(held != 0)
}

fn refuse() -> R<()> {
    let held = may_audit().map_err(of_status)?;
    Err(if held { Win32::CALL_NOT_IMPLEMENTED } else { PRIVILEGE_NOT_HELD })
}

/// The answer of a check that has one for each of its types.
fn list(types: GuestPtr<ObjectTypeList>, count: u32) -> R<()> {
    if types.is_null() || count == 0 { Err(Win32::INVALID_PARAMETER) } else { refuse() }
}

/// The answer of the end of an object, or of its handle.
fn end(on_close: u32) -> R<()> {
    if on_close == 0 { Ok(()) } else { refuse() }
}

type Str = GuestPtr<u16>;
type Descriptor = GuestPtr<SecurityDescriptor>;
type Mapping = GuestPtr<GenericMapping>;
type Types = GuestPtr<ObjectTypeList>;
type Out = GuestPtr<u32>;

macro_rules! audits {
    ($($name:ident($($a:ident: $t:ty),*) = $answer:expr;)*) => {$(
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name($($a: $t),*) -> u32 {
            let _ = ($($a,)*);
            boolean($answer)
        }
    )*};
}

audits! {
    // `id` is the program's own value for its object, which nothing reads.
    AccessCheckAndAuditAlarmW(subsystem: Str, id: Param, type_name: Str, name: Str, sd: Descriptor, desired: u32, mapping: Mapping, creation: u32, granted: Out, status: Out, on_close: Out) = refuse();
    AccessCheckByTypeAndAuditAlarmW(subsystem: Str, id: Param, type_name: Str, name: Str, sd: Descriptor, principal: GuestPtr<Sid>, desired: u32, audit: u32, flags: u32, types: Types, count: u32, mapping: Mapping, creation: u32, granted: Out, status: Out, on_close: Out) = refuse();
    AccessCheckByTypeResultListAndAuditAlarmW(subsystem: Str, id: Param, type_name: Str, name: Str, sd: Descriptor, principal: GuestPtr<Sid>, desired: u32, audit: u32, flags: u32, types: Types, count: u32, mapping: Mapping, creation: u32, granted: Out, status: Out, on_close: Out) = list(types, count);
    AccessCheckByTypeResultListAndAuditAlarmByHandleW(subsystem: Str, id: Param, token: Handle, type_name: Str, name: Str, sd: Descriptor, principal: GuestPtr<Sid>, desired: u32, audit: u32, flags: u32, types: Types, count: u32, mapping: Mapping, creation: u32, granted: Out, status: Out, on_close: Out) = list(types, count);
    ObjectOpenAuditAlarmW(subsystem: Str, id: Param, type_name: Str, name: Str, sd: Descriptor, token: Handle, desired: u32, granted: u32, privileges: GuestPtr<PrivilegeSet>, creation: u32, allowed: u32, on_close: Out) = refuse();
    ObjectCloseAuditAlarmW(subsystem: Str, id: Param, on_close: u32) = end(on_close);
    ObjectDeleteAuditAlarmW(subsystem: Str, id: Param, on_close: u32) = end(on_close);
    ObjectPrivilegeAuditAlarmW(subsystem: Str, id: Param, token: Handle, desired: u32, privileges: GuestPtr<PrivilegeSet>, allowed: u32) = refuse();
}
