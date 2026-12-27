//! The policy's information.

use nt_types::NtStatus;
use rtl::lsa as rules;

use super::{INTERNAL_DB_CORRUPTION, done, give, not_null};
use crate::account;
use crate::handle::LsaHandle;
use crate::ptr::GuestPtr;
use crate::store::Pack;

/// `POLICY_INFORMATION_CLASS`.
mod class {
    pub const AUDIT_EVENTS: u32 = 2;
    pub const PRIMARY_DOMAIN: u32 = 3;
    pub const PD_ACCOUNT: u32 = 4;
    pub const ACCOUNT_DOMAIN: u32 = 5;
    pub const SERVER_ROLE: u32 = 6;
    pub const REPLICA_SOURCE: u32 = 7;
    pub const DNS_DOMAIN: u32 = 12;
    pub const DNS_DOMAIN_INT: u32 = 13;
    pub const LOCAL_ACCOUNT_DOMAIN: u32 = 14;
    pub const LAST: u32 = 16;
}

/// The computer is in no domain: the workgroup every installation starts in.
const WORKGROUP: &str = "WORKGROUP";
/// `PolicyServerRolePrimary`, the role of a computer in no domain.
const PRIMARY: u32 = 3;

fn query_information(h: LsaHandle, what: u32, out: GuestPtr<GuestPtr<u8>>) -> Result<(), NtStatus> {
    /// The audit categories of `POLICY_AUDIT_EVENT_TYPE`.
    const CATEGORIES: usize = 9;
    h.policy(if what == class::AUDIT_EVENTS { rules::VIEW_AUDIT_INFORMATION } else { rules::VIEW_LOCAL_INFORMATION })?;
    not_null(out)?;
    let mut p = Pack::new(false);
    match what {
        // No auditing: `POLICY_AUDIT_EVENT_UNCHANGED` for each category.
        class::AUDIT_EVENTS => p.u8(0).data(&[0; 4 * CATEGORIES], 4).u32(CATEGORIES as u32),
        class::PRIMARY_DOMAIN => p.counted_text(WORKGROUP).null(),
        class::PD_ACCOUNT => p.counted_text(""),
        class::ACCOUNT_DOMAIN | class::LOCAL_ACCOUNT_DOMAIN => {
            let s = account::machine_domain().ok_or(INTERNAL_DB_CORRUPTION)?;
            let a = account::account_of_sid(&s).ok_or(INTERNAL_DB_CORRUPTION)?;
            p.counted(a.name.as_slice()).data(&s.0[..s.1], 4)
        }
        class::SERVER_ROLE => p.u32(PRIMARY),
        class::REPLICA_SOURCE => p.counted_text("").counted_text(""),
        class::DNS_DOMAIN | class::DNS_DOMAIN_INT => {
            p.counted_text(WORKGROUP).counted_text("").counted_text("").raw(&[0; 16]).null()
        }
        1..=class::LAST => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    give(&p, out)
}

/// `NTSTATUS LsaQueryInformationPolicy(LSA_HANDLE PolicyHandle,
/// POLICY_INFORMATION_CLASS InformationClass, PVOID *Buffer)` (Learn). The
/// classes Learn calls obsolete, and the modification times, are
/// `STATUS_NOT_IMPLEMENTED` (`limit lsa-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaQueryInformationPolicy(h: LsaHandle, class: u32, out: GuestPtr<GuestPtr<u8>>) -> NtStatus {
    done(query_information(h, class, out))
}

/// `NTSTATUS LsaSetInformationPolicy(LSA_HANDLE PolicyHandle,
/// POLICY_INFORMATION_CLASS InformationClass, PVOID Buffer)` (Learn): the
/// server role of a computer that is primary does not change, which Learn
/// says succeeds; nothing else can be set (`limit lsa-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaSetInformationPolicy(h: LsaHandle, what: u32, buffer: GuestPtr<u8>) -> NtStatus {
    done((|| {
        let access = match what {
            class::AUDIT_EVENTS => rules::SET_AUDIT_REQUIREMENTS,
            class::SERVER_ROLE => rules::SERVER_ADMIN,
            1..=class::LAST => rules::TRUST_ADMIN,
            _ => return h.policy(0).and(Err(NtStatus::INVALID_PARAMETER)),
        };
        h.policy(access)?;
        not_null(buffer)?;
        if what == class::SERVER_ROLE {
            // `PolicyServerRoleBackup` is 2.
            return if matches!(buffer.cast::<u32>().read(), 2 | PRIMARY) {
                Ok(())
            } else {
                Err(NtStatus::INVALID_PARAMETER)
            };
        }
        guest_common::log::log(&[b"LsaSetInformationPolicy: the policy cannot be changed"]);
        Err(NtStatus::NOT_IMPLEMENTED)
    })())
}

/// `PolicyDomainEfsInformation`, `PolicyDomainKerberosTicketInformation`.
fn domain_class<T>(h: LsaHandle, class: u32, buffer: GuestPtr<T>, access: u32) -> Result<(), NtStatus> {
    h.policy(access)?;
    not_null(buffer)?;
    if matches!(class, 2 | 3) { Ok(()) } else { Err(NtStatus::INVALID_PARAMETER) }
}

/// `NTSTATUS LsaQueryDomainInformationPolicy(LSA_HANDLE PolicyHandle,
/// POLICY_DOMAIN_INFORMATION_CLASS InformationClass, PVOID *Buffer)`: a
/// computer in no domain has neither policy:
/// `STATUS_OBJECT_NAME_NOT_FOUND` (native run 52150693778, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn LsaQueryDomainInformationPolicy(
    h: LsaHandle,
    class: u32,
    out: GuestPtr<GuestPtr<u8>>,
) -> NtStatus {
    done(domain_class(h, class, out, rules::VIEW_LOCAL_INFORMATION).and(Err(NtStatus::OBJECT_NAME_NOT_FOUND)))
}

/// `NTSTATUS LsaSetDomainInformationPolicy(LSA_HANDLE PolicyHandle,
/// POLICY_DOMAIN_INFORMATION_CLASS InformationClass, PVOID Buffer)`: there
/// is no domain to set it for (`limit lsa-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaSetDomainInformationPolicy(h: LsaHandle, class: u32, buffer: GuestPtr<u8>) -> NtStatus {
    done(domain_class(h, class, buffer, rules::SERVER_ADMIN).and(Err(NtStatus::NOT_IMPLEMENTED)))
}

/// `NTSTATUS LsaClearAuditLog(LSA_HANDLE PolicyHandle)` (`ntlsa.h`): the
/// LSA keeps no log (`limit lsa-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaClearAuditLog(h: LsaHandle) -> NtStatus {
    done(h.policy(rules::AUDIT_LOG_ADMIN).and(Err(NtStatus::NOT_IMPLEMENTED)))
}
