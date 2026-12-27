//! The ANSI forms of kernelbase's file security and audit functions (M11,
//! D1281): the names converted through the ANSI code page (1252, D48), and the
//! W form called.

use nt_types::abi::SecurityDescriptor;

use crate::error::fail;
use crate::handle::{Handle, HandleId};
use crate::imports as k;
use crate::ptr::{GenericMapping, GuestPtr, ObjectTypeEntry, PrivilegeSet, Sid};
use crate::store::Wide;

/// Call `f` with the UTF-16 forms of `names`; 0 with the last error set without
/// memory for them.
fn converted<const N: usize>(names: [GuestPtr<u8>; N], f: impl FnOnce([GuestPtr<u16>; N]) -> u32) -> u32 {
    let mut wide = [const { None::<Wide> }; N];
    for (w, name) in wide.iter_mut().zip(names) {
        match Wide::from_ansi(name) {
            Ok(name) => *w = Some(name),
            Err(e) => return fail(e),
        }
    }
    f(wide.each_ref().map(|w| w.as_ref().map_or(GuestPtr::null(), Wide::ptr)))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetFileSecurityA(
    name: GuestPtr<u8>,
    info: u32,
    sd: GuestPtr<SecurityDescriptor>,
    length: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    converted([name], |[name]| k::GetFileSecurityW(name, info, sd, length, needed))
}

#[unsafe(no_mangle)]
pub extern "system" fn SetFileSecurityA(name: GuestPtr<u8>, info: u32, sd: GuestPtr<SecurityDescriptor>) -> u32 {
    converted([name], |[name]| k::SetFileSecurityW(name, info, sd))
}

// ---------------------------------------------------------------------------
// Audits: kernelbase's `audit.rs` answers for all of them.

/// `Name(arguments) [strings] = NameW`: the arguments passed on, those among
/// them that are strings converted.
macro_rules! audits {
    ($($name:ident($($p:ident: $t:ty),* $(,)?) [$($s:ident),*] = $w:ident;)*) => {$(
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name($($p: $t),*) -> u32 {
            converted([$($s),*], |[$($s),*]| k::$w($($p),*))
        }
    )*};
}

audits! {
    AccessCheckAndAuditAlarmA(
        subsystem: GuestPtr<u8>, id: HandleId, type_name: GuestPtr<u8>, name: GuestPtr<u8>,
        sd: GuestPtr<SecurityDescriptor>, desired: u32, mapping: GuestPtr<GenericMapping>, creation: u32,
        granted: GuestPtr<u32>, status: GuestPtr<u32>, on_close: GuestPtr<u32>,
    ) [subsystem, type_name, name] = AccessCheckAndAuditAlarmW;
    AccessCheckByTypeAndAuditAlarmA(
        subsystem: GuestPtr<u8>, id: HandleId, type_name: GuestPtr<u8>, name: GuestPtr<u8>,
        sd: GuestPtr<SecurityDescriptor>, principal: GuestPtr<Sid>, desired: u32, audit: u32, flags: u32,
        types: GuestPtr<ObjectTypeEntry>, count: u32, mapping: GuestPtr<GenericMapping>, creation: u32,
        granted: GuestPtr<u32>, status: GuestPtr<u32>, on_close: GuestPtr<u32>,
    ) [subsystem, type_name, name] = AccessCheckByTypeAndAuditAlarmW;
    AccessCheckByTypeResultListAndAuditAlarmA(
        subsystem: GuestPtr<u8>, id: HandleId, type_name: GuestPtr<u8>, name: GuestPtr<u8>,
        sd: GuestPtr<SecurityDescriptor>, principal: GuestPtr<Sid>, desired: u32, audit: u32, flags: u32,
        types: GuestPtr<ObjectTypeEntry>, count: u32, mapping: GuestPtr<GenericMapping>, creation: u32,
        granted: GuestPtr<u32>, status: GuestPtr<u32>, on_close: GuestPtr<u32>,
    ) [subsystem, type_name, name] = AccessCheckByTypeResultListAndAuditAlarmW;
    AccessCheckByTypeResultListAndAuditAlarmByHandleA(
        subsystem: GuestPtr<u8>, id: HandleId, token: Handle, type_name: GuestPtr<u8>, name: GuestPtr<u8>,
        sd: GuestPtr<SecurityDescriptor>, principal: GuestPtr<Sid>, desired: u32, audit: u32, flags: u32,
        types: GuestPtr<ObjectTypeEntry>, count: u32, mapping: GuestPtr<GenericMapping>, creation: u32,
        granted: GuestPtr<u32>, status: GuestPtr<u32>, on_close: GuestPtr<u32>,
    ) [subsystem, type_name, name] = AccessCheckByTypeResultListAndAuditAlarmByHandleW;
    ObjectOpenAuditAlarmA(
        subsystem: GuestPtr<u8>, id: HandleId, type_name: GuestPtr<u8>, name: GuestPtr<u8>,
        sd: GuestPtr<SecurityDescriptor>, token: Handle, desired: u32, granted: u32,
        privileges: GuestPtr<PrivilegeSet>, creation: u32, allowed: u32, on_close: GuestPtr<u32>,
    ) [subsystem, type_name, name] = ObjectOpenAuditAlarmW;
    ObjectCloseAuditAlarmA(subsystem: GuestPtr<u8>, id: HandleId, on_close: u32) [subsystem] = ObjectCloseAuditAlarmW;
    ObjectDeleteAuditAlarmA(subsystem: GuestPtr<u8>, id: HandleId, on_close: u32) [subsystem] = ObjectDeleteAuditAlarmW;
    ObjectPrivilegeAuditAlarmA(
        subsystem: GuestPtr<u8>, id: HandleId, token: Handle, desired: u32, privileges: GuestPtr<PrivilegeSet>,
        allowed: u32,
    ) [subsystem] = ObjectPrivilegeAuditAlarmW;
}
