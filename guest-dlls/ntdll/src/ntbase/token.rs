//! The token calls of D1300: `ntseapi.h`'s prototypes over the gate.

use guest_common::handle::Handle;
use nt_types::abi::{ObjectAttributes, SecurityDescriptor};
use nt_types::{NtStatus, Sysno};

use super::{ObjectTypeList, TokenGroups, put};
use crate::ptr::GuestPtr;
use crate::secabi::{GenericMapping, PrivilegeSet, Sid, TokenPrivileges};
use crate::stubs::{Slot, call};

/// `status`, the answer of a call that stores a new token's handle at `new`: in
/// a 32-bit program one that fails stores 0 there (run 52106714478, D1417).
fn made(new: GuestPtr<Handle>, status: NtStatus) -> NtStatus {
    if cfg!(target_pointer_width = "32") && status != NtStatus::SUCCESS {
        // A bad address is what the call has failed for.
        let _ = put(new, Handle::NULL);
    }
    status
}

/// `NTSTATUS NtDuplicateToken(HANDLE ExistingTokenHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, BOOLEAN EffectiveOnly,
/// TOKEN_TYPE Type, PHANDLE NewTokenHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDuplicateToken(
    token: Handle,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    effective_only: u8,
    kind: u32,
    new: GuestPtr<Handle>,
) -> NtStatus {
    let args = [token.slot(), access.slot(), attributes.slot(), effective_only.slot(), kind.slot(), new.slot()];
    made(new, call(Sysno::NtDuplicateToken, &args))
}

/// `NTSTATUS NtSetInformationToken(HANDLE TokenHandle,
/// TOKEN_INFORMATION_CLASS TokenInformationClass, PVOID TokenInformation,
/// ULONG TokenInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationToken(token: Handle, class: u32, info: GuestPtr<u8>, length: u32) -> NtStatus {
    call(Sysno::NtSetInformationToken, &[token.slot(), class.slot(), info.slot(), length.slot()])
}

/// `NTSTATUS NtFilterToken(HANDLE ExistingTokenHandle, ULONG Flags,
/// PTOKEN_GROUPS SidsToDisable, PTOKEN_PRIVILEGES PrivilegesToDelete,
/// PTOKEN_GROUPS RestrictedSids, PHANDLE NewTokenHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFilterToken(
    token: Handle,
    flags: u32,
    disable: GuestPtr<TokenGroups>,
    delete: GuestPtr<TokenPrivileges>,
    restrict: GuestPtr<TokenGroups>,
    new: GuestPtr<Handle>,
) -> NtStatus {
    let args = [token.slot(), flags.slot(), disable.slot(), delete.slot(), restrict.slot(), new.slot()];
    made(new, call(Sysno::NtFilterToken, &args))
}

/// `NTSTATUS NtAdjustGroupsToken(HANDLE TokenHandle, BOOLEAN ResetToDefault,
/// PTOKEN_GROUPS NewState, ULONG BufferLength, PTOKEN_GROUPS PreviousState,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAdjustGroupsToken(
    token: Handle,
    reset: u8,
    new: GuestPtr<TokenGroups>,
    length: u32,
    previous: GuestPtr<TokenGroups>,
    need: GuestPtr<u32>,
) -> NtStatus {
    call(
        Sysno::NtAdjustGroupsToken,
        &[token.slot(), reset.slot(), new.slot(), length.slot(), previous.slot(), need.slot()],
    )
}

/// `NTSTATUS NtPrivilegeCheck(HANDLE ClientToken, PPRIVILEGE_SET
/// RequiredPrivileges, PBOOLEAN Result)`
#[unsafe(no_mangle)]
pub extern "system" fn NtPrivilegeCheck(token: Handle, set: GuestPtr<PrivilegeSet>, result: GuestPtr<u8>) -> NtStatus {
    call(Sysno::NtPrivilegeCheck, &[token.slot(), set.slot(), result.slot()])
}

/// `NTSTATUS NtAccessCheckByType(PSECURITY_DESCRIPTOR SecurityDescriptor,
/// PSID PrincipalSelfSid, HANDLE ClientToken, ACCESS_MASK DesiredAccess,
/// POBJECT_TYPE_LIST ObjectTypeList, ULONG ObjectTypeListLength,
/// PGENERIC_MAPPING GenericMapping, PPRIVILEGE_SET PrivilegeSet, PULONG
/// PrivilegeSetLength, PACCESS_MASK GrantedAccess, PNTSTATUS AccessStatus)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtAccessCheckByType(
    sd: GuestPtr<SecurityDescriptor>,
    principal: GuestPtr<Sid>,
    token: Handle,
    desired: u32,
    types: GuestPtr<ObjectTypeList>,
    count: u32,
    mapping: GuestPtr<GenericMapping>,
    privileges: GuestPtr<PrivilegeSet>,
    privileges_length: GuestPtr<u32>,
    granted: GuestPtr<u32>,
    status: GuestPtr<NtStatus>,
) -> NtStatus {
    call(
        Sysno::NtAccessCheckByType,
        &[
            sd.slot(),
            principal.slot(),
            token.slot(),
            desired.slot(),
            types.slot(),
            count.slot(),
            mapping.slot(),
            privileges.slot(),
            privileges_length.slot(),
            granted.slot(),
            status.slot(),
        ],
    )
}

/// `NtAccessCheckByType` with an answer for each type: `GrantedAccess` and
/// `AccessStatus` are arrays of `ObjectTypeListLength`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtAccessCheckByTypeResultList(
    sd: GuestPtr<SecurityDescriptor>,
    principal: GuestPtr<Sid>,
    token: Handle,
    desired: u32,
    types: GuestPtr<ObjectTypeList>,
    count: u32,
    mapping: GuestPtr<GenericMapping>,
    privileges: GuestPtr<PrivilegeSet>,
    privileges_length: GuestPtr<u32>,
    granted: GuestPtr<u32>,
    status: GuestPtr<NtStatus>,
) -> NtStatus {
    call(
        Sysno::NtAccessCheckByTypeResultList,
        &[
            sd.slot(),
            principal.slot(),
            token.slot(),
            desired.slot(),
            types.slot(),
            count.slot(),
            mapping.slot(),
            privileges.slot(),
            privileges_length.slot(),
            granted.slot(),
            status.slot(),
        ],
    )
}

/// `NTSTATUS NtCompareTokens(HANDLE FirstTokenHandle, HANDLE
/// SecondTokenHandle, PBOOLEAN Equal)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompareTokens(first: Handle, second: Handle, equal: GuestPtr<u8>) -> NtStatus {
    call(Sysno::NtCompareTokens, &[first.slot(), second.slot(), equal.slot()])
}

/// `NTSTATUS NtImpersonateAnonymousToken(HANDLE ThreadHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtImpersonateAnonymousToken(thread: Handle) -> NtStatus {
    call(Sysno::NtImpersonateAnonymousToken, &[thread.slot()])
}
