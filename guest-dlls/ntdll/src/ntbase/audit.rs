//! What a user's token may not do (D1301): the audit calls, which report to
//! the security log for a holder of `SeAuditPrivilege` alone, the making of
//! tokens and the claims of one. A program here has a user's privileges
//! (D798), elevated or not, so the calls answer as Windows does for a caller
//! without the privilege. The privilege is asked for before the arguments are
//! read (inferred). The access checks of a thread's own client ask first that
//! the thread impersonates one (run 52106714478, D1417).

use nt_types::{Handle, NtStatus, Ptr, SPtr, wide, wide_s};

use super::{code, put};
use crate::ptr::addr_of;
use crate::stubs;

const PRIVILEGE_NOT_HELD: u32 = NtStatus::PRIVILEGE_NOT_HELD.0;
/// `TokenType`, which any token open for `TOKEN_QUERY` answers.
const TOKEN_TYPE: u32 = 8;
/// `TOKEN_SECURITY_ATTRIBUTES_INFORMATION_VERSION_V1`.
const ATTRIBUTES_V1: u8 = 1;
/// `TOKEN_SECURITY_ATTRIBUTES_INFORMATION`: `Version`, `Reserved`,
/// `AttributeCount`, and the address of the attributes.
const ATTRIBUTES_SIZE: usize = 8 + size_of::<Ptr>();
/// More names than a `UNICODE_STRING` array can have.
const MAX_NAMES: u32 = 0x0FFF_FFFF;

/// The answer of an access check of the client the calling thread impersonates.
fn of_client() -> u32 {
    /// `TOKEN_QUERY`.
    const QUERY: u32 = 8;
    let mut h = 0u64;
    let me = Handle::CURRENT_THREAD.0;
    match crate::stubs::call(nt_types::Sysno::NtOpenThreadToken, &[me, QUERY.into(), 1, addr_of(&mut h)]) {
        s if s == NtStatus::NO_TOKEN.0 => NtStatus::NO_IMPERSONATION_TOKEN.0,
        0 => {
            crate::stubs::call(nt_types::Sysno::NtClose, &[h]);
            PRIVILEGE_NOT_HELD
        }
        // One of the level SecurityAnonymous, which cannot be opened.
        _ => PRIVILEGE_NOT_HELD,
    }
}

/// The attributes of `token` with one of `count` names, or all of them for 0.
/// It has none here (`limit token-claims`): a name asked for is not found
/// (`STATUS_NOT_FOUND`, inferred).
fn attributes(token: u64, names: u64, count: u32, info: u64, length: u32, ret: u64) -> Result<(), NtStatus> {
    if count > MAX_NAMES || (count != 0 && names == 0) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // The handle: a token's, with TOKEN_QUERY.
    let (mut kind, mut need) = (0u32, 0u32);
    let kind = nt_types::narrow(addr_of(&mut kind));
    match stubs::NtQueryInformationToken(
        nt_types::narrow(token),
        TOKEN_TYPE,
        kind,
        4,
        nt_types::narrow(addr_of(&mut need)),
    ) {
        0 => {}
        s => return Err(NtStatus(s)),
    }
    if count != 0 {
        return Err(NtStatus::NOT_FOUND);
    }
    // Run 52106714478 (D1417): in a 32-bit program this is a buffer too small.
    if cfg!(target_pointer_width = "64") && info != 0 && length == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    put(ret, &(ATTRIBUTES_SIZE as u32).to_le_bytes())?;
    if (length as usize) < ATTRIBUTES_SIZE {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let mut none = [0u8; ATTRIBUTES_SIZE];
    none[0] = ATTRIBUTES_V1;
    put(info, &none)
}

super::calls! {
    /// `NTSTATUS NtAccessCheckAndAuditAlarm(PCUNICODE_STRING SubsystemName,
    /// PVOID HandleId, PCUNICODE_STRING ObjectTypeName, PCUNICODE_STRING
    /// ObjectName, PSECURITY_DESCRIPTOR SecurityDescriptor, ACCESS_MASK
    /// DesiredAccess, PGENERIC_MAPPING GenericMapping, BOOLEAN ObjectCreation,
    /// PACCESS_MASK GrantedAccess, PNTSTATUS AccessStatus, PBOOLEAN
    /// GenerateOnClose)`
    fn NtAccessCheckAndAuditAlarm raw_NtAccessCheckAndAuditAlarm(
        _subsystem: Ptr, _id: Ptr, _kind: Ptr, _name: Ptr, _sd: Ptr, _access: u32, _mapping: Ptr, _creation: u8,
        _granted: Ptr, _status: Ptr, _on_close: Ptr
    ) {
        of_client()
    }
    /// `NtAccessCheckAndAuditAlarm` with, after the descriptor, a `PSID
    /// PrincipalSelfSid`, and after the access an `AUDIT_EVENT_TYPE
    /// AuditType`, `ULONG Flags`, `POBJECT_TYPE_LIST ObjectTypeList` and
    /// `ULONG ObjectTypeListLength`.
    fn NtAccessCheckByTypeAndAuditAlarm raw_NtAccessCheckByTypeAndAuditAlarm(
        _subsystem: Ptr, _id: Ptr, _kind: Ptr, _name: Ptr, _sd: Ptr, _self_sid: Ptr, _access: u32, _audit: u32,
        _flags: u32, _types: Ptr, _count: u32, _mapping: Ptr, _creation: u8, _granted: Ptr, _status: Ptr,
        _on_close: Ptr
    ) {
        of_client()
    }
    /// `NtAccessCheckByTypeAndAuditAlarm` with an answer for each type.
    fn NtAccessCheckByTypeResultListAndAuditAlarm raw_NtAccessCheckByTypeResultListAndAuditAlarm(
        _subsystem: Ptr, _id: Ptr, _kind: Ptr, _name: Ptr, _sd: Ptr, _self_sid: Ptr, _access: u32, _audit: u32,
        _flags: u32, _types: Ptr, _count: u32, _mapping: Ptr, _creation: u8, _granted: Ptr, _status: Ptr,
        _on_close: Ptr
    ) {
        of_client()
    }
    /// The same with a `HANDLE ClientToken` as the third argument.
    fn NtAccessCheckByTypeResultListAndAuditAlarmByHandle raw_NtAccessCheckByTypeResultListAndAuditAlarmByHandle(
        _subsystem: Ptr, _id: Ptr, _token: SPtr, _kind: Ptr, _name: Ptr, _sd: Ptr, _self_sid: Ptr, _access: u32,
        _audit: u32, _flags: u32, _types: Ptr, _count: u32, _mapping: Ptr, _creation: u8, _granted: Ptr,
        _status: Ptr, _on_close: Ptr
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NTSTATUS NtOpenObjectAuditAlarm(PCUNICODE_STRING SubsystemName, PVOID
    /// HandleId, PCUNICODE_STRING ObjectTypeName, PCUNICODE_STRING ObjectName,
    /// PSECURITY_DESCRIPTOR SecurityDescriptor, HANDLE ClientToken,
    /// ACCESS_MASK DesiredAccess, ACCESS_MASK GrantedAccess, PPRIVILEGE_SET
    /// Privileges, BOOLEAN ObjectCreation, BOOLEAN AccessGranted, PBOOLEAN
    /// GenerateOnClose)`
    fn NtOpenObjectAuditAlarm raw_NtOpenObjectAuditAlarm(
        _subsystem: Ptr, _id: Ptr, _kind: Ptr, _name: Ptr, _sd: Ptr, _token: SPtr, _access: u32, _granted: u32,
        _privileges: Ptr, _creation: u8, _allowed: u8, _on_close: Ptr
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NTSTATUS NtCloseObjectAuditAlarm(PCUNICODE_STRING SubsystemName, PVOID
    /// HandleId, BOOLEAN GenerateOnClose)`: there is nothing to report unless
    /// the object's opening said so in `GenerateOnClose`.
    fn NtCloseObjectAuditAlarm raw_NtCloseObjectAuditAlarm(_subsystem: Ptr, _id: Ptr, on_close: u8) {
        if on_close == 0 { NtStatus::SUCCESS.0 } else { PRIVILEGE_NOT_HELD }
    }
    /// `NTSTATUS NtDeleteObjectAuditAlarm(PCUNICODE_STRING SubsystemName,
    /// PVOID HandleId, BOOLEAN GenerateOnClose)`, as the close.
    fn NtDeleteObjectAuditAlarm raw_NtDeleteObjectAuditAlarm(_subsystem: Ptr, _id: Ptr, on_close: u8) {
        if on_close == 0 { NtStatus::SUCCESS.0 } else { PRIVILEGE_NOT_HELD }
    }
    /// `NTSTATUS NtPrivilegeObjectAuditAlarm(PCUNICODE_STRING SubsystemName,
    /// PVOID HandleId, HANDLE ClientToken, ACCESS_MASK DesiredAccess,
    /// PPRIVILEGE_SET Privileges, BOOLEAN AccessGranted)`
    fn NtPrivilegeObjectAuditAlarm raw_NtPrivilegeObjectAuditAlarm(
        _subsystem: Ptr, _id: Ptr, _token: SPtr, _access: u32, _privileges: Ptr, _allowed: u8
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NTSTATUS NtPrivilegedServiceAuditAlarm(PCUNICODE_STRING SubsystemName,
    /// PCUNICODE_STRING ServiceName, HANDLE ClientToken, PPRIVILEGE_SET
    /// Privileges, BOOLEAN AccessGranted)`
    fn NtPrivilegedServiceAuditAlarm raw_NtPrivilegedServiceAuditAlarm(
        _subsystem: Ptr, _service: Ptr, _token: SPtr, _privileges: Ptr, _allowed: u8
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NTSTATUS NtCreateToken(PHANDLE TokenHandle, ACCESS_MASK DesiredAccess,
    /// POBJECT_ATTRIBUTES ObjectAttributes, TOKEN_TYPE Type, PLUID
    /// AuthenticationId, PLARGE_INTEGER ExpirationTime, PTOKEN_USER User,
    /// PTOKEN_GROUPS Groups, PTOKEN_PRIVILEGES Privileges, PTOKEN_OWNER Owner,
    /// PTOKEN_PRIMARY_GROUP PrimaryGroup, PTOKEN_DEFAULT_DACL DefaultDacl,
    /// PTOKEN_SOURCE Source)`: for a holder of `SeCreateTokenPrivilege`.
    fn NtCreateToken raw_NtCreateToken(
        _new: Ptr, _access: u32, _attributes: Ptr, _kind: u32, _authentication: Ptr, _expiration: Ptr, _user: Ptr,
        _groups: Ptr, _privileges: Ptr, _owner: Ptr, _group: Ptr, _dacl: Ptr, _source: Ptr
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NtCreateToken` with, after the privileges, the
    /// `PTOKEN_SECURITY_ATTRIBUTES_INFORMATION` of the user and of the device,
    /// `PTOKEN_GROUPS DeviceGroups` and `PTOKEN_MANDATORY_POLICY
    /// MandatoryPolicy`.
    fn NtCreateTokenEx raw_NtCreateTokenEx(
        _new: Ptr, _access: u32, _attributes: Ptr, _kind: u32, _authentication: Ptr, _expiration: Ptr, _user: Ptr,
        _groups: Ptr, _privileges: Ptr, _user_claims: Ptr, _device_claims: Ptr, _device_groups: Ptr, _policy: Ptr,
        _owner: Ptr, _group: Ptr, _dacl: Ptr, _source: Ptr
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NTSTATUS NtFilterTokenEx(HANDLE ExistingTokenHandle, ULONG Flags,
    /// PTOKEN_GROUPS SidsToDisable, PTOKEN_PRIVILEGES PrivilegesToDelete,
    /// PTOKEN_GROUPS RestrictedSids, ULONG DisableUserClaimsCount,
    /// PCUNICODE_STRING UserClaimsToDisable, ULONG DisableDeviceClaimsCount,
    /// PCUNICODE_STRING DeviceClaimsToDisable, PTOKEN_GROUPS
    /// DeviceGroupsToDisable, PTOKEN_SECURITY_ATTRIBUTES_INFORMATION
    /// RestrictedUserAttributes, PTOKEN_SECURITY_ATTRIBUTES_INFORMATION
    /// RestrictedDeviceAttributes, PTOKEN_GROUPS RestrictedDeviceGroups,
    /// PHANDLE NewTokenHandle)`: Windows' own answer is
    /// `STATUS_NOT_IMPLEMENTED` (phnt's remark on it).
    fn NtFilterTokenEx raw_NtFilterTokenEx(
        _token: SPtr, _flags: u32, _disable: Ptr, _delete: Ptr, _restrict: Ptr, _user_count: u32, _user_claims: Ptr,
        _device_count: u32, _device_claims: Ptr, _device_groups: Ptr, _user_attributes: Ptr,
        _device_attributes: Ptr, _restricted_groups: Ptr, _new: Ptr
    ) {
        NtStatus::NOT_IMPLEMENTED.0
    }
    /// `NTSTATUS NtQuerySecurityAttributesToken(HANDLE TokenHandle,
    /// PCUNICODE_STRING Attributes, ULONG NumberOfAttributes, PVOID Buffer,
    /// ULONG Length, PULONG ReturnLength)`
    fn NtQuerySecurityAttributesToken raw_NtQuerySecurityAttributesToken(
        token: SPtr, names: Ptr, count: u32, info: Ptr, length: u32, ret: Ptr
    ) {
        code(attributes(wide_s(token), wide(names), count, wide(info), length, wide(ret)))
    }
}
