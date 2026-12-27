//! The token calls of D1300: `ntseapi.h`'s prototypes over the gate.

use nt_types::{Ptr, SPtr, Sysno};

use super::put;
use crate::stubs::call;

/// `status`, the answer of a call that stores a new token's handle at `new`: in
/// a 32-bit program one that fails stores 0 there (run 52106714478, D1417).
fn made(new: Ptr, status: u32) -> u32 {
    if cfg!(target_pointer_width = "32") && status != 0 {
        // A bad address is what the call has failed for.
        let _ = put(nt_types::wide(new), &0u32.to_le_bytes());
    }
    status
}

/// `NTSTATUS NtDuplicateToken(HANDLE ExistingTokenHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, BOOLEAN EffectiveOnly,
/// TOKEN_TYPE Type, PHANDLE NewTokenHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDuplicateToken(
    token: SPtr,
    access: u32,
    attributes: Ptr,
    effective_only: u8,
    kind: u32,
    new: Ptr,
) -> u32 {
    let args = [
        nt_types::wide_s(token),
        access.into(),
        nt_types::wide(attributes),
        effective_only.into(),
        kind.into(),
        nt_types::wide(new),
    ];
    made(new, call(Sysno::NtDuplicateToken, &args))
}

/// `NTSTATUS NtSetInformationToken(HANDLE TokenHandle,
/// TOKEN_INFORMATION_CLASS TokenInformationClass, PVOID TokenInformation,
/// ULONG TokenInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationToken(token: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    call(Sysno::NtSetInformationToken, &[nt_types::wide_s(token), class.into(), nt_types::wide(info), length.into()])
}

/// `NTSTATUS NtFilterToken(HANDLE ExistingTokenHandle, ULONG Flags,
/// PTOKEN_GROUPS SidsToDisable, PTOKEN_PRIVILEGES PrivilegesToDelete,
/// PTOKEN_GROUPS RestrictedSids, PHANDLE NewTokenHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFilterToken(
    token: SPtr,
    flags: u32,
    disable: Ptr,
    delete: Ptr,
    restrict: Ptr,
    new: Ptr,
) -> u32 {
    let args = [
        nt_types::wide_s(token),
        flags.into(),
        nt_types::wide(disable),
        nt_types::wide(delete),
        nt_types::wide(restrict),
        nt_types::wide(new),
    ];
    made(new, call(Sysno::NtFilterToken, &args))
}

/// `NTSTATUS NtAdjustGroupsToken(HANDLE TokenHandle, BOOLEAN ResetToDefault,
/// PTOKEN_GROUPS NewState, ULONG BufferLength, PTOKEN_GROUPS PreviousState,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAdjustGroupsToken(
    token: SPtr,
    reset: u8,
    new: Ptr,
    length: u32,
    previous: Ptr,
    need: Ptr,
) -> u32 {
    call(
        Sysno::NtAdjustGroupsToken,
        &[
            nt_types::wide_s(token),
            reset.into(),
            nt_types::wide(new),
            length.into(),
            nt_types::wide(previous),
            nt_types::wide(need),
        ],
    )
}

/// `NTSTATUS NtPrivilegeCheck(HANDLE ClientToken, PPRIVILEGE_SET
/// RequiredPrivileges, PBOOLEAN Result)`
#[unsafe(no_mangle)]
pub extern "system" fn NtPrivilegeCheck(token: SPtr, set: Ptr, result: Ptr) -> u32 {
    call(Sysno::NtPrivilegeCheck, &[nt_types::wide_s(token), nt_types::wide(set), nt_types::wide(result)])
}

/// `NTSTATUS NtAccessCheckByType(PSECURITY_DESCRIPTOR SecurityDescriptor,
/// PSID PrincipalSelfSid, HANDLE ClientToken, ACCESS_MASK DesiredAccess,
/// POBJECT_TYPE_LIST ObjectTypeList, ULONG ObjectTypeListLength,
/// PGENERIC_MAPPING GenericMapping, PPRIVILEGE_SET PrivilegeSet, PULONG
/// PrivilegeSetLength, PACCESS_MASK GrantedAccess, PNTSTATUS AccessStatus)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtAccessCheckByType(
    sd: Ptr,
    principal: Ptr,
    token: SPtr,
    desired: u32,
    types: Ptr,
    count: u32,
    mapping: Ptr,
    privileges: Ptr,
    privileges_length: Ptr,
    granted: Ptr,
    status: Ptr,
) -> u32 {
    call(
        Sysno::NtAccessCheckByType,
        &[
            nt_types::wide(sd),
            nt_types::wide(principal),
            nt_types::wide_s(token),
            desired.into(),
            nt_types::wide(types),
            count.into(),
            nt_types::wide(mapping),
            nt_types::wide(privileges),
            nt_types::wide(privileges_length),
            nt_types::wide(granted),
            nt_types::wide(status),
        ],
    )
}

/// `NtAccessCheckByType` with an answer for each type: `GrantedAccess` and
/// `AccessStatus` are arrays of `ObjectTypeListLength`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtAccessCheckByTypeResultList(
    sd: Ptr,
    principal: Ptr,
    token: SPtr,
    desired: u32,
    types: Ptr,
    count: u32,
    mapping: Ptr,
    privileges: Ptr,
    privileges_length: Ptr,
    granted: Ptr,
    status: Ptr,
) -> u32 {
    call(
        Sysno::NtAccessCheckByTypeResultList,
        &[
            nt_types::wide(sd),
            nt_types::wide(principal),
            nt_types::wide_s(token),
            desired.into(),
            nt_types::wide(types),
            count.into(),
            nt_types::wide(mapping),
            nt_types::wide(privileges),
            nt_types::wide(privileges_length),
            nt_types::wide(granted),
            nt_types::wide(status),
        ],
    )
}

/// `NTSTATUS NtCompareTokens(HANDLE FirstTokenHandle, HANDLE
/// SecondTokenHandle, PBOOLEAN Equal)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompareTokens(first: SPtr, second: SPtr, equal: Ptr) -> u32 {
    call(Sysno::NtCompareTokens, &[nt_types::wide_s(first), nt_types::wide_s(second), nt_types::wide(equal)])
}

/// `NTSTATUS NtImpersonateAnonymousToken(HANDLE ThreadHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtImpersonateAnonymousToken(thread: SPtr) -> u32 {
    call(Sysno::NtImpersonateAnonymousToken, &[nt_types::wide_s(thread)])
}
