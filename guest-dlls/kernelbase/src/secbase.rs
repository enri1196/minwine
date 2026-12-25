//! `api-ms-win-security-base`: access control lists, SIDs, security
//! descriptors, the descriptors of a program's own objects, those of files
//! and kernel objects, and thread tokens (M11, D1281). advapi32 forwards
//! these here, as Windows' does. The rules are ntdll's (D1273, D1274) and
//! `rtl`'s; a function here converts the arguments and turns the NTSTATUS
//! into the last error. A bad pointer faults, as in ntdll.

use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::ObjectBasicInformation;
use nt_types::file::pipe::FSCTL_PIPE_IMPERSONATE;
use nt_types::{Handle, NtStatus, Ptr, SPtr, wide, wide_s};
use rtl::{descriptor, sid};

use crate::base::{bool_of, fail};
use crate::imports::{self, HeapBlock};

const INVALID_DATA: u32 = 13;
const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const ACCESS_DENIED: u32 = 5;
const NON_ACCOUNT_SID: u32 = 1257;
const NON_DOMAIN_SID: u32 = 1258;
const INVALID_SID: u32 = 1337;
const BAD_IMPERSONATION_LEVEL: u32 = 1346;

/// Functions that are an ntdll one with its NTSTATUS as a BOOL. A `BOOL`
/// argument is a BOOLEAN there.
macro_rules! forms {
    ($($(#[$doc:meta])* $name:ident($($a:ident: $t:ident),*) = $rtl:ident;)*) => {$(
        $(#[$doc])*
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name($($a: forms!(@ty $t)),*) -> u32 {
            bool_of(imports::$rtl($(forms!(@arg $t $a)),*))
        }
    )*};
    (@ty Bool) => { u32 };
    (@ty $t:ident) => { $t };
    (@arg Ptr $a:ident) => { wide($a) };
    (@arg SPtr $a:ident) => { wide_s($a) };
    (@arg Bool $a:ident) => { u8::from($a != 0) };
    (@arg $t:ident $a:ident) => { $a };
}

forms! {
    AddAccessAllowedAceEx(acl: Ptr, revision: u32, flags: u32, mask: u32, sid: Ptr) = RtlAddAccessAllowedAceEx;
    AddAccessDeniedAce(acl: Ptr, revision: u32, mask: u32, sid: Ptr) = RtlAddAccessDeniedAce;
    AddAccessDeniedAceEx(acl: Ptr, revision: u32, flags: u32, mask: u32, sid: Ptr) = RtlAddAccessDeniedAceEx;
    AddAuditAccessAce(acl: Ptr, revision: u32, mask: u32, sid: Ptr, success: Bool, failure: Bool) = RtlAddAuditAccessAce;
    AddAuditAccessAceEx(acl: Ptr, revision: u32, flags: u32, mask: u32, sid: Ptr, success: Bool, failure: Bool) = RtlAddAuditAccessAceEx;
    AddAccessAllowedObjectAce(acl: Ptr, revision: u32, flags: u32, mask: u32, ty: Ptr, inherited: Ptr, sid: Ptr) = RtlAddAccessAllowedObjectAce;
    AddAccessDeniedObjectAce(acl: Ptr, revision: u32, flags: u32, mask: u32, ty: Ptr, inherited: Ptr, sid: Ptr) = RtlAddAccessDeniedObjectAce;
    AddAuditAccessObjectAce(acl: Ptr, revision: u32, flags: u32, mask: u32, ty: Ptr, inherited: Ptr, sid: Ptr, success: Bool, failure: Bool) = RtlAddAuditAccessObjectAce;
    /// No room is `ERROR_INSUFFICIENT_BUFFER`, a malformed ACL or list
    /// `ERROR_INVALID_PARAMETER` (Learn).
    AddAce(acl: Ptr, revision: u32, index: u32, list: Ptr, length: u32) = RtlAddAce;
    DeleteAce(acl: Ptr, index: u32) = RtlDeleteAce;
    GetAce(acl: Ptr, index: u32, ace: Ptr) = RtlGetAce;
    GetAclInformation(acl: Ptr, info: Ptr, length: u32, class: u32) = RtlQueryInformationAcl;
    SetAclInformation(acl: Ptr, info: Ptr, length: u32, class: u32) = RtlSetInformationAcl;

    InitializeSid(sid: Ptr, authority: Ptr, count: u8) = RtlInitializeSid;

    /// `*lpdwRevision` is stored even when the descriptor's revision is
    /// not one this knows.
    GetSecurityDescriptorControl(sd: Ptr, control: Ptr, revision: Ptr) = RtlGetControlSecurityDescriptor;
    SetSecurityDescriptorControl(sd: Ptr, of_interest: u16, bits: u16) = RtlSetControlSecurityDescriptor;
    SetSecurityDescriptorSacl(sd: Ptr, present: Bool, sacl: Ptr, defaulted: Bool) = RtlSetSaclSecurityDescriptor;
    /// A self-relative descriptor is `ERROR_BAD_DESCRIPTOR_FORMAT`.
    MakeSelfRelativeSD(absolute: Ptr, relative: Ptr, length: Ptr) = RtlAbsoluteToSelfRelativeSD;
    /// Every size is stored, also when one is short.
    MakeAbsoluteSD(relative: Ptr, absolute: Ptr, absolute_size: Ptr, dacl: Ptr, dacl_size: Ptr, sacl: Ptr, sacl_size: Ptr, owner: Ptr, owner_size: Ptr, group: Ptr, group_size: Ptr) = RtlSelfRelativeToAbsoluteSD;

    /// The descriptor is made absolute where it is; one that needs more than
    /// `*size` bytes is `ERROR_INSUFFICIENT_BUFFER` with the size.
    MakeAbsoluteSD2(sd: Ptr, size: Ptr) = RtlSelfRelativeToAbsoluteSD2;

    CreatePrivateObjectSecurity(parent: Ptr, creator: Ptr, new: Ptr, container: Bool, token: SPtr, mapping: Ptr) = RtlNewSecurityObject;
    CreatePrivateObjectSecurityEx(parent: Ptr, creator: Ptr, new: Ptr, ty: Ptr, container: Bool, flags: u32, token: SPtr, mapping: Ptr) = RtlNewSecurityObjectEx;
    CreatePrivateObjectSecurityWithMultipleInheritance(parent: Ptr, creator: Ptr, new: Ptr, types: Ptr, count: u32, container: Bool, flags: u32, token: SPtr, mapping: Ptr) = RtlNewSecurityObjectWithMultipleInheritance;
    ConvertToAutoInheritPrivateObjectSecurity(parent: Ptr, current: Ptr, new: Ptr, ty: Ptr, container: u8, mapping: Ptr) = RtlConvertToAutoInheritSecurityObject;
    DestroyPrivateObjectSecurity(object: Ptr) = RtlDeleteSecurityObject;
    GetPrivateObjectSecurity(object: Ptr, info: u32, out: Ptr, length: u32, needed: Ptr) = RtlQuerySecurityObject;
    SetPrivateObjectSecurity(info: u32, change: Ptr, object: Ptr, mapping: Ptr, token: SPtr) = RtlSetSecurityObject;
    SetPrivateObjectSecurityEx(info: u32, change: Ptr, object: Ptr, flags: u32, mapping: Ptr, token: SPtr) = RtlSetSecurityObjectEx;

    /// The handle's own access decides; a buffer too short is
    /// `ERROR_INSUFFICIENT_BUFFER` with the size.
    GetKernelObjectSecurity(handle: SPtr, info: u32, sd: Ptr, length: u32, needed: Ptr) = NtQuerySecurityObject;
    SetKernelObjectSecurity(handle: SPtr, info: u32, sd: Ptr) = NtSetSecurityObject;
}

/// The mandatory label's entry, of the type that function always takes.
#[unsafe(no_mangle)]
pub extern "system" fn AddMandatoryAce(acl: Ptr, revision: u32, flags: u32, policy: u32, label: Ptr) -> u32 {
    let ty = rtl::acl::MANDATORY_LABEL;
    bool_of(imports::RtlAddMandatoryAce(wide(acl), revision, flags, wide(label), ty, policy))
}

/// FALSE without a last error (Learn: there is no extended information).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidAcl(acl: Ptr) -> u32 {
    imports::RtlValidAcl(wide(acl)).into()
}

/// NULL and `ERROR_INVALID_PARAMETER` (inferred) for a malformed ACL; the
/// address after the ACL for a full one (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFreeAce(acl: Ptr, ace: Ptr) -> u32 {
    if imports::RtlFirstFreeAce(wide(acl), wide(ace)) == 0 { fail(INVALID_PARAMETER) } else { 1 }
}

#[unsafe(no_mangle)]
pub extern "system" fn AreAllAccessesGranted(granted: u32, desired: u32) -> u32 {
    imports::RtlAreAllAccessesGranted(granted, desired).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn AreAnyAccessesGranted(granted: u32, desired: u32) -> u32 {
    imports::RtlAreAnyAccessesGranted(granted, desired).into()
}

/// The rights to query the parts `info` names (`rtl::descriptor`).
#[unsafe(no_mangle)]
pub extern "system" fn QuerySecurityAccessMask(info: u32, access: Ptr) {
    ptr::write_u32(wide(access), descriptor::query_access(info));
}

/// The rights to set them.
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityAccessMask(info: u32, access: Ptr) {
    ptr::write_u32(wide(access), descriptor::set_access(info));
}

// ---------------------------------------------------------------------------
// SIDs.

type SidBytes = [u8; sid::length(sid::MAX_SUB_AUTHORITIES)];

/// The SID at `p`, checked, and its length.
fn read_sid(p: Ptr) -> Option<(SidBytes, usize)> {
    let mut out = [0; size_of::<SidBytes>()];
    let n = crate::security::sid_bytes(wide(p), &mut out)?;
    Some((out, n))
}

/// The last error is 0 for SIDs that were compared, as `EqualSid`'s
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EqualPrefixSid(a: Ptr, b: Ptr) -> u32 {
    ptr::set_last_error(0);
    imports::RtlEqualPrefixSid(wide(a), wide(b)).into()
}

/// The address in the SID, which is not checked; the last error is 0, as
/// `GetSidSubAuthority`'s (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetSidIdentifierAuthority(sid: Ptr) -> Ptr {
    ptr::set_last_error(0);
    sid.wrapping_add(2)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSidLengthRequired(count: u8) -> u32 {
    sid::length_required(count.into())
}

/// The S-1-5-21-a-b-c of an account's SID. Another SID is
/// `ERROR_NON_ACCOUNT_SID`, a short buffer `ERROR_INSUFFICIENT_BUFFER` with
/// the size, a NULL size, or a NULL buffer said to be large enough,
/// `ERROR_INVALID_PARAMETER`. All are inferred: Learn lists no error.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowsAccountDomainSid(account: Ptr, domain: Ptr, size: Ptr) -> u32 {
    let Some((bytes, n)) = read_sid(account) else { return fail(INVALID_SID) };
    let Some((mut found, len)) = sid::account_domain(&bytes[..n]) else { return fail(NON_ACCOUNT_SID) };
    if size == 0 {
        return fail(INVALID_PARAMETER);
    }
    let size = GuestPtr::<u32>::new(wide(size));
    let room = size.read() as usize;
    size.write(len as u32);
    if room < len {
        return fail(INSUFFICIENT_BUFFER);
    }
    if domain == 0 {
        return fail(INVALID_PARAMETER);
    }
    ptr::copy(wide(domain), ptr::addr_of(&mut found), len as u64);
    1
}

/// `ERROR_NON_DOMAIN_SID` when either is neither an account's nor a BUILTIN
/// SID (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EqualDomainSid(a: Ptr, b: Ptr, equal: Ptr) -> u32 {
    if equal == 0 {
        return fail(INVALID_PARAMETER);
    }
    let (Some((a, n)), Some((b, m))) = (read_sid(a), read_sid(b)) else { return fail(INVALID_SID) };
    let Some(same) = sid::equal_domain(&a[..n], &b[..m]) else { return fail(NON_DOMAIN_SID) };
    ptr::write_u32(wide(equal), same.into());
    1
}

/// A SID that is not valid matches no type.
#[unsafe(no_mangle)]
pub extern "system" fn IsWellKnownSid(p: Ptr, ty: u32) -> u32 {
    read_sid(p).is_some_and(|(b, n)| sid::is_well_known(&b[..n], ty)).into()
}

// ---------------------------------------------------------------------------
// Security descriptors.

/// FALSE without a last error (Learn: there is no extended information).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidSecurityDescriptor(sd: Ptr) -> u32 {
    imports::RtlValidSecurityDescriptor(wide(sd)).into()
}

/// `RtlValidRelativeSecurityDescriptor`'s answer. Learn has no page for
/// this function: that it takes the same arguments is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidRelativeSecurityDescriptor(sd: Ptr, length: u32, required: u32) -> u32 {
    imports::RtlValidRelativeSecurityDescriptor(wide(sd), length, required).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorLength(sd: Ptr) -> u32 {
    imports::RtlLengthSecurityDescriptor(wide(sd))
}

/// An ntdll getter's address of a BOOLEAN, stored as the BOOL Win32 has.
fn with_flag(out: Ptr, get: impl FnOnce(u64) -> u32) -> u32 {
    let mut flag = 0u8;
    let s = get(ptr::addr_of(&mut flag));
    if NtStatus(s).is_success() {
        ptr::write_u32(wide(out), flag.into());
    }
    bool_of(s)
}

/// An ACL's getter: without the ACL only `present` is stored (Learn: the
/// other two are then undefined).
fn acl_of(sd: Ptr, present: Ptr, acl: Ptr, defaulted: Ptr, get: fn(u64, u64, u64, u64) -> u32) -> u32 {
    let (mut there, mut default) = (0u8, 0u8);
    let s = get(wide(sd), ptr::addr_of(&mut there), wide(acl), ptr::addr_of(&mut default));
    if NtStatus(s).is_success() {
        ptr::write_u32(wide(present), there.into());
        if there != 0 {
            ptr::write_u32(wide(defaulted), default.into());
        }
    }
    bool_of(s)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorDacl(sd: Ptr, present: Ptr, dacl: Ptr, defaulted: Ptr) -> u32 {
    acl_of(sd, present, dacl, defaulted, imports::RtlGetDaclSecurityDescriptor)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorSacl(sd: Ptr, present: Ptr, sacl: Ptr, defaulted: Ptr) -> u32 {
    acl_of(sd, present, sacl, defaulted, imports::RtlGetSaclSecurityDescriptor)
}

/// NULL for a descriptor without an owner.
#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorOwner(sd: Ptr, owner: Ptr, defaulted: Ptr) -> u32 {
    with_flag(defaulted, |flag| imports::RtlGetOwnerSecurityDescriptor(wide(sd), wide(owner), flag))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorGroup(sd: Ptr, group: Ptr, defaulted: Ptr) -> u32 {
    with_flag(defaulted, |flag| imports::RtlGetGroupSecurityDescriptor(wide(sd), wide(group), flag))
}

/// Returns an error code; `ERROR_INVALID_DATA` without the byte (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorRMControl(sd: Ptr, byte: Ptr) -> u32 {
    if imports::RtlGetSecurityDescriptorRMControl(wide(sd), wide(byte)) == 0 { INVALID_DATA } else { 0 }
}

/// Always `ERROR_SUCCESS` (Learn); NULL takes the byte away.
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityDescriptorRMControl(sd: Ptr, byte: Ptr) -> u32 {
    imports::RtlSetSecurityDescriptorRMControl(wide(sd), wide(byte));
    0
}

/// The file or directory opened with the rights the parts need
/// (`SetSecurityAccessMask`), then `NtSetSecurityObject`. A part the
/// descriptor's own flags protect is the NT layer's to apply. No entries are
/// inherited anew: Learn sends programs that want that to
/// `SetNamedSecurityInfo`. A symbolic link is not followed (Learn, "Symbolic
/// Link Effects on File Systems Functions"; D1282); it can hold no
/// descriptor here: `ERROR_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn SetFileSecurityW(name: Ptr, info: u32, sd: Ptr) -> u32 {
    let access = descriptor::set_access(info);
    use nt_types::file::options::{FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_REPARSE_POINT};
    let options = FILE_OPEN_FOR_BACKUP_INTENT | FILE_OPEN_REPARSE_POINT;
    match crate::base::open_dos(wide(name), access, options) {
        Err(s) => bool_of(s),
        Ok(h) => {
            let s = imports::NtSetSecurityObject(h, info, wide(sd));
            crate::base::close(h);
            bool_of(s)
        }
    }
}

// ---------------------------------------------------------------------------
// Tokens.

/// `ThreadImpersonationToken`.
const THREAD_IMPERSONATION_TOKEN: u32 = 5;
/// `TOKEN_INFORMATION_CLASS` and `TOKEN_TYPE`.
const TOKEN_TYPE: u32 = 8;
const TOKEN_IMPERSONATION_LEVEL: u32 = 9;
const TOKEN_RESTRICTED_SIDS: u32 = 11;
const TOKEN_PRIMARY: u32 = 1;
/// `TOKEN_DUPLICATE`, `SecurityImpersonation`.
const TOKEN_DUPLICATE: u32 = 2;
const SECURITY_IMPERSONATION: u32 = 2;

/// `BOOL SetThreadToken(PHANDLE Thread, HANDLE Token)`: NULL `Thread` is the
/// calling one, NULL `Token` ends the impersonation (Learn). A primary token
/// is `ERROR_BAD_TOKEN_TYPE`.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadToken(thread: Ptr, token: SPtr) -> u32 {
    let thread = if thread == 0 { Handle::CURRENT_THREAD.0 } else { ptr::read_ptr(wide(thread)) };
    let mut token: SPtr = token;
    let (at, size) = (ptr::addr_of(&mut token), size_of::<SPtr>() as u32);
    bool_of(imports::NtSetInformationThread(thread, THREAD_IMPERSONATION_TOKEN, at, size))
}

/// A token class whose answer is a number.
fn token_number(token: u64, class: u32) -> Result<u32, u32> {
    let (mut v, mut need) = (0u32, 0u32);
    let s = imports::NtQueryInformationToken(token, class, ptr::addr_of(&mut v), 4, ptr::addr_of(&mut need));
    if NtStatus(s).is_success() { Ok(v) } else { Err(s) }
}

/// The rights of handle `h`.
fn granted(h: u64) -> Result<u32, u32> {
    const OBJECT_BASIC_INFORMATION: u32 = 0;
    let mut info = ObjectBasicInformation::default();
    let (at, size) = (ptr::addr_of(&mut info), size_of::<ObjectBasicInformation>() as u32);
    let s = imports::NtQueryObject(h, OBJECT_BASIC_INFORMATION, at, size, 0);
    if NtStatus(s).is_success() { Ok(info.granted_access) } else { Err(s) }
}

/// An impersonation token is given to the thread as it is; below
/// `SecurityImpersonation` it is `ERROR_BAD_IMPERSONATION_LEVEL` (Learn; the
/// code is inferred). A primary token's handle needs `TOKEN_QUERY` and
/// `TOKEN_DUPLICATE` (Learn). Windows then duplicates it; every token here is
/// the prefix's one user, so the thread impersonates its own process
/// (`ImpersonateSelf`), which gives the same identity.
#[unsafe(no_mangle)]
pub extern "system" fn ImpersonateLoggedOnUser(token: SPtr) -> u32 {
    let h = wide_s(token);
    match token_number(h, TOKEN_TYPE) {
        Err(s) => bool_of(s),
        Ok(TOKEN_PRIMARY) => match granted(h) {
            Err(s) => bool_of(s),
            Ok(a) if a & TOKEN_DUPLICATE == 0 => fail(ACCESS_DENIED),
            Ok(_) => crate::security::ImpersonateSelf(SECURITY_IMPERSONATION),
        },
        Ok(_) => match token_number(h, TOKEN_IMPERSONATION_LEVEL) {
            Err(s) => bool_of(s),
            Ok(level) if level < SECURITY_IMPERSONATION => fail(BAD_IMPERSONATION_LEVEL),
            Ok(_) => SetThreadToken(0, token),
        },
    }
}

/// Does the token have restricting SIDs (`TokenRestrictedSids`)? FALSE with
/// the last error 0 when it has none (the 0 is inferred: a caller has no
/// other way to tell the answer from a failure).
#[unsafe(no_mangle)]
pub extern "system" fn IsTokenRestricted(token: SPtr) -> u32 {
    let h = wide_s(token);
    let mut need = 0u32;
    let s = imports::NtQueryInformationToken(h, TOKEN_RESTRICTED_SIDS, 0, 0, ptr::addr_of(&mut need));
    if NtStatus(s) != NtStatus::BUFFER_TOO_SMALL {
        return bool_of(if NtStatus(s).is_success() { NtStatus::UNSUCCESSFUL.0 } else { s });
    }
    let Some(b) = HeapBlock::new(need.max(4).into()) else { return bool_of(NtStatus::NO_MEMORY.0) };
    let s = imports::NtQueryInformationToken(h, TOKEN_RESTRICTED_SIDS, b.addr(), need, ptr::addr_of(&mut need));
    if !NtStatus(s).is_success() {
        return bool_of(s);
    }
    ptr::set_last_error(0);
    (ptr::read_u32(b.addr()) != 0).into()
}

/// Learn has no page for this function. That an untrusted token is a
/// sandbox's (`RtlCheckSandboxedToken`) is inferred from its name; no token
/// here is one. FALSE leaves the last error 0, as `IsTokenRestricted`.
#[unsafe(no_mangle)]
pub extern "system" fn IsTokenUntrusted(token: SPtr) -> u32 {
    // ntdll takes a NULL token for the one in effect.
    if token == 0 {
        return bool_of(NtStatus::INVALID_HANDLE.0);
    }
    let mut sandboxed = 0u8;
    let s = imports::RtlCheckSandboxedToken(wide_s(token), ptr::addr_of(&mut sandboxed));
    if !NtStatus(s).is_success() {
        return bool_of(s);
    }
    ptr::set_last_error(0);
    sandboxed.into()
}

/// The calling thread impersonates the client the pipe's server end last
/// read from (`FSCTL_PIPE_IMPERSONATE`).
#[unsafe(no_mangle)]
pub extern "system" fn ImpersonateNamedPipeClient(pipe: SPtr) -> u32 {
    let mut iosb = nt_types::abi::IoStatusBlock::default();
    let at = ptr::addr_of(&mut iosb);
    bool_of(imports::NtFsControlFile(wide_s(pipe), 0, 0, 0, at, FSCTL_PIPE_IMPERSONATE, 0, 0, 0, 0))
}
