//! What a user's token may not do (D1301): the audit calls, which report to
//! the security log for a holder of `SeAuditPrivilege` alone, the making of
//! tokens and the claims of one. A program here has a user's privileges
//! (D798), elevated or not, so the calls answer as Windows does for a caller
//! without the privilege. The privilege is asked for before the arguments are
//! read (inferred). The access checks of a thread's own client ask first that
//! the thread impersonates one (run 52106714478, D1417).

use core::ffi::c_void;

use guest_common::handle::Handle;
use nt_types::NtStatus;
use nt_types::abi::{Acl, ObjectAttributes, SecurityDescriptor, UnicodeString};

use super::{ObjectTypeList, TokenGroups, TokenSource, checked, code, put};
use crate::ownhandle::OwnedHandle;
use crate::ptr::GuestPtr;
use crate::secabi::{Claims, GenericMapping, Luid, PrivilegeSet, Sid, SidEntry, TokenPrivileges};
use crate::stubs;

const PRIVILEGE_NOT_HELD: NtStatus = NtStatus::PRIVILEGE_NOT_HELD;
/// `TokenType`, which any token open for `TOKEN_QUERY` answers.
const TOKEN_TYPE: u32 = 8;
/// `TOKEN_SECURITY_ATTRIBUTES_INFORMATION_VERSION_V1`.
const ATTRIBUTES_V1: u16 = 1;
/// More names than a `UNICODE_STRING` array can have.
const MAX_NAMES: u32 = 0x0FFF_FFFF;

/// The answer of an access check of the client the calling thread impersonates.
fn of_client() -> NtStatus {
    /// `TOKEN_QUERY`.
    const QUERY: u32 = 8;
    match OwnedHandle::made(|out| stubs::NtOpenThreadToken(Handle::CURRENT_THREAD, QUERY, 1, out)) {
        Err(NtStatus::NO_TOKEN) => NtStatus::NO_IMPERSONATION_TOKEN,
        // Also one of the level SecurityAnonymous, which cannot be opened.
        _ => PRIVILEGE_NOT_HELD,
    }
}

/// The attributes of `token` with one of `count` names, or all of them for 0.
/// It has none here (`limit token-claims`): a name asked for is not found
/// (`STATUS_NOT_FOUND`, inferred).
fn attributes(
    token: Handle,
    names: GuestPtr<UnicodeString>,
    count: u32,
    info: GuestPtr<Claims>,
    length: u32,
    ret: GuestPtr<u32>,
) -> Result<(), NtStatus> {
    const SIZE: u32 = size_of::<Claims>() as u32;
    if count > MAX_NAMES || (count != 0 && names.is_null()) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // The handle: a token's, with TOKEN_QUERY.
    let (mut kind, mut need) = (0u32, 0u32);
    let kind = GuestPtr::of(&mut kind).cast();
    checked(stubs::NtQueryInformationToken(token, TOKEN_TYPE, kind, 4, GuestPtr::of(&mut need)))?;
    if count != 0 {
        return Err(NtStatus::NOT_FOUND);
    }
    // Run 52106714478 (D1417): in a 32-bit program this is a buffer too small.
    if cfg!(target_pointer_width = "64") && !info.is_null() && length == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    put(ret, SIZE)?;
    if length < SIZE {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let none = Claims { version: ATTRIBUTES_V1, reserved: 0, attribute_count: 0, attribute: GuestPtr::null() };
    put(info, none)
}

super::calls! {
    /// `NTSTATUS NtAccessCheckAndAuditAlarm(PCUNICODE_STRING SubsystemName,
    /// PVOID HandleId, PCUNICODE_STRING ObjectTypeName, PCUNICODE_STRING
    /// ObjectName, PSECURITY_DESCRIPTOR SecurityDescriptor, ACCESS_MASK
    /// DesiredAccess, PGENERIC_MAPPING GenericMapping, BOOLEAN ObjectCreation,
    /// PACCESS_MASK GrantedAccess, PNTSTATUS AccessStatus, PBOOLEAN
    /// GenerateOnClose)`
    fn NtAccessCheckAndAuditAlarm raw_NtAccessCheckAndAuditAlarm(
        _subsystem: GuestPtr<UnicodeString>, _id: GuestPtr<c_void>, _kind: GuestPtr<UnicodeString>, _name: GuestPtr<UnicodeString>, _sd: GuestPtr<SecurityDescriptor>, _access: u32, _mapping: GuestPtr<GenericMapping>, _creation: u8,
        _granted: GuestPtr<u32>, _status: GuestPtr<NtStatus>, _on_close: GuestPtr<u8>
    ) {
        of_client()
    }
    /// `NtAccessCheckAndAuditAlarm` with, after the descriptor, a `PSID
    /// PrincipalSelfSid`, and after the access an `AUDIT_EVENT_TYPE
    /// AuditType`, `ULONG Flags`, `POBJECT_TYPE_LIST ObjectTypeList` and
    /// `ULONG ObjectTypeListLength`.
    fn NtAccessCheckByTypeAndAuditAlarm raw_NtAccessCheckByTypeAndAuditAlarm(
        _subsystem: GuestPtr<UnicodeString>, _id: GuestPtr<c_void>, _kind: GuestPtr<UnicodeString>, _name: GuestPtr<UnicodeString>, _sd: GuestPtr<SecurityDescriptor>, _self_sid: GuestPtr<Sid>, _access: u32, _audit: u32,
        _flags: u32, _types: GuestPtr<ObjectTypeList>, _count: u32, _mapping: GuestPtr<GenericMapping>, _creation: u8, _granted: GuestPtr<u32>, _status: GuestPtr<NtStatus>,
        _on_close: GuestPtr<u8>
    ) {
        of_client()
    }
    /// `NtAccessCheckByTypeAndAuditAlarm` with an answer for each type.
    fn NtAccessCheckByTypeResultListAndAuditAlarm raw_NtAccessCheckByTypeResultListAndAuditAlarm(
        _subsystem: GuestPtr<UnicodeString>, _id: GuestPtr<c_void>, _kind: GuestPtr<UnicodeString>, _name: GuestPtr<UnicodeString>, _sd: GuestPtr<SecurityDescriptor>, _self_sid: GuestPtr<Sid>, _access: u32, _audit: u32,
        _flags: u32, _types: GuestPtr<ObjectTypeList>, _count: u32, _mapping: GuestPtr<GenericMapping>, _creation: u8, _granted: GuestPtr<u32>, _status: GuestPtr<NtStatus>,
        _on_close: GuestPtr<u8>
    ) {
        of_client()
    }
    /// The same with a `HANDLE ClientToken` as the third argument.
    fn NtAccessCheckByTypeResultListAndAuditAlarmByHandle raw_NtAccessCheckByTypeResultListAndAuditAlarmByHandle(
        _subsystem: GuestPtr<UnicodeString>, _id: GuestPtr<c_void>, _token: Handle, _kind: GuestPtr<UnicodeString>, _name: GuestPtr<UnicodeString>, _sd: GuestPtr<SecurityDescriptor>, _self_sid: GuestPtr<Sid>, _access: u32,
        _audit: u32, _flags: u32, _types: GuestPtr<ObjectTypeList>, _count: u32, _mapping: GuestPtr<GenericMapping>, _creation: u8, _granted: GuestPtr<u32>,
        _status: GuestPtr<NtStatus>, _on_close: GuestPtr<u8>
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
        _subsystem: GuestPtr<UnicodeString>, _id: GuestPtr<c_void>, _kind: GuestPtr<UnicodeString>, _name: GuestPtr<UnicodeString>, _sd: GuestPtr<SecurityDescriptor>, _token: Handle, _access: u32, _granted: u32,
        _privileges: GuestPtr<PrivilegeSet>, _creation: u8, _allowed: u8, _on_close: GuestPtr<u8>
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NTSTATUS NtCloseObjectAuditAlarm(PCUNICODE_STRING SubsystemName, PVOID
    /// HandleId, BOOLEAN GenerateOnClose)`: there is nothing to report unless
    /// the object's opening said so in `GenerateOnClose`.
    fn NtCloseObjectAuditAlarm raw_NtCloseObjectAuditAlarm(_subsystem: GuestPtr<UnicodeString>, _id: GuestPtr<c_void>, on_close: u8) {
        if on_close == 0 { NtStatus::SUCCESS } else { PRIVILEGE_NOT_HELD }
    }
    /// `NTSTATUS NtDeleteObjectAuditAlarm(PCUNICODE_STRING SubsystemName,
    /// PVOID HandleId, BOOLEAN GenerateOnClose)`, as the close.
    fn NtDeleteObjectAuditAlarm raw_NtDeleteObjectAuditAlarm(_subsystem: GuestPtr<UnicodeString>, _id: GuestPtr<c_void>, on_close: u8) {
        if on_close == 0 { NtStatus::SUCCESS } else { PRIVILEGE_NOT_HELD }
    }
    /// `NTSTATUS NtPrivilegeObjectAuditAlarm(PCUNICODE_STRING SubsystemName,
    /// PVOID HandleId, HANDLE ClientToken, ACCESS_MASK DesiredAccess,
    /// PPRIVILEGE_SET Privileges, BOOLEAN AccessGranted)`
    fn NtPrivilegeObjectAuditAlarm raw_NtPrivilegeObjectAuditAlarm(
        _subsystem: GuestPtr<UnicodeString>, _id: GuestPtr<c_void>, _token: Handle, _access: u32, _privileges: GuestPtr<PrivilegeSet>, _allowed: u8
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NTSTATUS NtPrivilegedServiceAuditAlarm(PCUNICODE_STRING SubsystemName,
    /// PCUNICODE_STRING ServiceName, HANDLE ClientToken, PPRIVILEGE_SET
    /// Privileges, BOOLEAN AccessGranted)`
    fn NtPrivilegedServiceAuditAlarm raw_NtPrivilegedServiceAuditAlarm(
        _subsystem: GuestPtr<UnicodeString>, _service: GuestPtr<UnicodeString>, _token: Handle, _privileges: GuestPtr<PrivilegeSet>, _allowed: u8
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
        _new: GuestPtr<Handle>, _access: u32, _attributes: GuestPtr<ObjectAttributes>, _kind: u32, _authentication: GuestPtr<Luid>, _expiration: GuestPtr<i64>, _user: GuestPtr<SidEntry>,
        _groups: GuestPtr<TokenGroups>, _privileges: GuestPtr<TokenPrivileges>, _owner: GuestPtr<GuestPtr<Sid>>, _group: GuestPtr<GuestPtr<Sid>>, _dacl: GuestPtr<GuestPtr<Acl>>, _source: GuestPtr<TokenSource>
    ) {
        PRIVILEGE_NOT_HELD
    }
    /// `NtCreateToken` with, after the privileges, the
    /// `PTOKEN_SECURITY_ATTRIBUTES_INFORMATION` of the user and of the device,
    /// `PTOKEN_GROUPS DeviceGroups` and `PTOKEN_MANDATORY_POLICY
    /// MandatoryPolicy`.
    fn NtCreateTokenEx raw_NtCreateTokenEx(
        _new: GuestPtr<Handle>, _access: u32, _attributes: GuestPtr<ObjectAttributes>, _kind: u32, _authentication: GuestPtr<Luid>, _expiration: GuestPtr<i64>, _user: GuestPtr<SidEntry>,
        _groups: GuestPtr<TokenGroups>, _privileges: GuestPtr<TokenPrivileges>, _user_claims: GuestPtr<Claims>, _device_claims: GuestPtr<Claims>, _device_groups: GuestPtr<TokenGroups>, _policy: GuestPtr<u32>,
        _owner: GuestPtr<GuestPtr<Sid>>, _group: GuestPtr<GuestPtr<Sid>>, _dacl: GuestPtr<GuestPtr<Acl>>, _source: GuestPtr<TokenSource>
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
        _token: Handle, _flags: u32, _disable: GuestPtr<TokenGroups>, _delete: GuestPtr<TokenPrivileges>, _restrict: GuestPtr<TokenGroups>, _user_count: u32, _user_claims: GuestPtr<UnicodeString>,
        _device_count: u32, _device_claims: GuestPtr<UnicodeString>, _device_groups: GuestPtr<TokenGroups>, _user_attributes: GuestPtr<Claims>,
        _device_attributes: GuestPtr<Claims>, _restricted_groups: GuestPtr<TokenGroups>, _new: GuestPtr<Handle>
    ) {
        NtStatus::NOT_IMPLEMENTED
    }
    /// `NTSTATUS NtQuerySecurityAttributesToken(HANDLE TokenHandle,
    /// PCUNICODE_STRING Attributes, ULONG NumberOfAttributes, PVOID Buffer,
    /// ULONG Length, PULONG ReturnLength)`
    fn NtQuerySecurityAttributesToken raw_NtQuerySecurityAttributesToken(
        token: Handle, names: GuestPtr<UnicodeString>, count: u32, info: GuestPtr<u8>, length: u32, ret: GuestPtr<u32>
    ) {
        code(attributes(token, names, count, info.cast(), length, ret))
    }
}
