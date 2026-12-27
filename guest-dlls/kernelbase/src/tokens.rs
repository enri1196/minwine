//! The token functions of `api-ms-win-security-base` over the NT calls of
//! D1300 (M11, D1301); advapi32 forwards them here, as Windows' does. The
//! rules are the NT layer's: a function here converts the arguments and turns
//! the NTSTATUS into the last error. A bad pointer to a structure read or
//! written here faults, as in `secbase.rs`.

use guest_common::ptr;
use nt_types::abi::ObjectAttributes;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};

use crate::base::{bool_of, inherit};
use crate::imports::{self, HeapBlock};

const NOT_ALL_ASSIGNED: u32 = 1300;
/// `TOKEN_IMPERSONATE`, `TOKEN_QUERY`; `TokenImpersonation`.
const TOKEN_IMPERSONATE: u32 = 4;
const TOKEN_QUERY: u32 = 8;
const TOKEN_IMPERSONATION: u32 = 2;

/// `NtDuplicateToken` with a `SECURITY_QUALITY_OF_SERVICE` of `level`: its
/// status. The call itself stores the handle at `out`, so that a bad pointer
/// there is `ERROR_NOACCESS` and leaves no handle (D1327).
fn duplicate(token: SPtr, access: u32, attributes: u32, level: u32, kind: u32, out: u64) -> u32 {
    // Length, ImpersonationLevel, ContextTrackingMode and EffectiveOnly.
    let mut qos: [u32; 3] = [12, level, 0];
    let mut oa = ObjectAttributes::new(0, attributes);
    oa.security_quality_of_service = narrow(ptr::addr_of(&mut qos));
    imports::NtDuplicateToken(wide_s(token), access, ptr::addr_of(&mut oa), 0, kind, out)
}

/// An impersonation token like `token`, whose handle needs `TOKEN_DUPLICATE`,
/// for `SetThreadToken`: the new handle, stored at `out`, has
/// `TOKEN_IMPERSONATE` and `TOKEN_QUERY` (Learn).
fn impersonation_copy(token: SPtr, level: u32, out: u64) -> u32 {
    duplicate(token, TOKEN_IMPERSONATE | TOKEN_QUERY, 0, level, TOKEN_IMPERSONATION, out)
}

/// [`impersonation_copy`]'s handle, or the NTSTATUS.
pub(crate) fn to_impersonate(token: SPtr, level: u32) -> Result<u64, u32> {
    let mut new: SPtr = 0;
    let s = impersonation_copy(token, level, ptr::addr_of(&mut new));
    if NtStatus(s).is_success() { Ok(wide_s(new)) } else { Err(s) }
}

/// `BOOL DuplicateToken(HANDLE ExistingTokenHandle, SECURITY_IMPERSONATION_LEVEL
/// ImpersonationLevel, PHANDLE DuplicateTokenHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn DuplicateToken(token: SPtr, level: u32, new: Ptr) -> u32 {
    bool_of(impersonation_copy(token, level, wide(new)))
}

/// `BOOL DuplicateTokenEx(HANDLE hExistingToken, DWORD dwDesiredAccess,
/// LPSECURITY_ATTRIBUTES lpTokenAttributes, SECURITY_IMPERSONATION_LEVEL
/// ImpersonationLevel, TOKEN_TYPE TokenType, PHANDLE phNewToken)`: access 0 is
/// that of the existing handle (Learn). Of the attributes only
/// `bInheritHandle` counts: a token keeps no descriptor (D1300).
#[unsafe(no_mangle)]
pub extern "system" fn DuplicateTokenEx(
    token: SPtr,
    access: u32,
    attributes: Ptr,
    level: u32,
    kind: u32,
    new: Ptr,
) -> u32 {
    bool_of(duplicate(token, access, inherit(wide(attributes)), level, kind, wide(new)))
}

/// `BOOL SetTokenInformation(HANDLE TokenHandle, TOKEN_INFORMATION_CLASS
/// TokenInformationClass, LPVOID TokenInformation, DWORD
/// TokenInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn SetTokenInformation(token: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    bool_of(imports::NtSetInformationToken(wide_s(token), class, wide(info), length))
}

/// `BOOL PrivilegeCheck(HANDLE ClientToken, PPRIVILEGE_SET RequiredPrivileges,
/// LPBOOL pfResult)`: the result is stored only when the call succeeds.
#[unsafe(no_mangle)]
pub extern "system" fn PrivilegeCheck(token: SPtr, set: Ptr, result: Ptr) -> u32 {
    let mut yes = 0u8;
    let s = imports::NtPrivilegeCheck(wide_s(token), wide(set), ptr::addr_of(&mut yes));
    // Written on failure too (run 51923981536, D1401; that it is FALSE then is
    // inferred).
    ptr::write_u32(wide(result), yes.into());
    bool_of(s)
}

/// `BOOL AdjustTokenGroups(HANDLE TokenHandle, BOOL ResetToDefault,
/// PTOKEN_GROUPS NewState, DWORD BufferLength, PTOKEN_GROUPS PreviousState,
/// PDWORD ReturnLength)`. A group the token lacks leaves the call a success
/// with the last error `ERROR_NOT_ALL_ASSIGNED`, which is 0 otherwise
/// (inferred from `AdjustTokenPrivileges`, where Learn says so).
#[unsafe(no_mangle)]
pub extern "system" fn AdjustTokenGroups(
    token: SPtr,
    reset: u32,
    new: Ptr,
    length: u32,
    previous: Ptr,
    need: Ptr,
) -> u32 {
    let reset = u8::from(reset != 0);
    let s = imports::NtAdjustGroupsToken(wide_s(token), reset, wide(new), length, wide(previous), wide(need));
    if !NtStatus(s).is_success() {
        return bool_of(s);
    }
    ptr::set_last_error(if NtStatus(s) == NtStatus::NOT_ALL_ASSIGNED { NOT_ALL_ASSIGNED } else { 0 });
    1
}

/// A counted list (`TOKEN_GROUPS`, `TOKEN_PRIVILEGES`): `count`, and at
/// `header` the `count` elements of `size` bytes at `items`. None of none; a
/// count without a list is `ERROR_INVALID_PARAMETER` (run 51923981536, D1326),
/// one whose list has 4 GiB `ERROR_ARITHMETIC_OVERFLOW`, and one there is no
/// memory for `ERROR_NO_SYSTEM_RESOURCES` (run 52106714478, D1417).
fn counted(count: u32, items: Ptr, header: usize, size: usize) -> Result<Option<HeapBlock>, u32> {
    if count == 0 {
        return Ok(None);
    }
    if items == 0 {
        return Err(NtStatus::INVALID_PARAMETER.0);
    }
    let bytes = u64::from(count) * size as u64;
    if bytes > u32::MAX.into() {
        return Err(NtStatus::INTEGER_OVERFLOW.0);
    }
    // Nothing of 2 GiB is a list.
    let block = if bytes < 0x7FFF_0000 { HeapBlock::new(header as u64 + bytes) } else { None };
    let Some(b) = block else { return Err(NtStatus::INSUFFICIENT_RESOURCES.0) };
    ptr::write_u32(b.addr(), count);
    ptr::copy(b.addr() + header as u64, wide(items), bytes);
    Ok(Some(b))
}

/// `BOOL CreateRestrictedToken(HANDLE ExistingTokenHandle, DWORD Flags, DWORD
/// DisableSidCount, PSID_AND_ATTRIBUTES SidsToDisable, DWORD
/// DeletePrivilegeCount, PLUID_AND_ATTRIBUTES PrivilegesToDelete, DWORD
/// RestrictedSidCount, PSID_AND_ATTRIBUTES SidsToRestrict, PHANDLE
/// NewTokenHandle)`: a list whose count is 0 is not read.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateRestrictedToken(
    token: SPtr,
    flags: u32,
    disable_count: u32,
    disable: Ptr,
    delete_count: u32,
    delete: Ptr,
    restrict_count: u32,
    restrict: Ptr,
    new: Ptr,
) -> u32 {
    // SID_AND_ATTRIBUTES is a pointer and a DWORD, padded to a pointer's
    // alignment, as is the count before them; LUID_AND_ATTRIBUTES is 12 bytes.
    const POINTER: usize = size_of::<Ptr>();
    let sids = |count, items| counted(count, items, POINTER, 2 * POINTER);
    let made = || {
        let disable = sids(disable_count, disable)?;
        let delete = counted(delete_count, delete, 4, 12)?;
        let restrict = sids(restrict_count, restrict)?;
        let at = |b: &Option<HeapBlock>| b.as_ref().map_or(0, HeapBlock::addr);
        Ok(imports::NtFilterToken(wide_s(token), flags, at(&disable), at(&delete), at(&restrict), wide(new)))
    };
    bool_of(made().unwrap_or_else(|s: u32| s))
}

/// `BOOL ImpersonateAnonymousToken(HANDLE ThreadHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn ImpersonateAnonymousToken(thread: SPtr) -> u32 {
    bool_of(imports::NtImpersonateAnonymousToken(wide_s(thread)))
}

/// `BOOL AccessCheckByType(PSECURITY_DESCRIPTOR, PSID PrincipalSelfSid, HANDLE
/// ClientToken, DWORD DesiredAccess, POBJECT_TYPE_LIST, DWORD
/// ObjectTypeListLength, PGENERIC_MAPPING, PPRIVILEGE_SET, LPDWORD
/// PrivilegeSetLength, LPDWORD GrantedAccess, LPBOOL AccessStatus)`: a denied
/// access is a success with `*AccessStatus` FALSE and the last error why.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn AccessCheckByType(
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
    let mut verdict = 0u32;
    let s = imports::NtAccessCheckByType(
        wide(sd),
        wide(principal),
        wide_s(token),
        desired,
        wide(types),
        count,
        wide(mapping),
        wide(privileges),
        wide(privileges_length),
        wide(granted),
        ptr::addr_of(&mut verdict),
    );
    if !NtStatus(s).is_success() {
        return bool_of(s);
    }
    ptr::write_u32(wide(status), bool_of(verdict));
    1
}

/// `AccessCheckByType` with an answer for each type: `GrantedAccessList` and
/// `AccessStatusList` have `ObjectTypeListLength` elements. A status is 0 for
/// success, else "the specific error" (Learn), a Win32 one (inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn AccessCheckByTypeResultList(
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
    let status = wide(status);
    let s = imports::NtAccessCheckByTypeResultList(
        wide(sd),
        wide(principal),
        wide_s(token),
        desired,
        wide(types),
        count,
        wide(mapping),
        wide(privileges),
        wide(privileges_length),
        wide(granted),
        status,
    );
    if NtStatus(s).is_success() {
        for at in (0..u64::from(count)).map(|i| status + 4 * i) {
            ptr::write_u32(at, imports::RtlNtStatusToDosError(ptr::read_u32(at)));
        }
    }
    bool_of(s)
}
