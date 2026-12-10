//! What Notepad++'s sender check needs (D543): read-only process tokens
//! (`OpenProcessToken`, `GetTokenInformation` for `TokenIntegrityLevel`, the
//! two SID readers), which advapi32 forwards here as Windows' does through
//! the API sets, and `QueryFullProcessImageNameW`.

use guest_common::ptr::{self, GuestPtr};
use nt_types::NtStatus;
use nt_types::abi::UnicodeString;

use crate::base::{bool_of, fail};
use crate::imports::{self, HeapBlock};

/// `ERROR_CALL_NOT_IMPLEMENTED`: a token class minwine does not answer.
const CALL_NOT_IMPLEMENTED: u32 = 120;

/// OpenProcessToken (D543): through `NtOpenProcessToken`; only query rights
/// are granted.
#[unsafe(no_mangle)]
pub extern "system" fn OpenProcessToken(process: u64, access: u32, token: u64) -> u32 {
    bool_of(imports::NtOpenProcessToken(process, access, token))
}

/// GetTokenInformation (D543): `TokenIntegrityLevel` only; a buffer too
/// small is ERROR_INSUFFICIENT_BUFFER with the size in `ReturnLength`, any
/// other class ERROR_CALL_NOT_IMPLEMENTED.
#[unsafe(no_mangle)]
pub extern "system" fn GetTokenInformation(token: u64, class: u32, info: u64, length: u32, ret: u64) -> u32 {
    let s = imports::NtQueryInformationToken(token, class, info, length, ret);
    if s == NtStatus::NOT_IMPLEMENTED.to_raw() {
        return fail(CALL_NOT_IMPLEMENTED);
    }
    bool_of(s)
}

/// GetSidSubAuthority: the address of the SID's sub-authority `n`, not
/// checked against its count (as on Windows); the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthority(sid: u64, n: u32) -> u64 {
    ptr::set_last_error(0);
    sid + 8 + 4 * u64::from(n)
}

/// GetSidSubAuthorityCount: the address of the SID's sub-authority count;
/// the last error is 0.
#[unsafe(no_mangle)]
pub extern "system" fn GetSidSubAuthorityCount(sid: u64) -> u64 {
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
pub extern "system" fn EqualSid(a: u64, b: u64) -> u32 {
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
pub extern "system" fn GetLengthSid(sid: u64) -> u32 {
    rtl::sid::length(GuestPtr::<u8>::new(sid + 1).read()) as u32
}

/// `BOOL IsValidSid(PSID pSid)` (D794): revision 1 and at most 15
/// sub-authorities.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidSid(sid: u64) -> u32 {
    let mut header = [0u8; 8];
    ptr::read_bytes_into(GuestPtr::new(sid), &mut header);
    u32::from(rtl::sid::valid_header(&header))
}

const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const NOT_ENOUGH_MEMORY: u32 = 8;

/// QueryFullProcessImageNameW (D543): the main image's path, as
/// `GetModuleFileNameW(0)` gives it in that process, through
/// `NtQueryInformationProcess(ProcessImageFileNameWin32)`. Flags 0 only
/// (`PROCESS_NAME_NATIVE` is ERROR_INVALID_PARAMETER); a buffer too small
/// for the path and its NUL is ERROR_INSUFFICIENT_BUFFER; `*size` becomes
/// the length without the NUL.
#[unsafe(no_mangle)]
pub extern "system" fn QueryFullProcessImageNameW(process: u64, flags: u32, out: u64, size: u64) -> u32 {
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

// ---------------------------------------------------------------------------
// SIDs and token membership (M9 Task 46 step 2, D738 item 12): what
// Notepad++'s administrator check calls.

/// `ERROR_INVALID_SID`.
const INVALID_SID: u32 = 1337;
/// `ERROR_NO_IMPERSONATION_TOKEN`.
const NO_IMPERSONATION_TOKEN: u32 = 1309;
/// `TokenIntegrityLevel`, queried only to learn whether a handle is a token.
const TOKEN_INTEGRITY_LEVEL: u32 = 25;

/// `BOOL AllocateLocallyUniqueId(PLUID Luid)` (D764):
/// `NtAllocateLocallyUniqueId`, its status as the last error.
#[unsafe(no_mangle)]
pub extern "system" fn AllocateLocallyUniqueId(luid: u64) -> u32 {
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
    authority: u64,
    count: u8,
    s0: u32,
    s1: u32,
    s2: u32,
    s3: u32,
    s4: u32,
    s5: u32,
    s6: u32,
    s7: u32,
    out: u64,
) -> u32 {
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
    ptr::write_u64(out, block.into_raw());
    1
}

/// `PVOID FreeSid(PSID pSid)`: frees `AllocateAndInitializeSid`'s block
/// and returns NULL (Learn). A pointer that is not a process-heap block is
/// the heap's error, as for any free (D682); the SID is not handed back.
#[unsafe(no_mangle)]
pub extern "system" fn FreeSid(sid: u64) -> u64 {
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
    user: [u64; 2],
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

/// `BOOL CheckTokenMembership(HANDLE TokenHandle, PSID SidToCheck, PBOOL
/// IsMember)` (D738 item 12, D794). NULL is the calling thread's token, a
/// copy of the process's primary token (minwine has no impersonation): the
/// SID is a member when it is the token's user (D794: Windows' membership
/// check counts the user SID, Learn's `CheckTokenMembership` "enabled in
/// the token") or one of the groups the token has enabled
/// (`rtl::sid::ENABLED_GROUPS`, inferred). A token handle must be an
/// impersonation token (Learn); every minwine token is a primary one, so it
/// is `ERROR_NO_IMPERSONATION_TOKEN` (inferred), and a handle that is not
/// a token is the query's error. A SID that is not valid is
/// `ERROR_INVALID_SID` (inferred). A bad pointer faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CheckTokenMembership(token: u64, sid: u64, member: u64) -> u32 {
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
    ptr::write_u32(member, u32::from(is_user || s::is_enabled_group(&bytes[..len])));
    1
}
