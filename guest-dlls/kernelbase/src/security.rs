//! What Notepad++'s sender check needs (D543): read-only process tokens
//! (`OpenProcessToken`, `GetTokenInformation` for `TokenIntegrityLevel`, the
//! two SID readers), which advapi32 forwards here as Windows' does through
//! the API sets, and `QueryFullProcessImageNameW`; D798 item 5: the
//! privileges' adjustment (`AdjustTokenPrivileges`), `ImpersonateSelf` and
//! `RevertToSelf`, and `QueryFullProcessImageNameA`.

use nt_types::NtStatus;
use nt_types::abi::{AccessAllowedAce, Acl, Luid, Plain, SecurityDescriptor, UnicodeString};
use nt_types::file::access::{ACCESS_SYSTEM_SECURITY, READ_CONTROL};
use nt_types::file::options::{FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_REPARSE_POINT};
use rtl::acl::{self, Part};
use rtl::sid::{self, MAX_SUB_AUTHORITIES, WellKnown};

use crate::answer::*;
use crate::handle::Handle;
use crate::imports::HeapBlock;
use crate::nt::{self, CURRENT_THREAD, Sid, TokenPrivileges, imports as ntdll};
use crate::ptr::{GuestPtr, GuestSlice, start_of_mut};
use crate::secbase::THREAD_IMPERSONATION_TOKEN;
use crate::text::{Char, Text, answer, room_at, touch_room, zeroed};
use crate::tokens::QualityOfService;

pub(crate) const INVALID_SID: Win32 = Win32(1337);
const NOT_ALL_ASSIGNED: Win32 = Win32(1300);
const BAD_IMPERSONATION_LEVEL: Win32 = Win32(1346);

/// `GENERIC_MAPPING`: the specific rights of an object for each generic one.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct GenericMapping {
    pub read: u32,
    pub write: u32,
    pub execute: u32,
    pub all: u32,
}

/// `LUID_AND_ATTRIBUTES`; of the `LUID` the low half is first.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct LuidAndAttributes {
    pub luid: [u32; 2],
    pub attributes: u32,
}

/// `PRIVILEGE_SET`, which the SDK too declares with one privilege.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct PrivilegeSet {
    pub count: u32,
    pub control: u32,
    pub first: LuidAndAttributes,
}

/// `CLAIM_SECURITY_ATTRIBUTES_INFORMATION`, which only ntdll looks into.
pub enum ClaimAttributes {}

/// `SID_IDENTIFIER_AUTHORITY`.
pub type Authority = [u8; 6];

/// The most bytes that a valid SID has.
const SID_MOST: usize = sid::length(MAX_SUB_AUTHORITIES);

/// A valid SID of the program's, read once: what becomes of the program's
/// changes neither its bytes here nor how many they are.
pub(crate) struct SidCopy {
    bytes: [u8; SID_MOST],
    length: usize,
}

impl SidCopy {
    /// The SID at `at`, when its head is valid (D794). NULL is none (run B28).
    pub fn read(at: GuestPtr<Sid>) -> Option<SidCopy> {
        if at.is_null() {
            return None;
        }
        let (head, mut bytes) = (head_of(at), [0; SID_MOST]);
        if !sid::valid_header(&head) {
            return None;
        }
        let length = sid::length(head[1]);
        bytes[..head.len()].copy_from_slice(&head);
        GuestSlice::new(at.cast::<u8>().add(head.len()), length - head.len()).read_into(&mut bytes[head.len()..length]);
        Some(SidCopy { bytes, length })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

/// The revision, the count and the authority of the SID at `at`.
fn head_of(at: GuestPtr<Sid>) -> [u8; 8] {
    let mut head = [0; 8];
    GuestSlice::new(at.cast::<u8>(), head.len()).read_into(&mut head);
    head
}

/// The `BOOL` of an adjustment, whose last error says whether all of it was done
/// (Learn).
pub(crate) fn assigned(status: NtStatus) -> u32 {
    if status == NtStatus::NOT_ALL_ASSIGNED {
        set_last(NOT_ALL_ASSIGNED);
        return 1;
    }
    boolean(check(status).map(|()| set_last(Win32::SUCCESS)))
}

/// Store the verdict of an access check at `to`; why it denies is the last error.
pub(crate) fn verdict(verdict: NtStatus, to: GuestPtr<u32>) {
    to.write(boolean(check(verdict)));
}

/// OpenProcessToken (D543): through `NtOpenProcessToken`; only query rights
/// are granted.
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcessToken(process: Handle, access: u32, token: GuestPtr<Handle>) -> u32 {
    boolean(check(ntdll::NtOpenProcessToken(process, access, token)))
}

/// GetTokenInformation (D543): `TokenIntegrityLevel` only; a buffer too
/// small is ERROR_INSUFFICIENT_BUFFER with the size in `ReturnLength`, any
/// other class ERROR_CALL_NOT_IMPLEMENTED.
#[unsafe(no_mangle)]
pub extern "system" fn GetTokenInformation(
    token: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    boolean(match ntdll::NtQueryInformationToken(token, class, info, length, needed) {
        NtStatus::NOT_IMPLEMENTED => Err(Win32::CALL_NOT_IMPLEMENTED),
        status => check(status),
    })
}

/// GetSidSubAuthority: the address of the SID's sub-authority `n`, not
/// checked against its count (as on Windows); the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthority(sid: GuestPtr<Sid>, n: u32) -> GuestPtr<u32> {
    set_last(Win32::SUCCESS);
    sid.cast::<u32>().add(2).add(n as usize)
}

/// GetSidSubAuthorityCount: the address of the SID's sub-authority count;
/// the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthorityCount(sid: GuestPtr<Sid>) -> GuestPtr<u8> {
    set_last(Win32::SUCCESS);
    sid.cast::<u8>().add(1)
}

/// `BOOL EqualSid(PSID pSid1, PSID pSid2)` (D794): TRUE when they are equal
/// byte for byte, valid or not; the last error is 0 (run B28).
#[unsafe(no_mangle)]
pub extern "system" fn EqualSid(a: GuestPtr<Sid>, b: GuestPtr<Sid>) -> u32 {
    // The revision and the count, read once; `b` is as long as `a` when they are the same.
    let head = a.cast::<u16>().read();
    let parts = |of: GuestPtr<Sid>| GuestSlice::new(of.cast::<u32>(), sid::length((head >> 8) as u8) / 4);
    let same = b.cast::<u16>().read() == head && parts(a).iter().eq(parts(b).iter());
    set_last(Win32::SUCCESS);
    same.into()
}

/// `DWORD GetLengthSid(PSID pSid)` (D794): `8 + 4 * SubAuthorityCount`,
/// not checked (Learn: the SID must be valid).
#[unsafe(no_mangle)]
pub extern "system" fn GetLengthSid(sid: GuestPtr<Sid>) -> u32 {
    let count = sid.cast::<u8>().add(1).read();
    set_last(Win32::SUCCESS);
    sid::length(count) as u32
}

/// `BOOL IsValidSid(PSID pSid)` (D794): revision 1 and at most 15
/// sub-authorities; else, and for NULL, `ERROR_INVALID_SID` (run B28).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidSid(sid: GuestPtr<Sid>) -> u32 {
    let valid = !sid.is_null() && sid::valid_header(&head_of(sid));
    boolean(if valid { Ok(()) } else { Err(INVALID_SID) })
}

/// `BOOL CopySid(DWORD nDestinationSidLength, PSID pDestinationSid, PSID
/// pSourceSid)` (D802, D806): the source's `GetLengthSid` bytes, when they
/// fit (Learn: `ERROR_INSUFFICIENT_BUFFER` otherwise). The source is not
/// checked: native run 48735496584 copied a SID of revision 9 with TRUE
/// and last error 0 (D806).
#[unsafe(no_mangle)]
pub extern "system" fn CopySid(length: u32, to: GuestPtr<Sid>, from: GuestPtr<Sid>) -> u32 {
    // The count is read once: the copy is of as many bytes as were found to fit.
    let count = from.cast::<u8>().add(1).read();
    let n = sid::length(count);
    if (length as usize) < n {
        return boolean(Err(Win32::INSUFFICIENT_BUFFER));
    }
    let mut own = [0; sid::length(u8::MAX)];
    GuestSlice::new(from.cast::<u8>(), n).read_into(&mut own[..n]);
    own[1] = count;
    GuestSlice::new(to.cast::<u8>(), n).copy_from(&own[..n]);
    1
}

/// `BOOL CreateWellKnownSid(WELL_KNOWN_SID_TYPE WellKnownSidType, PSID
/// DomainSid, PSID pSid, DWORD *cbSid)` (D802): the SID of a
/// `WELL_KNOWN_SID_TYPE` (`rtl::sid::well_known`). A domain's account
/// (`WinAccountAdministratorSid` …) takes its RID after `DomainSid`'s
/// sub-authorities. With a NULL `DomainSid` such a type is
/// `ERROR_INVALID_PARAMETER`, as native run 48735496584 showed for types
/// 38 to 50 (D806), though Learn says NULL means the local computer. A
/// `*cbSid` too small is `ERROR_INSUFFICIENT_BUFFER` with the size needed
/// in `*cbSid` (Learn); a NULL `pSid` with room is
/// `ERROR_INVALID_PARAMETER`, the size written (observed, D806). An
/// unknown type, a NULL `cbSid` and a `DomainSid` that is not valid are
/// `ERROR_INVALID_PARAMETER` (inferred for the last two).
#[unsafe(no_mangle)]
pub extern "system" fn CreateWellKnownSid(
    ty: u32,
    domain: GuestPtr<Sid>,
    sid: GuestPtr<Sid>,
    size: GuestPtr<u32>,
) -> u32 {
    boolean(create_well_known(ty, domain, sid, size))
}

fn create_well_known(ty: u32, domain: GuestPtr<Sid>, to: GuestPtr<Sid>, size: GuestPtr<u32>) -> R<()> {
    given(size)?;
    let known = sid::well_known(ty).ok_or(Win32::INVALID_PARAMETER)?;
    let domain = match known {
        // One that is not needed must still be valid (run B28).
        WellKnown::Fixed(..) if domain.is_null() || SidCopy::read(domain).is_some() => None,
        WellKnown::Fixed(..) => return Err(Win32::INVALID_PARAMETER),
        // No domain: refused, as Windows did (D806).
        WellKnown::Domain(_) => {
            let domain = SidCopy::read(given(domain)?).ok_or(Win32::INVALID_PARAMETER)?;
            Some(sid::decode(domain.bytes()).ok_or(Win32::INVALID_PARAMETER)?)
        }
    };
    let parts = domain.as_ref().map(|(authority, subs, count)| (*authority, &subs[..*count]));
    let (bytes, length) = sid::well_known_sid(known, parts).ok_or(Win32::INVALID_PARAMETER)?;
    let room = size.read();
    size.write(length as u32);
    if (room as usize) < length {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    GuestSlice::new(given(to)?.cast(), length).copy_from(&bytes[..length]);
    Ok(())
}

/// The path of the main image of `process`, as `GetModuleFileNameW(0)` gives
/// it in that process (D543).
pub(crate) fn image_name(process: Handle) -> R<Text> {
    use nt_types::memory::PROCESS_IMAGE_FILE_NAME_WIN32 as CLASS;
    // A `UNICODE_STRING`, its text after it in the block.
    let mut need = 0;
    let to = GuestPtr::of(&mut need);
    match ntdll::NtQueryInformationProcess(process, CLASS, GuestPtr::null(), 0, to) {
        NtStatus::INFO_LENGTH_MISMATCH => {}
        status => return Err(of_status(if status.is_success() { NtStatus::UNSUCCESSFUL } else { status })),
    }
    let mut block = zeroed::<u64>((need as usize).div_ceil(8))?;
    let at = start_of_mut(&mut block).cast::<u8>();
    check(ntdll::NtQueryInformationProcess(process, CLASS, at, need, GuestPtr::null()))?;
    let name = at.cast::<UnicodeString>().read();
    Text::counted(GuestSlice::<u16>::new(name.buffer.into(), usize::from(name.length) / 2))
}

fn full_image_name<T: Char>(process: Handle, flags: u32, out: GuestPtr<T>, size: GuestPtr<u32>) -> R<()> {
    if flags != 0 || size.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let room = room_at(out, size.read());
    touch_room(room);
    let name = image_name(process)?;
    match answer(name.units(), room)? {
        n if n as usize > room.len() => Err(Win32::INSUFFICIENT_BUFFER),
        n => {
            size.write(n);
            Ok(())
        }
    }
}

/// QueryFullProcessImageNameW (D543): the main image's path, as
/// `GetModuleFileNameW(0)` gives it in that process, through
/// `NtQueryInformationProcess(ProcessImageFileNameWin32)`. Flags 0 only
/// (`PROCESS_NAME_NATIVE` is ERROR_INVALID_PARAMETER); a buffer too small
/// for the path and its NUL is ERROR_INSUFFICIENT_BUFFER; `*size` becomes
/// the length without the NUL.
#[unsafe(no_mangle)]
pub extern "system" fn QueryFullProcessImageNameW(
    process: Handle,
    flags: u32,
    out: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> u32 {
    boolean(full_image_name(process, flags, out, size))
}

/// `BOOL QueryFullProcessImageNameA(HANDLE hProcess, DWORD dwFlags, LPSTR
/// lpExeName, PDWORD lpdwSize)` (D798 item 4): the W form's name in the
/// ANSI code page (D314), with the W form's rules counted in bytes: a
/// buffer shorter than the name and its NUL is `ERROR_INSUFFICIENT_BUFFER`
/// (Learn: `lpdwSize` is the buffer's size in characters on input, the
/// characters written without the NUL on success).
#[unsafe(no_mangle)]
pub extern "system" fn QueryFullProcessImageNameA(
    process: Handle,
    flags: u32,
    out: GuestPtr<u8>,
    size: GuestPtr<u32>,
) -> u32 {
    boolean(full_image_name(process, flags, out, size))
}

// ---------------------------------------------------------------------------
// Privileges and impersonation (D798 item 5).

/// `SecurityDelegation`, the last `SECURITY_IMPERSONATION_LEVEL`.
const SECURITY_DELEGATION: u32 = 3;

/// `BOOL AdjustTokenPrivileges(HANDLE TokenHandle, BOOL
/// DisableAllPrivileges, PTOKEN_PRIVILEGES NewState, DWORD BufferLength,
/// PTOKEN_PRIVILEGES PreviousState, PDWORD ReturnLength)` (D798 item 5):
/// `NtAdjustPrivilegesToken`; its `STATUS_NOT_ALL_ASSIGNED` is TRUE with
/// `ERROR_NOT_ALL_ASSIGNED`, a full success TRUE with `ERROR_SUCCESS`
/// (Learn), a failure FALSE with the status's error.
#[unsafe(no_mangle)]
pub extern "system" fn AdjustTokenPrivileges(
    token: Handle,
    disable_all: u32,
    new: GuestPtr<TokenPrivileges>,
    length: u32,
    previous: GuestPtr<TokenPrivileges>,
    needed: GuestPtr<u32>,
) -> u32 {
    assigned(ntdll::NtAdjustPrivilegesToken(token, (disable_all != 0).into(), new, length, previous, needed))
}

/// `BOOL ImpersonateSelf(SECURITY_IMPERSONATION_LEVEL ImpersonationLevel)`
/// (D798 item 5, D909): the calling thread gets an impersonation token of
/// the process's identity at `level`, through `NtImpersonateThread` of the
/// thread by itself (Windows duplicates the process token and sets it on
/// the thread; the result is the same token, inferred). A level outside
/// `SecurityAnonymous` to `SecurityDelegation` is
/// `ERROR_BAD_IMPERSONATION_LEVEL` (inferred). Not applied (`limit
/// impersonation-privileges`): privileges adjusted for the thread alone.
#[unsafe(no_mangle)]
pub extern "system" fn ImpersonateSelf(level: u32) -> u32 {
    if level > SECURITY_DELEGATION {
        return boolean(Err(BAD_IMPERSONATION_LEVEL));
    }
    let mut qos = QualityOfService::new(level);
    boolean(check(ntdll::NtImpersonateThread(CURRENT_THREAD, CURRENT_THREAD, GuestPtr::of(&mut qos))))
}

/// `BOOL RevertToSelf(void)` (D798 item 5, D909): the calling thread's
/// impersonation token is removed (`ThreadImpersonationToken` set to
/// NULL); a thread with none stays so and the call is TRUE (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RevertToSelf() -> u32 {
    boolean(check(nt::set_thread_information(CURRENT_THREAD, THREAD_IMPERSONATION_TOKEN, Handle::NULL)))
}

/// `BOOL OpenThreadToken(HANDLE ThreadHandle, DWORD DesiredAccess, BOOL
/// OpenAsSelf, PHANDLE TokenHandle)` (D909): `NtOpenThreadToken`. A thread
/// that is not impersonating has no token: `ERROR_NO_TOKEN` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn OpenThreadToken(thread: Handle, access: u32, as_self: u32, token: GuestPtr<Handle>) -> u32 {
    boolean(check(ntdll::NtOpenThreadToken(thread, access, (as_self != 0).into(), token)))
}

/// `BOOL AccessCheck(PSECURITY_DESCRIPTOR pSecurityDescriptor, HANDLE
/// ClientToken, DWORD DesiredAccess, PGENERIC_MAPPING GenericMapping,
/// PPRIVILEGE_SET PrivilegeSet, LPDWORD PrivilegeSetLength, LPDWORD
/// GrantedAccess, LPBOOL AccessStatus)` (D909): `NtAccessCheck`. A call
/// that fails is FALSE with its error (`ERROR_NO_IMPERSONATION_TOKEN` for a
/// primary token, Learn); a check that denies is TRUE with
/// `*AccessStatus` FALSE and the denial's error as the last error (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn AccessCheck(
    sd: GuestPtr<SecurityDescriptor>,
    token: Handle,
    desired: u32,
    mapping: GuestPtr<GenericMapping>,
    privileges: GuestPtr<PrivilegeSet>,
    length: GuestPtr<u32>,
    granted: GuestPtr<u32>,
    to: GuestPtr<u32>,
) -> u32 {
    let mut answer = NtStatus::SUCCESS;
    let at = GuestPtr::of(&mut answer);
    let status = ntdll::NtAccessCheck(sd, token, desired, mapping, privileges, length, granted, at);
    boolean(check(status).map(|()| verdict(answer, to)))
}

/// `BOOL GetFileSecurityW(LPCWSTR lpFileName, SECURITY_INFORMATION
/// RequestedInformation, PSECURITY_DESCRIPTOR pSecurityDescriptor, DWORD
/// nLength, LPDWORD lpnLengthNeeded)` (D909): the file or directory opened
/// with `READ_CONTROL` (and `ACCESS_SYSTEM_SECURITY` for the SACL), then
/// `NtQuerySecurityObject` (D844), self-relative. A buffer too short is
/// `ERROR_INSUFFICIENT_BUFFER` with the size in `*lpnLengthNeeded` (Learn).
/// A symbolic link's own descriptor is read (Learn, "Symbolic Link Effects
/// on File Systems Functions"; D1282): the one it inherits, as it can hold
/// none.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileSecurityW(
    name: GuestPtr<u16>,
    info: u32,
    sd: GuestPtr<SecurityDescriptor>,
    length: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    /// `SACL_SECURITY_INFORMATION`.
    const SACL: u32 = 8;
    let mut access = 0;
    if info & !SACL != 0 {
        access |= READ_CONTROL;
    }
    if info & SACL != 0 {
        access |= ACCESS_SYSTEM_SECURITY;
    }
    let get = || {
        let file = nt::open(name, access, FILE_OPEN_FOR_BACKUP_INTENT | FILE_OPEN_REPARSE_POINT)?;
        success(ntdll::NtQuerySecurityObject(file.handle().into(), info, sd, length, needed))
    };
    boolean(get().map_err(of_status))
}

// ---------------------------------------------------------------------------
// SIDs and token membership (M9 Task 46 step 2, D738 item 12): what
// Notepad++'s administrator check calls.

/// `BOOL AllocateLocallyUniqueId(PLUID Luid)` (D764):
/// `NtAllocateLocallyUniqueId`, its status as the last error.
#[unsafe(no_mangle)]
pub extern "system" fn AllocateLocallyUniqueId(luid: GuestPtr<Luid>) -> u32 {
    boolean(check(ntdll::NtAllocateLocallyUniqueId(luid)))
}

/// `BOOL AllocateAndInitializeSid(PSID_IDENTIFIER_AUTHORITY
/// pIdentifierAuthority, BYTE nSubAuthorityCount, DWORD nSubAuthority0, ...,
/// DWORD nSubAuthority7, PSID *pSid)` (D738 item 12): a SID of
/// `nSubAuthorityCount` sub-authorities in a process-heap block, freed by
/// `FreeSid` (Learn). More than 8 is `ERROR_INVALID_SID` (inferred: the
/// status `RtlAllocateAndInitializeSid` gives); no memory is
/// `ERROR_NOT_ENOUGH_MEMORY`. A bad pointer faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn AllocateAndInitializeSid(
    authority: GuestPtr<Authority>,
    count: u8,
    s0: u32,
    s1: u32,
    s2: u32,
    s3: u32,
    s4: u32,
    s5: u32,
    s6: u32,
    s7: u32,
    out: GuestPtr<GuestPtr<Sid>>,
) -> u32 {
    if count > sid::MAX_ALLOCATE_SUB_AUTHORITIES {
        return boolean(Err(INVALID_SID));
    }
    let subs = [s0, s1, s2, s3, s4, s5, s6, s7];
    let (bytes, length) = sid::encode(authority.read(), &subs[..usize::from(count)]);
    // A place that is not there faults while there is no block to lose.
    out.probe_write();
    let block = HeapBlock::from_bytes(&bytes[..length]).ok_or(Win32::NOT_ENOUGH_MEMORY);
    // The caller owns the SID until `FreeSid`.
    boolean(block.map(|block| out.write(GuestPtr::new(block.into_raw())))) // raw-address: guest-common's blocks have no type
}

/// `PVOID FreeSid(PSID pSid)`: frees `AllocateAndInitializeSid`'s block
/// and returns NULL (Learn). A pointer that is not a process-heap block is
/// the heap's error, as for any free (D682); the SID is not handed back.
#[unsafe(no_mangle)]
pub extern "system" fn FreeSid(sid: GuestPtr<Sid>) -> GuestPtr<Sid> {
    drop(HeapBlock::from_raw(sid.addr()));
    GuestPtr::null()
}

/// `BOOL CheckTokenMembership(HANDLE TokenHandle, PSID SidToCheck, PBOOL
/// IsMember)` (D738 item 12, D794, D1300): `CheckTokenMembershipEx` without
/// flags.
#[unsafe(no_mangle)]
pub extern "system" fn CheckTokenMembership(token: Handle, sid: GuestPtr<Sid>, member: GuestPtr<u32>) -> u32 {
    CheckTokenMembershipEx(token, sid, 0, member)
}

/// `BOOL CheckTokenMembershipEx(HANDLE TokenHandle, PSID SidToCheck, DWORD
/// Flags, PBOOL IsMember)` (D1300): `RtlCheckTokenMembershipEx`. NULL is the
/// token in effect. The SID is a member when it is the token's user (D794) or
/// a group enabled in it. A token handle must be an impersonation token's
/// (Learn): `ERROR_NO_IMPERSONATION_TOKEN` for a primary one's (inferred). A
/// SID that is not valid is `ERROR_INVALID_SID`; without a SID or a place for the answer it
/// is `ERROR_INVALID_PARAMETER` (run B28).
#[unsafe(no_mangle)]
pub extern "system" fn CheckTokenMembershipEx(
    token: Handle,
    sid: GuestPtr<Sid>,
    flags: u32,
    member: GuestPtr<u32>,
) -> u32 {
    if sid.is_null() || member.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let mut is = 0;
    let status = ntdll::RtlCheckTokenMembershipEx(token, sid, flags, GuestPtr::of(&mut is));
    boolean(check(status).map(|()| member.write(is.into())))
}

// ---------------------------------------------------------------------------
// Absolute security descriptors and ACLs built in place (M11, D880): what
// a third-party DLL's local server and the Agility SDK's d3dconfig build before
// they create an object. advapi32 forwards these here, as Windows' does
// through `api-ms-win-security-base-l1` (native run 49113584341: kernelbase
// has them as code). The decisions are `rtl::acl`'s; a bad pointer faults
// (inferred).

/// The error of a rule that `rtl` has refused.
fn refused(e: acl::Error) -> Win32 {
    Win32(e.win32())
}

/// `BOOL InitializeSecurityDescriptor(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, DWORD dwRevision)` (Learn): an absolute descriptor
/// with no parts.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeSecurityDescriptor(sd: GuestPtr<SecurityDescriptor>, revision: u32) -> u32 {
    boolean(acl::init_security_descriptor(revision).map(|new| sd.write(new)).map_err(refused))
}

/// One part of the absolute descriptor at `sd` set (`rtl::acl::set_part`) to what is
/// at `to`.
fn set_sd_part<T>(sd: GuestPtr<SecurityDescriptor>, part: Part, to: GuestPtr<T>, defaulted: u32) -> u32 {
    boolean(acl::set_part(sd.read(), part, to.addr(), defaulted != 0).map(|new| sd.write(new)).map_err(refused))
}

/// `BOOL SetSecurityDescriptorDacl(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, BOOL bDaclPresent, PACL pDacl, BOOL
/// bDaclDefaulted)` (Learn): `bDaclPresent` FALSE clears
/// `SE_DACL_PRESENT` and ignores the other two.
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityDescriptorDacl(
    sd: GuestPtr<SecurityDescriptor>,
    present: u32,
    dacl: GuestPtr<Acl>,
    defaulted: u32,
) -> u32 {
    let part = if present != 0 { Part::Dacl } else { Part::NoDacl };
    set_sd_part(sd, part, dacl, defaulted)
}

/// `BOOL SetSecurityDescriptorOwner(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, PSID pOwner, BOOL bOwnerDefaulted)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityDescriptorOwner(
    sd: GuestPtr<SecurityDescriptor>,
    owner: GuestPtr<Sid>,
    defaulted: u32,
) -> u32 {
    set_sd_part(sd, Part::Owner, owner, defaulted)
}

/// `BOOL SetSecurityDescriptorGroup(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, PSID pGroup, BOOL bGroupDefaulted)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityDescriptorGroup(
    sd: GuestPtr<SecurityDescriptor>,
    group: GuestPtr<Sid>,
    defaulted: u32,
) -> u32 {
    set_sd_part(sd, Part::Group, group, defaulted)
}

/// `BOOL InitializeAcl(PACL pAcl, DWORD nAclLength, DWORD dwAclRevision)`
/// (Learn): the header of an empty ACL; the bytes after it are left as
/// they are.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeAcl(acl: GuestPtr<Acl>, length: u32, revision: u32) -> u32 {
    boolean(acl::init_acl(length, revision).map(|new| acl.write(new)).map_err(refused))
}

/// `BOOL AddAccessAllowedAce(PACL pAcl, DWORD dwAceRevision, DWORD
/// AccessMask, PSID pSid)` (Learn): an allow entry with no inheritance
/// flags after the ACL's entries.
#[unsafe(no_mangle)]
pub extern "system" fn AddAccessAllowedAce(acl: GuestPtr<Acl>, revision: u32, mask: u32, sid: GuestPtr<Sid>) -> u32 {
    boolean(add_allowed(acl, revision, mask, sid))
}

/// The SID and the ACL's head are read once: the entry's size, its bytes and the
/// room for them are of one SID and one ACL, whatever another thread writes there.
fn add_allowed(acl: GuestPtr<Acl>, revision: u32, mask: u32, sid: GuestPtr<Sid>) -> R<()> {
    let sid = SidCopy::read(sid).ok_or(INVALID_SID)?;
    let (mut head, mut start) = ([0; Acl::SIZE], [0; 8]);
    acl.read().write_to(&mut head);
    start.copy_from_slice(&sid.bytes()[..8]);
    let entries = acl.cast::<u8>();
    let byte = |i: usize| head.get(i).copied().unwrap_or_else(|| entries.add(i).read());
    let added = acl::add_allowed(&byte, revision, 0, mask, &start).map_err(refused)?;
    let ace = entries.add(added.offset);
    ace.cast::<AccessAllowedAce>().write(added.ace);
    GuestSlice::new(ace.add(AccessAllowedAce::SIZE), sid.bytes().len()).copy_from(sid.bytes());
    acl.write(added.header);
    Ok(())
}

/// `void MapGenericMask(PDWORD AccessMask, PGENERIC_MAPPING
/// GenericMapping)` (Learn): the generic rights replaced by the specific
/// rights the mapping gives them (`rtl::secdesc::map_generic`).
#[unsafe(no_mangle)]
pub extern "system" fn MapGenericMask(mask: GuestPtr<u32>, mapping: GuestPtr<GenericMapping>) {
    let GenericMapping { read, write, execute, all } = mapping.read();
    mask.write(rtl::secdesc::map_generic(mask.read(), &rtl::secdesc::Mapping { read, write, execute, all }));
}

/// `BOOL AddResourceAttributeAce(PACL pAcl, DWORD dwAceRevision, DWORD
/// AceFlags, DWORD AccessMask, PSID pSid,
/// PCLAIM_SECURITY_ATTRIBUTES_INFORMATION pAttributeInfo, PDWORD
/// pReturnLength)`: `RtlAddResourceAttributeAce` with a last error (D1301).
#[unsafe(no_mangle)]
pub extern "system" fn AddResourceAttributeAce(
    acl: GuestPtr<Acl>,
    revision: u32,
    flags: u32,
    mask: u32,
    sid: GuestPtr<Sid>,
    info: GuestPtr<ClaimAttributes>,
    length: GuestPtr<u32>,
) -> u32 {
    boolean(check(ntdll::RtlAddResourceAttributeAce(acl, revision, flags, mask, sid, info, length)))
}
