//! What Notepad++'s sender check needs (D543): read-only process tokens
//! (`OpenProcessToken`, `GetTokenInformation` for `TokenIntegrityLevel`, the
//! two SID readers), which advapi32 forwards here as Windows' does through
//! the API sets, and `QueryFullProcessImageNameW`; D798 item 5: the
//! privileges' adjustment (`AdjustTokenPrivileges`), `ImpersonateSelf` and
//! `RevertToSelf`, and `QueryFullProcessImageNameA`.

use guest_common::ptr::{self, GuestPtr};
use nt_types::NtStatus;
use nt_types::abi::UnicodeString;

use crate::base::{bool_of, fail};
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

/// `ERROR_CALL_NOT_IMPLEMENTED`: a token class minwine does not answer.
const CALL_NOT_IMPLEMENTED: u32 = 120;

/// OpenProcessToken (D543): through `NtOpenProcessToken`; only query rights
/// are granted.
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcessToken(process: SPtr, access: u32, token: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let token = nt_types::wide(token);
    bool_of(imports::NtOpenProcessToken(process, access, token))
}

/// GetTokenInformation (D543): `TokenIntegrityLevel` only; a buffer too
/// small is ERROR_INSUFFICIENT_BUFFER with the size in `ReturnLength`, any
/// other class ERROR_CALL_NOT_IMPLEMENTED.
#[unsafe(no_mangle)]
pub extern "system" fn GetTokenInformation(token: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let token = nt_types::wide_s(token);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    let s = imports::NtQueryInformationToken(token, class, info, length, ret);
    if s == NtStatus::NOT_IMPLEMENTED.to_raw() {
        return fail(CALL_NOT_IMPLEMENTED);
    }
    bool_of(s)
}

/// GetSidSubAuthority: the address of the SID's sub-authority `n`, not
/// checked against its count (as on Windows); the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthority(sid: Ptr, n: u32) -> u64 {
    let sid = nt_types::wide(sid);
    ptr::set_last_error(0);
    sid + 8 + 4 * u64::from(n)
}

/// GetSidSubAuthorityCount: the address of the SID's sub-authority count;
/// the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthorityCount(sid: Ptr) -> u64 {
    let sid = nt_types::wide(sid);
    ptr::set_last_error(0);
    sid + 1
}

/// The SID at `p` as bytes, when its header is valid (D794).
fn sid_bytes(p: u64, out: &mut [u8; rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES)]) -> Option<usize> {
    let mut header = [0u8; 8];
    ptr::read_bytes_into(GuestPtr::new(p), &mut header);
    if !rtl::sid::valid_header(&header) {
        return None;
    }
    let len = rtl::sid::length(header[1]);
    ptr::read_bytes_into(GuestPtr::new(p), &mut out[..len]);
    Some(len)
}

/// `BOOL EqualSid(PSID pSid1, PSID pSid2)` (D794): TRUE when both are
/// valid and equal byte for byte (Learn); the last error is 0 on an answer
/// and ERROR_INVALID_SID (inferred) when either is not valid.
#[unsafe(no_mangle)]
pub extern "system" fn EqualSid(a: Ptr, b: Ptr) -> u32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    let (mut x, mut y) = (
        [0u8; rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES)],
        [0u8; rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES)],
    );
    let (Some(n), Some(m)) = (sid_bytes(a, &mut x), sid_bytes(b, &mut y)) else {
        return fail(INVALID_SID);
    };
    ptr::set_last_error(0);
    u32::from(x.get(..n) == y.get(..m))
}

/// `DWORD GetLengthSid(PSID pSid)` (D794): `8 + 4 * SubAuthorityCount`,
/// not checked (Learn: the SID must be valid).
#[unsafe(no_mangle)]
pub extern "system" fn GetLengthSid(sid: Ptr) -> u32 {
    let sid = nt_types::wide(sid);
    rtl::sid::length(GuestPtr::<u8>::new(sid + 1).read()) as u32
}

/// `BOOL IsValidSid(PSID pSid)` (D794): revision 1 and at most 15
/// sub-authorities.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidSid(sid: Ptr) -> u32 {
    let sid = nt_types::wide(sid);
    let mut header = [0u8; 8];
    ptr::read_bytes_into(GuestPtr::new(sid), &mut header);
    u32::from(rtl::sid::valid_header(&header))
}

const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const NOT_ENOUGH_MEMORY: u32 = 8;

/// `BOOL CopySid(DWORD nDestinationSidLength, PSID pDestinationSid, PSID
/// pSourceSid)` (D802, D806): the source's `GetLengthSid` bytes, when they
/// fit (Learn: `ERROR_INSUFFICIENT_BUFFER` otherwise). The source is not
/// checked: native run 48735496584 copied a SID of revision 9 with TRUE
/// and last error 0 (D806).
#[unsafe(no_mangle)]
pub extern "system" fn CopySid(length: u32, dst: Ptr, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let n = rtl::sid::length(GuestPtr::<u8>::new(src + 1).read());
    if (length as usize) < n {
        return fail(INSUFFICIENT_BUFFER);
    }
    let (from, to) = (GuestPtr::<u8>::new(src), GuestPtr::<u8>::new(dst));
    for i in 0..n {
        to.add(i).write(from.add(i).read());
    }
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
pub extern "system" fn CreateWellKnownSid(ty: u32, domain: Ptr, sid: Ptr, size: Ptr) -> u32 {
    let domain = nt_types::wide(domain);
    let sid = nt_types::wide(sid);
    let size = nt_types::wide(size);
    use rtl::sid::{MAX_SUB_AUTHORITIES, WellKnown, length};

    if size == 0 {
        return fail(INVALID_PARAMETER);
    }
    let Some(w) = rtl::sid::well_known(ty) else { return fail(INVALID_PARAMETER) };
    let mut d = [0u8; length(MAX_SUB_AUTHORITIES)];
    let domain_len = match w {
        WellKnown::Fixed(..) => 0,
        WellKnown::Domain(_) if domain != 0 => match sid_bytes(domain, &mut d) {
            Some(n) => n,
            None => return fail(INVALID_PARAMETER),
        },
        // No domain: refused, as Windows did (D806).
        WellKnown::Domain(_) => return fail(INVALID_PARAMETER),
    };
    let decoded = if domain_len != 0 {
        match rtl::sid::decode(&d[..domain_len]) {
            Some(v) => Some(v),
            None => return fail(INVALID_PARAMETER),
        }
    } else {
        None
    };
    let parts = decoded.as_ref().map(|(authority, subs, count)| (*authority, &subs[..*count]));
    let Some((bytes, n)) = rtl::sid::well_known_sid(w, parts) else { return fail(INVALID_PARAMETER) };
    let have = GuestPtr::<u32>::new(size).read();
    GuestPtr::<u32>::new(size).write(n as u32);
    if (have as usize) < n {
        return fail(INSUFFICIENT_BUFFER);
    }
    if sid == 0 {
        return fail(INVALID_PARAMETER);
    }
    let out = GuestPtr::<u8>::new(sid);
    for (i, &b) in bytes[..n].iter().enumerate() {
        out.add(i).write(b);
    }
    1
}

/// QueryFullProcessImageNameW (D543): the main image's path, as
/// `GetModuleFileNameW(0)` gives it in that process, through
/// `NtQueryInformationProcess(ProcessImageFileNameWin32)`. Flags 0 only
/// (`PROCESS_NAME_NATIVE` is ERROR_INVALID_PARAMETER); a buffer too small
/// for the path and its NUL is ERROR_INSUFFICIENT_BUFFER; `*size` becomes
/// the length without the NUL.
#[unsafe(no_mangle)]
pub extern "system" fn QueryFullProcessImageNameW(process: SPtr, flags: u32, out: Ptr, size: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    use nt_types::memory::PROCESS_IMAGE_FILE_NAME_WIN32 as CLASS;
    if flags != 0 || size == 0 {
        return fail(INVALID_PARAMETER);
    }
    // The size first: a 0-length query gives it in ReturnLength.
    let mut need = 0u32;
    let s = imports::NtQueryInformationProcess(process, CLASS, 0, 0, ptr::addr_of(&mut need));
    if s != NtStatus::INFO_LENGTH_MISMATCH.to_raw() {
        return bool_of(if NtStatus(s).is_success() { NtStatus::UNSUCCESSFUL.to_raw() } else { s });
    }
    let Some(name) = HeapBlock::new(u64::from(need)) else {
        return fail(NOT_ENOUGH_MEMORY);
    };
    let buf = name.addr();
    let s = imports::NtQueryInformationProcess(process, CLASS, buf, need, 0);
    if !NtStatus(s).is_success() {
        return bool_of(s);
    }
    // A `UNICODE_STRING`, its text after it in the block.
    let name = GuestPtr::<UnicodeString>::new(buf).read();
    let units = u32::from(name.length) / 2;
    let text = name.buffer.addr();
    if units + 1 > ptr::read_u32(size) {
        return fail(INSUFFICIENT_BUFFER);
    }
    let (text, dst) = (GuestPtr::<u16>::new(text), GuestPtr::<u16>::new(out));
    for i in 0..units as usize {
        dst.add(i).write(text.add(i).read());
    }
    dst.add(units as usize).write(0);
    ptr::write_u32(size, units);
    1
}

/// `BOOL QueryFullProcessImageNameA(HANDLE hProcess, DWORD dwFlags, LPSTR
/// lpExeName, PDWORD lpdwSize)` (D798 item 4): the W form's name in the
/// ANSI code page (D314), with the W form's rules counted in bytes: a
/// buffer shorter than the name and its NUL is `ERROR_INSUFFICIENT_BUFFER`
/// (Learn: `lpdwSize` is the buffer's size in characters on input, the
/// characters written without the NUL on success).
#[unsafe(no_mangle)]
pub extern "system" fn QueryFullProcessImageNameA(process: SPtr, flags: u32, out: Ptr, size: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    /// `UNICODE_STRING`'s longest text, in units.
    const MAX_UNITS: u32 = 0x7FFF;
    if flags != 0 || size == 0 {
        return fail(INVALID_PARAMETER);
    }
    let Some(name) = HeapBlock::new(2 * u64::from(MAX_UNITS) + 2) else {
        return fail(NOT_ENOUGH_MEMORY);
    };
    let mut units = MAX_UNITS + 1;
    if QueryFullProcessImageNameW(
        nt_types::narrow(process),
        flags,
        nt_types::narrow(name.addr()),
        nt_types::narrow(ptr::addr_of(&mut units)),
    ) == 0
    {
        return 0;
    }
    let room = GuestPtr::<u32>::new(size);
    let n = crate::base::to_ansi(name.addr(), units as usize, out, room.read() as usize);
    if n > room.read() as usize || out == 0 {
        return fail(INSUFFICIENT_BUFFER);
    }
    room.write(n as u32);
    1
}

// ---------------------------------------------------------------------------
// Privileges and impersonation (D798 item 5).

/// `ERROR_NOT_ALL_ASSIGNED`, `ERROR_BAD_IMPERSONATION_LEVEL`.
const NOT_ALL_ASSIGNED: u32 = 1300;
const BAD_IMPERSONATION_LEVEL: u32 = 1346;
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
    token: SPtr,
    disable_all: u32,
    new_state: Ptr,
    length: u32,
    previous: Ptr,
    ret: Ptr,
) -> u32 {
    let token = nt_types::wide_s(token);
    let new_state = nt_types::wide(new_state);
    let previous = nt_types::wide(previous);
    let ret = nt_types::wide(ret);
    let s = imports::NtAdjustPrivilegesToken(token, u8::from(disable_all != 0), new_state, length, previous, ret);
    if s == NtStatus::NOT_ALL_ASSIGNED.to_raw() {
        ptr::set_last_error(NOT_ALL_ASSIGNED);
        return 1;
    }
    if !NtStatus(s).is_success() {
        return bool_of(s);
    }
    ptr::set_last_error(0);
    1
}

/// `NtCurrentThread()`.
const CURRENT_THREAD: u64 = nt_types::Handle::CURRENT_THREAD.0;
/// `ThreadImpersonationToken`.
const THREAD_IMPERSONATION_TOKEN: u32 = 5;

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
        return fail(BAD_IMPERSONATION_LEVEL);
    }
    // SECURITY_QUALITY_OF_SERVICE: Length, ImpersonationLevel,
    // ContextTrackingMode (SECURITY_STATIC_TRACKING) and EffectiveOnly.
    let mut qos: [u32; 3] = [12, level, 0];
    bool_of(imports::NtImpersonateThread(CURRENT_THREAD, CURRENT_THREAD, ptr::addr_of(&mut qos)))
}

/// `BOOL RevertToSelf(void)` (D798 item 5, D909): the calling thread's
/// impersonation token is removed (`ThreadImpersonationToken` set to
/// NULL); a thread with none stays so and the call is TRUE (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RevertToSelf() -> u32 {
    let mut none = 0u64;
    bool_of(imports::NtSetInformationThread(CURRENT_THREAD, THREAD_IMPERSONATION_TOKEN, ptr::addr_of(&mut none), 8))
}

/// `BOOL OpenThreadToken(HANDLE ThreadHandle, DWORD DesiredAccess, BOOL
/// OpenAsSelf, PHANDLE TokenHandle)` (D909): `NtOpenThreadToken`. A thread
/// that is not impersonating has no token: `ERROR_NO_TOKEN` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn OpenThreadToken(thread: SPtr, access: u32, as_self: u32, token: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let token = nt_types::wide(token);
    bool_of(imports::NtOpenThreadToken(thread, access, u8::from(as_self != 0), token))
}

/// `BOOL AccessCheck(PSECURITY_DESCRIPTOR pSecurityDescriptor, HANDLE
/// ClientToken, DWORD DesiredAccess, PGENERIC_MAPPING GenericMapping,
/// PPRIVILEGE_SET PrivilegeSet, LPDWORD PrivilegeSetLength, LPDWORD
/// GrantedAccess, LPBOOL AccessStatus)` (D909): `NtAccessCheck`. A call
/// that fails is FALSE with its error (`ERROR_NO_IMPERSONATION_TOKEN` for a
/// primary token, Learn); a check that denies is TRUE with
/// `*AccessStatus` FALSE and the denial's error as the last error (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn AccessCheck(
    sd: Ptr,
    token: SPtr,
    desired: u32,
    mapping: Ptr,
    privileges: Ptr,
    length: Ptr,
    granted: Ptr,
    status: Ptr,
) -> u32 {
    let sd = nt_types::wide(sd);
    let token = nt_types::wide_s(token);
    let mapping = nt_types::wide(mapping);
    let privileges = nt_types::wide(privileges);
    let length = nt_types::wide(length);
    let granted = nt_types::wide(granted);
    let status = nt_types::wide(status);
    let mut verdict = 0u32;
    let s =
        imports::NtAccessCheck(sd, token, desired, mapping, privileges, length, granted, ptr::addr_of(&mut verdict));
    if !NtStatus(s).is_success() {
        return bool_of(s);
    }
    if NtStatus(verdict).is_success() {
        ptr::write_u32(status, 1);
    } else {
        ptr::write_u32(status, 0);
        crate::base::nt_error(verdict);
    }
    1
}

/// `BOOL GetFileSecurityW(LPCWSTR lpFileName, SECURITY_INFORMATION
/// RequestedInformation, PSECURITY_DESCRIPTOR pSecurityDescriptor, DWORD
/// nLength, LPDWORD lpnLengthNeeded)` (D909): the file or directory opened
/// with `READ_CONTROL` (and `ACCESS_SYSTEM_SECURITY` for the SACL), then
/// `NtQuerySecurityObject` (D844), self-relative. A buffer too short is
/// `ERROR_INSUFFICIENT_BUFFER` with the size in `*lpnLengthNeeded` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetFileSecurityW(name: Ptr, info: u32, sd: Ptr, length: u32, needed: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let sd = nt_types::wide(sd);
    let needed = nt_types::wide(needed);
    use nt_types::file::access::{ACCESS_SYSTEM_SECURITY, READ_CONTROL};
    /// `SACL_SECURITY_INFORMATION`.
    const SACL: u32 = 8;
    let mut access = 0;
    if info & !SACL != 0 {
        access |= READ_CONTROL;
    }
    if info & SACL != 0 {
        access |= ACCESS_SYSTEM_SECURITY;
    }
    let h = match crate::base::open_dos(name, access, nt_types::file::options::FILE_OPEN_FOR_BACKUP_INTENT) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let s = imports::NtQuerySecurityObject(h, info, sd, length, needed);
    crate::base::close(h);
    bool_of(s)
}

// ---------------------------------------------------------------------------
// SIDs and token membership (M9 Task 46 step 2, D738 item 12): what
// Notepad++'s administrator check calls.

/// `ERROR_INVALID_SID`.
const INVALID_SID: u32 = 1337;
/// `ERROR_NO_IMPERSONATION_TOKEN`.
const NO_IMPERSONATION_TOKEN: u32 = 1309;
/// `TokenIntegrityLevel`, queried only to learn whether a handle is a token.
const TOKEN_INTEGRITY_LEVEL: u32 = 25;
/// `TokenElevation`.
const TOKEN_ELEVATION: u32 = 20;

/// `BOOL AllocateLocallyUniqueId(PLUID Luid)` (D764):
/// `NtAllocateLocallyUniqueId`, its status as the last error.
#[unsafe(no_mangle)]
pub extern "system" fn AllocateLocallyUniqueId(luid: Ptr) -> u32 {
    let luid = nt_types::wide(luid);
    bool_of(imports::NtAllocateLocallyUniqueId(luid))
}

/// `BOOL AllocateAndInitializeSid(PSID_IDENTIFIER_AUTHORITY
/// pIdentifierAuthority, BYTE nSubAuthorityCount, DWORD nSubAuthority0, ...,
/// DWORD nSubAuthority7, PSID *pSid)` (D738 item 12): a SID of
/// `nSubAuthorityCount` sub-authorities in a process-heap block, freed by
/// `FreeSid` (Learn). More than 8 is `ERROR_INVALID_SID` (inferred: the
/// status `RtlAllocateAndInitializeSid` gives); no memory is
/// `ERROR_NOT_ENOUGH_MEMORY`. A bad pointer faults (inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn AllocateAndInitializeSid(
    authority: Ptr,
    count: u8,
    s0: u32,
    s1: u32,
    s2: u32,
    s3: u32,
    s4: u32,
    s5: u32,
    s6: u32,
    s7: u32,
    out: Ptr,
) -> u32 {
    let authority = nt_types::wide(authority);
    let out = nt_types::wide(out);
    use rtl::sid;
    if count > sid::MAX_ALLOCATE_SUB_AUTHORITIES {
        return fail(INVALID_SID);
    }
    let mut auth = [0u8; 6];
    ptr::read_bytes_into(GuestPtr::new(authority), &mut auth);
    let subs = [s0, s1, s2, s3, s4, s5, s6, s7];
    let (bytes, len) = sid::encode(auth, &subs[..usize::from(count)]);
    let Some(block) = HeapBlock::from_bytes(&bytes[..len]) else {
        return fail(NOT_ENOUGH_MEMORY);
    };
    // The caller owns the SID until `FreeSid`.
    ptr::write_ptr(out, block.into_raw());
    1
}

/// `PVOID FreeSid(PSID pSid)`: frees `AllocateAndInitializeSid`'s block
/// and returns NULL (Learn). A pointer that is not a process-heap block is
/// the heap's error, as for any free (D682); the SID is not handed back.
#[unsafe(no_mangle)]
pub extern "system" fn FreeSid(sid: Ptr) -> u64 {
    let sid = nt_types::wide(sid);
    drop(HeapBlock::from_raw(sid));
    0
}

/// `TokenUser`.
const TOKEN_USER: u32 = 1;
/// `TOKEN_QUERY`.
const TOKEN_QUERY: u32 = 0x8;

/// A `TOKEN_USER` with room for its SID after it.
#[repr(C)]
struct TokenUserBuf {
    /// `SID_AND_ATTRIBUTES`: the SID's address and the attributes.
    user: [nt_types::Ptr; 2],
    sid: [u8; rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES)],
}

/// The process token's user SID (D794): the prefix's user, as
/// `NtQueryInformationToken(TokenUser)` gives it.
fn token_user(out: &mut [u8; rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES)]) -> Option<usize> {
    let mut token = 0u64;
    let current = u64::MAX; // NtCurrentProcess()
    if !NtStatus(imports::NtOpenProcessToken(current, TOKEN_QUERY, ptr::addr_of(&mut token))).is_success() {
        return None;
    }
    let mut buf = TokenUserBuf { user: [0; 2], sid: [0; rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES)] };
    let mut need = 0u32;
    let size = size_of::<TokenUserBuf>() as u32;
    let st = imports::NtQueryInformationToken(token, TOKEN_USER, ptr::addr_of(&mut buf), size, ptr::addr_of(&mut need));
    imports::NtClose(token);
    if !NtStatus(st).is_success() {
        return None;
    }
    let mut header = [0u8; 8];
    header.copy_from_slice(buf.sid.first_chunk::<8>()?);
    if !rtl::sid::valid_header(&header) {
        return None;
    }
    *out = buf.sid;
    Some(rtl::sid::length(header[1]))
}

/// The process's token is an elevated one (`TokenElevation`, D1138).
fn elevated() -> bool {
    let mut token = 0u64;
    if !NtStatus(imports::NtOpenProcessToken(u64::MAX, TOKEN_QUERY, ptr::addr_of(&mut token))).is_success() {
        return false;
    }
    let (mut yes, mut need) = (0u32, 0u32);
    let size = size_of::<u32>() as u32;
    let st =
        imports::NtQueryInformationToken(token, TOKEN_ELEVATION, ptr::addr_of(&mut yes), size, ptr::addr_of(&mut need));
    imports::NtClose(token);
    NtStatus(st).is_success() && yes != 0
}

/// `BOOL CheckTokenMembership(HANDLE TokenHandle, PSID SidToCheck, PBOOL
/// IsMember)` (D738 item 12, D794). NULL is the calling thread's token, a
/// copy of the process's primary token (minwine has no impersonation): the
/// SID is a member when it is the token's user (D794: Windows' membership
/// check counts the user SID, Learn's `CheckTokenMembership` "enabled in
/// the token") or one of the groups the token has enabled
/// (`rtl::sid::ENABLED_GROUPS`, inferred; Administrators too when the
/// process is elevated, D1138). A token handle must be an
/// impersonation token (Learn); every minwine token is a primary one, so it
/// is `ERROR_NO_IMPERSONATION_TOKEN` (inferred), and a handle that is not
/// a token is the query's error. A SID that is not valid is
/// `ERROR_INVALID_SID` (inferred). A bad pointer faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CheckTokenMembership(token: SPtr, sid: Ptr, member: Ptr) -> u32 {
    let token = nt_types::wide_s(token);
    let sid = nt_types::wide(sid);
    let member = nt_types::wide(member);
    use rtl::sid as s;
    if token != 0 {
        let mut need = 0u32;
        let st = imports::NtQueryInformationToken(token, TOKEN_INTEGRITY_LEVEL, 0, 0, ptr::addr_of(&mut need));
        let st = NtStatus(st);
        if st == NtStatus::BUFFER_TOO_SMALL || st == NtStatus::ACCESS_DENIED || st.is_success() {
            return fail(NO_IMPERSONATION_TOKEN);
        }
        return bool_of(st.to_raw());
    }
    let mut header = [0u8; 8];
    ptr::read_bytes_into(GuestPtr::new(sid), &mut header);
    if !s::valid_header(&header) {
        return fail(INVALID_SID);
    }
    let len = s::length(header[1]);
    let mut bytes = [0u8; s::length(s::MAX_SUB_AUTHORITIES)];
    ptr::read_bytes_into(GuestPtr::new(sid), &mut bytes[..len]);
    let mut user = [0u8; s::length(s::MAX_SUB_AUTHORITIES)];
    let is_user = token_user(&mut user).is_some_and(|n| user.get(..n) == bytes.get(..len));
    ptr::write_u32(member, u32::from(is_user || s::is_enabled_group(&bytes[..len], elevated())));
    1
}

// ---------------------------------------------------------------------------
// Absolute security descriptors and ACLs built in place (M11, D880): what
// a third-party DLL's local server and the Agility SDK's d3dconfig build before
// they create an object. advapi32 forwards these here, as Windows' does
// through `api-ms-win-security-base-l1` (native run 49113584341: kernelbase
// has them as code). The decisions are `rtl::acl`'s; a bad pointer faults
// (inferred).

use nt_types::abi::{AccessAllowedAce, Plain, SecurityDescriptor, SecurityDescriptorRelative};
use rtl::acl::{self, Part};

/// `BOOL InitializeSecurityDescriptor(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, DWORD dwRevision)` (Learn): an absolute descriptor
/// with no parts.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeSecurityDescriptor(sd: Ptr, revision: u32) -> u32 {
    let sd = nt_types::wide(sd);
    match acl::init_security_descriptor(revision) {
        Ok(v) => {
            GuestPtr::<SecurityDescriptor>::new(sd).write(v);
            1
        }
        Err(e) => fail(e.win32()),
    }
}

/// One part of the absolute descriptor at `sd` set (`rtl::acl::set_part`).
fn set_sd_part(sd: u64, part: Part, value: u64, defaulted: u32) -> u32 {
    let p = GuestPtr::<SecurityDescriptor>::new(sd);
    match acl::set_part(p.read(), part, value, defaulted != 0) {
        Ok(v) => {
            p.write(v);
            1
        }
        Err(e) => fail(e.win32()),
    }
}

/// `BOOL SetSecurityDescriptorDacl(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, BOOL bDaclPresent, PACL pDacl, BOOL
/// bDaclDefaulted)` (Learn): `bDaclPresent` FALSE clears
/// `SE_DACL_PRESENT` and ignores the other two.
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityDescriptorDacl(sd: Ptr, present: u32, dacl: Ptr, defaulted: u32) -> u32 {
    let sd = nt_types::wide(sd);
    let dacl = nt_types::wide(dacl);
    let part = if present != 0 { Part::Dacl } else { Part::NoDacl };
    set_sd_part(sd, part, dacl, defaulted)
}

/// `BOOL SetSecurityDescriptorOwner(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, PSID pOwner, BOOL bOwnerDefaulted)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityDescriptorOwner(sd: Ptr, owner: Ptr, defaulted: u32) -> u32 {
    let sd = nt_types::wide(sd);
    let owner = nt_types::wide(owner);
    set_sd_part(sd, Part::Owner, owner, defaulted)
}

/// `BOOL SetSecurityDescriptorGroup(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, PSID pGroup, BOOL bGroupDefaulted)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetSecurityDescriptorGroup(sd: Ptr, group: Ptr, defaulted: u32) -> u32 {
    let sd = nt_types::wide(sd);
    let group = nt_types::wide(group);
    set_sd_part(sd, Part::Group, group, defaulted)
}

/// `BOOL IsValidSecurityDescriptor(PSECURITY_DESCRIPTOR
/// pSecurityDescriptor)` (Learn, D1198), of an absolute or a self-relative
/// descriptor (`rtl::acl::valid_descriptor`). NULL is FALSE (inferred);
/// Learn gives no extended error information.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidSecurityDescriptor(sd: Ptr) -> u32 {
    let sd = nt_types::wide(sd);
    if sd == 0 {
        return 0;
    }
    let head = GuestPtr::<SecurityDescriptorRelative>::new(sd).read();
    let (owner, group, sacl, dacl) = if head.control & acl::SE_SELF_RELATIVE != 0 {
        let at = |o: u32| if o == 0 { 0 } else { sd + u64::from(o) };
        (at(head.owner), at(head.group), at(head.sacl), at(head.dacl))
    } else {
        let abs = GuestPtr::<SecurityDescriptor>::new(sd).read();
        let at = nt_types::wide;
        (at(abs.owner), at(abs.group), at(abs.sacl), at(abs.dacl))
    };
    let sid = |p: u64| {
        (p != 0).then(|| {
            let mut header = [0u8; 8];
            ptr::read_bytes_into(GuestPtr::new(p), &mut header);
            header
        })
    };
    let read_sacl = |i: usize| GuestPtr::<u8>::new(sacl).add(i).read();
    let read_dacl = |i: usize| GuestPtr::<u8>::new(dacl).add(i).read();
    let present = |bit: u16, p: u64| head.control & bit != 0 && p != 0;
    let parts = acl::Parts {
        owner: sid(owner),
        group: sid(group),
        sacl: if present(rtl::secdesc::SE_SACL_PRESENT, sacl) {
            Some(rtl::secdesc::Acl { at: &read_sacl })
        } else {
            None
        },
        dacl: if present(acl::SE_DACL_PRESENT, dacl) { Some(rtl::secdesc::Acl { at: &read_dacl }) } else { None },
    };
    u32::from(acl::valid_descriptor(head.revision, &parts))
}

/// Write the 8-byte `ACL` or `ACCESS_ALLOWED_ACE` head `v` at `at`.
fn put<T: Plain>(at: u64, v: &T) {
    let mut b = [0u8; 8];
    v.write_to(&mut b);
    ptr::write_bytes(GuestPtr::new(at), &b[..T::SIZE]);
}

/// `BOOL InitializeAcl(PACL pAcl, DWORD nAclLength, DWORD dwAclRevision)`
/// (Learn): the header of an empty ACL; the bytes after it are left as
/// they are.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeAcl(p: Ptr, len: u32, revision: u32) -> u32 {
    let p = nt_types::wide(p);
    match acl::init_acl(len, revision) {
        Ok(h) => {
            put(p, &h);
            1
        }
        Err(e) => fail(e.win32()),
    }
}

/// `BOOL AddAccessAllowedAce(PACL pAcl, DWORD dwAceRevision, DWORD
/// AccessMask, PSID pSid)` (Learn): an allow entry with no inheritance
/// flags after the ACL's entries.
#[unsafe(no_mangle)]
pub extern "system" fn AddAccessAllowedAce(p: Ptr, revision: u32, mask: u32, sid: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let sid = nt_types::wide(sid);
    let mut header = [0u8; 8];
    ptr::read_bytes_into(GuestPtr::new(sid), &mut header);
    let bytes = GuestPtr::<u8>::new(p);
    let read = |i: usize| bytes.add(i).read();
    let added = match acl::add_allowed(&read, revision, 0, mask, &header) {
        Ok(a) => a,
        Err(e) => return fail(e.win32()),
    };
    put(p + added.offset as u64, &added.ace);
    let len = rtl::sid::length(header[1]);
    let (from, to) = (GuestPtr::<u8>::new(sid), bytes.add(added.offset + AccessAllowedAce::SIZE));
    for i in 0..len {
        to.add(i).write(from.add(i).read());
    }
    put(p, &added.header);
    1
}

/// `void MapGenericMask(PDWORD AccessMask, PGENERIC_MAPPING
/// GenericMapping)` (Learn): the generic rights replaced by the specific
/// rights the mapping gives them (`rtl::secdesc::map_generic`).
#[unsafe(no_mangle)]
pub extern "system" fn MapGenericMask(mask: Ptr, mapping: Ptr) {
    let mask = nt_types::wide(mask);
    let mapping = nt_types::wide(mapping);
    let m = GuestPtr::<u32>::new(mapping);
    let mapping = rtl::secdesc::Mapping {
        read: m.read(),
        write: m.add(1).read(),
        execute: m.add(2).read(),
        all: m.add(3).read(),
    };
    let p = GuestPtr::<u32>::new(mask);
    p.write(rtl::secdesc::map_generic(p.read(), &mapping));
}
