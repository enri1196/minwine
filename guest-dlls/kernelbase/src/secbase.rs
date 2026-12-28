//! `api-ms-win-security-base`: access control lists, SIDs, security
//! descriptors, the descriptors of a program's own objects, those of files
//! and kernel objects, and thread tokens (M11, D1281). advapi32 forwards
//! these here, as Windows' does. The rules are ntdll's (D1273, D1274) and
//! `rtl`'s; a function here converts the arguments and turns the NTSTATUS
//! into the last error. A bad pointer faults, as in ntdll.

use nt_types::abi::{AceHeader, Acl, Guid, IoStatusBlock, SecurityDescriptor};
use nt_types::file::options::{FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_REPARSE_POINT};
use nt_types::file::pipe::FSCTL_PIPE_IMPERSONATE;
use nt_types::{NtStatus, Ptr};
use rtl::{descriptor, sid};

use crate::answer::*;
use crate::handle::{FileHandle, Handle};
use crate::nt::{self, CURRENT_THREAD, IoContext, Sid, imports as ntdll};
use crate::ptr::{FnPtr, GuestPtr, GuestSlice, start_of_mut};
use crate::security::{Authority, GenericMapping, INVALID_SID, SidCopy};
use crate::text::zeroed;
use crate::tokens::to_impersonate;

const NON_ACCOUNT_SID: Win32 = Win32(1257);
const NON_DOMAIN_SID: Win32 = Win32(1258);
const INVALID_ACL: Win32 = Win32(1336);
const INVALID_SECURITY_DESCR: Win32 = Win32(1338);

type Descriptor = GuestPtr<SecurityDescriptor>;
/// Where a function puts the address of a descriptor of the heap's.
type NewDescriptor = GuestPtr<GuestPtr<SecurityDescriptor>>;
type AclAt = GuestPtr<Acl>;
type SidAt = GuestPtr<Sid>;
type Mapping = GuestPtr<GenericMapping>;
type Size = GuestPtr<u32>;

/// A `BOOL` of the program's as ntdll's `BOOLEAN`.
fn flag(b: u32) -> u8 {
    (b != 0).into()
}

/// `TRUE` for a `BOOLEAN` that is set, else FALSE with the error `e`.
fn valid(answer: u8, e: Win32) -> u32 {
    boolean(if answer == 0 { Err(e) } else { Ok(()) })
}

/// Functions that are one of ntdll's with its NTSTATUS as a `BOOL`.
macro_rules! forms {
    ($($(#[$doc:meta])* $name:ident($($a:ident: $t:ty),*) = $rtl:ident($($e:expr),*);)*) => {$(
        $(#[$doc])*
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name($($a: $t),*) -> u32 {
            boolean(check(ntdll::$rtl($($e),*)))
        }
    )*};
}

forms! {
    AddAccessAllowedAceEx(acl: AclAt, revision: u32, flags: u32, mask: u32, sid: SidAt) = RtlAddAccessAllowedAceEx(acl, revision, flags, mask, sid);
    AddAccessDeniedAce(acl: AclAt, revision: u32, mask: u32, sid: SidAt) = RtlAddAccessDeniedAce(acl, revision, mask, sid);
    AddAccessDeniedAceEx(acl: AclAt, revision: u32, flags: u32, mask: u32, sid: SidAt) = RtlAddAccessDeniedAceEx(acl, revision, flags, mask, sid);
    AddAuditAccessAce(acl: AclAt, revision: u32, mask: u32, sid: SidAt, success: u32, failure: u32) = RtlAddAuditAccessAce(acl, revision, mask, sid, flag(success), flag(failure));
    AddAuditAccessAceEx(acl: AclAt, revision: u32, flags: u32, mask: u32, sid: SidAt, success: u32, failure: u32) = RtlAddAuditAccessAceEx(acl, revision, flags, mask, sid, flag(success), flag(failure));
    AddAccessAllowedObjectAce(acl: AclAt, revision: u32, flags: u32, mask: u32, ty: GuestPtr<Guid>, inherited: GuestPtr<Guid>, sid: SidAt) = RtlAddAccessAllowedObjectAce(acl, revision, flags, mask, ty, inherited, sid);
    AddAccessDeniedObjectAce(acl: AclAt, revision: u32, flags: u32, mask: u32, ty: GuestPtr<Guid>, inherited: GuestPtr<Guid>, sid: SidAt) = RtlAddAccessDeniedObjectAce(acl, revision, flags, mask, ty, inherited, sid);
    AddAuditAccessObjectAce(acl: AclAt, revision: u32, flags: u32, mask: u32, ty: GuestPtr<Guid>, inherited: GuestPtr<Guid>, sid: SidAt, success: u32, failure: u32) = RtlAddAuditAccessObjectAce(acl, revision, flags, mask, ty, inherited, sid, flag(success), flag(failure));
    /// No room is `ERROR_INSUFFICIENT_BUFFER`, a malformed ACL or list
    /// `ERROR_INVALID_PARAMETER` (Learn).
    AddAce(acl: AclAt, revision: u32, index: u32, list: GuestPtr<AceHeader>, length: u32) = RtlAddAce(acl, revision, index, list, length);
    DeleteAce(acl: AclAt, index: u32) = RtlDeleteAce(acl, index);
    GetAce(acl: AclAt, index: u32, ace: GuestPtr<GuestPtr<AceHeader>>) = RtlGetAce(acl, index, ace);
    GetAclInformation(acl: AclAt, info: GuestPtr<u8>, length: u32, class: u32) = RtlQueryInformationAcl(acl, info, length, class);
    SetAclInformation(acl: AclAt, info: GuestPtr<u8>, length: u32, class: u32) = RtlSetInformationAcl(acl, info, length, class);

    InitializeSid(sid: SidAt, authority: GuestPtr<Authority>, count: u8) = RtlInitializeSid(sid, authority, count);

    /// `*lpdwRevision` is stored even when the descriptor's revision is
    /// not one this knows.
    GetSecurityDescriptorControl(sd: Descriptor, control: GuestPtr<u16>, revision: Size) = RtlGetControlSecurityDescriptor(sd, control, revision);
    SetSecurityDescriptorControl(sd: Descriptor, of_interest: u16, bits: u16) = RtlSetControlSecurityDescriptor(sd, of_interest, bits);
    SetSecurityDescriptorSacl(sd: Descriptor, present: u32, sacl: AclAt, defaulted: u32) = RtlSetSaclSecurityDescriptor(sd, flag(present), sacl, flag(defaulted));
    /// A self-relative descriptor is `ERROR_BAD_DESCRIPTOR_FORMAT`.
    MakeSelfRelativeSD(absolute: Descriptor, relative: Descriptor, length: Size) = RtlAbsoluteToSelfRelativeSD(absolute, relative, length);
    /// Every size is stored, also when one is short.
    MakeAbsoluteSD(relative: Descriptor, absolute: Descriptor, absolute_size: Size, dacl: AclAt, dacl_size: Size, sacl: AclAt, sacl_size: Size, owner: SidAt, owner_size: Size, group: SidAt, group_size: Size) = RtlSelfRelativeToAbsoluteSD(relative, absolute, absolute_size, dacl, dacl_size, sacl, sacl_size, owner, owner_size, group, group_size);

    /// The descriptor is made absolute where it is; one that needs more than
    /// `*size` bytes is `ERROR_INSUFFICIENT_BUFFER` with the size.
    MakeAbsoluteSD2(sd: Descriptor, size: Size) = RtlSelfRelativeToAbsoluteSD2(sd, size);

    CreatePrivateObjectSecurity(parent: Descriptor, creator: Descriptor, new: NewDescriptor, container: u32, token: Handle, mapping: Mapping) = RtlNewSecurityObject(parent, creator, new, flag(container), token, mapping);
    CreatePrivateObjectSecurityEx(parent: Descriptor, creator: Descriptor, new: NewDescriptor, ty: GuestPtr<Guid>, container: u32, flags: u32, token: Handle, mapping: Mapping) = RtlNewSecurityObjectEx(parent, creator, new, ty, flag(container), flags, token, mapping);
    CreatePrivateObjectSecurityWithMultipleInheritance(parent: Descriptor, creator: Descriptor, new: NewDescriptor, types: GuestPtr<GuestPtr<Guid>>, count: u32, container: u32, flags: u32, token: Handle, mapping: Mapping) = RtlNewSecurityObjectWithMultipleInheritance(parent, creator, new, types, count, flag(container), flags, token, mapping);
    ConvertToAutoInheritPrivateObjectSecurity(parent: Descriptor, current: Descriptor, new: NewDescriptor, ty: GuestPtr<Guid>, container: u8, mapping: Mapping) = RtlConvertToAutoInheritSecurityObject(parent, current, new, ty, container, mapping);
    DestroyPrivateObjectSecurity(object: NewDescriptor) = RtlDeleteSecurityObject(object);
    GetPrivateObjectSecurity(object: Descriptor, info: u32, out: Descriptor, length: u32, needed: Size) = RtlQuerySecurityObject(object, info, out, length, needed);
    SetPrivateObjectSecurity(info: u32, change: Descriptor, object: NewDescriptor, mapping: Mapping, token: Handle) = RtlSetSecurityObject(info, change, object, mapping, token);
    SetPrivateObjectSecurityEx(info: u32, change: Descriptor, object: NewDescriptor, flags: u32, mapping: Mapping, token: Handle) = RtlSetSecurityObjectEx(info, change, object, flags, mapping, token);

    /// The handle's own access decides; a buffer too short is
    /// `ERROR_INSUFFICIENT_BUFFER` with the size.
    GetKernelObjectSecurity(handle: Handle, info: u32, sd: Descriptor, length: u32, needed: Size) = NtQuerySecurityObject(handle, info, sd, length, needed);
    SetKernelObjectSecurity(handle: Handle, info: u32, sd: Descriptor) = NtSetSecurityObject(handle, info, sd);
}

/// The mandatory label's entry, of the type that function always takes.
#[unsafe(no_mangle)]
pub extern "system" fn AddMandatoryAce(acl: AclAt, revision: u32, flags: u32, policy: u32, label: SidAt) -> u32 {
    let ty = rtl::acl::MANDATORY_LABEL;
    boolean(check(ntdll::RtlAddMandatoryAce(acl, revision, flags, label, ty, policy)))
}

/// Run 51923981536 (D1401) shows that a malformed ACL sets the last error,
/// against Learn ("no extended error information"); that it is
/// `ERROR_INVALID_ACL` is inferred from `FindFirstFreeAce`.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidAcl(acl: AclAt) -> u32 {
    valid(ntdll::RtlValidAcl(acl), INVALID_ACL)
}

/// NULL and `ERROR_INVALID_ACL` (D1401) for a malformed ACL; the
/// address after the ACL for a full one (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFreeAce(acl: AclAt, ace: GuestPtr<GuestPtr<AceHeader>>) -> u32 {
    valid(ntdll::RtlFirstFreeAce(acl, ace), INVALID_ACL)
}

#[unsafe(no_mangle)]
pub extern "system" fn AreAllAccessesGranted(granted: u32, desired: u32) -> u32 {
    ntdll::RtlAreAllAccessesGranted(granted, desired).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn AreAnyAccessesGranted(granted: u32, desired: u32) -> u32 {
    ntdll::RtlAreAnyAccessesGranted(granted, desired).into()
}

/// The rights to query the parts `info` names (`rtl::descriptor`).
#[unsafe(no_mangle)]
pub extern "system" fn QuerySecurityAccessMask(info: u32, access: GuestPtr<u32>) {
    access.write(descriptor::query_access(info));
}

/// The rights to set them.
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityAccessMask(info: u32, access: GuestPtr<u32>) {
    access.write(descriptor::set_access(info));
}

// ---------------------------------------------------------------------------
// SIDs.

/// The SID at `at`: `ERROR_INVALID_SID` for one that is not valid.
fn sid_at(at: SidAt) -> R<SidCopy> {
    SidCopy::read(at).ok_or(INVALID_SID)
}

/// The last error is 0 for SIDs that were compared, as `EqualSid`'s
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EqualPrefixSid(a: SidAt, b: SidAt) -> u32 {
    set_last(Win32::SUCCESS);
    ntdll::RtlEqualPrefixSid(a, b).into()
}

/// The address in the SID, which is not checked; the last error is 0, as
/// `GetSidSubAuthority`'s (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetSidIdentifierAuthority(sid: SidAt) -> GuestPtr<Authority> {
    set_last(Win32::SUCCESS);
    sid.cast::<u8>().add(2).cast()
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
pub extern "system" fn GetWindowsAccountDomainSid(account: SidAt, domain: SidAt, size: Size) -> u32 {
    boolean(account_domain(account, domain, size))
}

fn account_domain(account: SidAt, domain: SidAt, size: Size) -> R<()> {
    let account = sid_at(account)?;
    let (found, length) = sid::account_domain(account.bytes()).ok_or(NON_ACCOUNT_SID)?;
    let room = given(size)?.read();
    size.write(length as u32);
    if (room as usize) < length {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    GuestSlice::new(given(domain)?.cast(), length).copy_from(&found[..length]);
    Ok(())
}

/// `ERROR_NON_DOMAIN_SID` when either is neither an account's nor a BUILTIN
/// SID (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn EqualDomainSid(a: SidAt, b: SidAt, equal: GuestPtr<u32>) -> u32 {
    let same = || {
        given(equal)?;
        let (a, b) = (sid_at(a)?, sid_at(b)?);
        sid::equal_domain(a.bytes(), b.bytes()).ok_or(NON_DOMAIN_SID)
    };
    boolean(same().map(|same| {
        equal.write(same.into());
        set_last(Win32::SUCCESS);
    }))
}

/// A SID that is not valid matches no type.
#[unsafe(no_mangle)]
pub extern "system" fn IsWellKnownSid(sid: SidAt, ty: u32) -> u32 {
    SidCopy::read(sid).is_some_and(|sid| sid::is_well_known(sid.bytes(), ty)).into()
}

// ---------------------------------------------------------------------------
// Security descriptors.

/// The last error is set as `IsValidAcl` sets it (D1401); that it is
/// `ERROR_INVALID_SECURITY_DESCR` is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidSecurityDescriptor(sd: Descriptor) -> u32 {
    valid(ntdll::RtlValidSecurityDescriptor(sd), INVALID_SECURITY_DESCR)
}

/// `RtlValidRelativeSecurityDescriptor`'s answer. Learn has no page for
/// this function: that it takes the same arguments is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidRelativeSecurityDescriptor(sd: Descriptor, length: u32, required: u32) -> u32 {
    ntdll::RtlValidRelativeSecurityDescriptor(sd, length, required).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorLength(sd: Descriptor) -> u32 {
    ntdll::RtlLengthSecurityDescriptor(sd)
}

/// One of ntdll's that stores a BOOLEAN, which goes to `out` as the BOOL Win32 has.
fn with_flag(out: GuestPtr<u32>, get: impl FnOnce(GuestPtr<u8>) -> NtStatus) -> u32 {
    let mut flag = 0;
    let status = get(GuestPtr::of(&mut flag));
    boolean(check(status).map(|()| out.write(flag.into())))
}

/// `RtlGetDaclSecurityDescriptor`, or the SACL's.
type GetAcl = fn(Descriptor, GuestPtr<u8>, GuestPtr<AclAt>, GuestPtr<u8>) -> NtStatus;

/// An ACL's getter: without the ACL its address is left as it was, and `defaulted` is
/// FALSE (run B28).
fn acl_of(sd: Descriptor, present: GuestPtr<u32>, acl: GuestPtr<AclAt>, defaulted: GuestPtr<u32>, get: GetAcl) -> u32 {
    let (mut there, mut default) = (0, 0);
    let status = get(sd, GuestPtr::of(&mut there), acl, GuestPtr::of(&mut default));
    boolean(check(status).map(|()| {
        present.write(there.into());
        defaulted.write(if there != 0 { default.into() } else { 0 });
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorDacl(
    sd: Descriptor,
    present: GuestPtr<u32>,
    dacl: GuestPtr<AclAt>,
    defaulted: GuestPtr<u32>,
) -> u32 {
    acl_of(sd, present, dacl, defaulted, ntdll::RtlGetDaclSecurityDescriptor)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorSacl(
    sd: Descriptor,
    present: GuestPtr<u32>,
    sacl: GuestPtr<AclAt>,
    defaulted: GuestPtr<u32>,
) -> u32 {
    acl_of(sd, present, sacl, defaulted, ntdll::RtlGetSaclSecurityDescriptor)
}

/// NULL for a descriptor without an owner.
#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorOwner(
    sd: Descriptor,
    owner: GuestPtr<SidAt>,
    defaulted: GuestPtr<u32>,
) -> u32 {
    with_flag(defaulted, |flag| ntdll::RtlGetOwnerSecurityDescriptor(sd, owner, flag))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorGroup(
    sd: Descriptor,
    group: GuestPtr<SidAt>,
    defaulted: GuestPtr<u32>,
) -> u32 {
    with_flag(defaulted, |flag| ntdll::RtlGetGroupSecurityDescriptor(sd, group, flag))
}

/// Returns an error code; `ERROR_INVALID_DATA` without the byte (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetSecurityDescriptorRMControl(sd: Descriptor, byte: GuestPtr<u8>) -> Win32 {
    if ntdll::RtlGetSecurityDescriptorRMControl(sd, byte) == 0 { Win32::INVALID_DATA } else { Win32::SUCCESS }
}

/// Always `ERROR_SUCCESS` (Learn); NULL takes the byte away.
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityDescriptorRMControl(sd: Descriptor, byte: GuestPtr<u8>) -> Win32 {
    ntdll::RtlSetSecurityDescriptorRMControl(sd, byte);
    Win32::SUCCESS
}

/// The file or directory opened with the rights the parts need
/// (`SetSecurityAccessMask`), then `NtSetSecurityObject`. A part the
/// descriptor's own flags protect is the NT layer's to apply. No entries are
/// inherited anew: Learn sends programs that want that to
/// `SetNamedSecurityInfo`. A symbolic link is not followed (Learn, "Symbolic
/// Link Effects on File Systems Functions"; D1282); it can hold no
/// descriptor here: `ERROR_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn SetFileSecurityW(name: GuestPtr<u16>, info: u32, sd: Descriptor) -> u32 {
    let set = || {
        let options = FILE_OPEN_FOR_BACKUP_INTENT | FILE_OPEN_REPARSE_POINT;
        let file = nt::open(name, descriptor::set_access(info), options)?;
        success(ntdll::NtSetSecurityObject(file.handle().into(), info, sd))
    };
    boolean(set().map_err(of_status))
}

// ---------------------------------------------------------------------------
// Tokens.

/// `ThreadImpersonationToken`.
pub(crate) const THREAD_IMPERSONATION_TOKEN: u32 = 5;
/// `TOKEN_INFORMATION_CLASS` and `TOKEN_TYPE`.
const TOKEN_TYPE: u32 = 8;
const TOKEN_RESTRICTED_SIDS: u32 = 11;
const TOKEN_PRIMARY: u32 = 1;
/// `SecurityImpersonation`.
const SECURITY_IMPERSONATION: u32 = 2;

/// `BOOL SetThreadToken(PHANDLE Thread, HANDLE Token)`: NULL `Thread` is the
/// calling one, NULL `Token` ends the impersonation (Learn). A primary token
/// is `ERROR_BAD_TOKEN_TYPE`.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadToken(thread: GuestPtr<Handle>, token: Handle) -> u32 {
    let thread = if thread.is_null() { CURRENT_THREAD } else { thread.read() };
    boolean(check(impersonate(thread, token)))
}

/// `thread` acts as `token` from now on, or as itself for NULL.
fn impersonate(thread: Handle, token: Handle) -> NtStatus {
    nt::set_thread_information(thread, THREAD_IMPERSONATION_TOKEN, token)
}

/// `TokenType` of `token`.
fn type_of(token: Handle) -> N<u32> {
    let (mut ty, mut needed) = (0u32, 0);
    let (at, length) = (GuestPtr::of(&mut ty).cast(), size_of::<u32>() as u32);
    success(ntdll::NtQueryInformationToken(token, TOKEN_TYPE, at, length, GuestPtr::of(&mut needed)))?;
    Ok(ty)
}

/// An impersonation token is given to the thread as it is, one below
/// `SecurityImpersonation` too (run 51923981536, D1401). A primary token's handle needs `TOKEN_QUERY` and
/// `TOKEN_DUPLICATE`: the thread gets an impersonation token made of it
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn ImpersonateLoggedOnUser(token: Handle) -> u32 {
    let act = || {
        if type_of(token)? != TOKEN_PRIMARY {
            return success(impersonate(CURRENT_THREAD, token));
        }
        let copy = to_impersonate(token, SECURITY_IMPERSONATION)?;
        success(impersonate(CURRENT_THREAD, copy.handle()))
    };
    boolean(act().map_err(of_status))
}

/// How many restricting SIDs `token` has.
fn restricting(token: Handle) -> N<u32> {
    let mut needed = 0;
    let query = |at, length, needed| ntdll::NtQueryInformationToken(token, TOKEN_RESTRICTED_SIDS, at, length, needed);
    // Another token may have the handle by the second call, with more of them.
    let mut status = query(GuestPtr::null(), 0, GuestPtr::of(&mut needed));
    while status == NtStatus::BUFFER_TOO_SMALL {
        let mut groups =
            zeroed::<Ptr>((needed as usize).div_ceil(size_of::<Ptr>()).max(1)).map_err(|_| NtStatus::NO_MEMORY)?;
        let at = start_of_mut(&mut groups);
        status = query(at.cast(), needed, GuestPtr::of(&mut needed));
        if status.is_success() {
            return Ok(at.cast::<u32>().read());
        }
    }
    Err(if status.is_success() { NtStatus::UNSUCCESSFUL } else { status })
}

/// Does the token have restricting SIDs (`TokenRestrictedSids`)? The answer
/// leaves the last error as it was (run 51923981536, D1401).
#[unsafe(no_mangle)]
pub extern "system" fn IsTokenRestricted(token: Handle) -> u32 {
    or_zero(restricting(token).map(|n| (n != 0).into()).map_err(of_status))
}

/// Learn has no page for this function. That an untrusted token is a
/// sandbox's (`RtlCheckSandboxedToken`) is inferred from its name; no token
/// here is one. FALSE leaves the last error 0, as `IsTokenRestricted`.
#[unsafe(no_mangle)]
pub extern "system" fn IsTokenUntrusted(token: Handle) -> u32 {
    // One that cannot be copied is not trusted, whatever it is (run
    // 52106714478, D1417: a token open for TOKEN_QUERY only).
    const IDENTIFICATION: u32 = 1;
    let untrusted = || {
        // ntdll takes a NULL token for the one in effect.
        if token.is_null() {
            return Err(NtStatus::INVALID_HANDLE);
        }
        match to_impersonate(token, IDENTIFICATION) {
            Ok(copy) => drop(copy),
            Err(NtStatus::ACCESS_DENIED) => return Ok(1),
            Err(status) => return Err(status),
        }
        let mut sandboxed = 0;
        success(ntdll::RtlCheckSandboxedToken(token, GuestPtr::of(&mut sandboxed)))?;
        set_last(Win32::SUCCESS);
        Ok(sandboxed.into())
    };
    or_zero(untrusted().map_err(of_status))
}

/// The calling thread impersonates the client the pipe's server end last
/// read from (`FSCTL_PIPE_IMPERSONATE`).
#[unsafe(no_mangle)]
pub extern "system" fn ImpersonateNamedPipeClient(pipe: FileHandle) -> u32 {
    let (mut iosb, none) = (IoStatusBlock::default(), GuestPtr::null());
    boolean(check(ntdll::NtFsControlFile(
        pipe,
        Handle::NULL,
        FnPtr::null(),
        IoContext::NONE,
        GuestPtr::of(&mut iosb),
        FSCTL_PIPE_IMPERSONATE,
        none,
        0,
        none,
        0,
    )))
}
