//! The token functions of `api-ms-win-security-base` over the NT calls of
//! D1300 (M11, D1301); advapi32 forwards them here, as Windows' does. The
//! rules are the NT layer's: a function here converts the arguments and turns
//! the NTSTATUS into the last error. A bad pointer to a structure read or
//! written here faults, as in `secbase.rs`.

use nt_types::abi::{ObjectAttributes, SecurityAttributes, SecurityDescriptor};
use nt_types::token::ObjectTypeList;
use nt_types::{NtStatus, Ptr};

use crate::answer::*;
use crate::handle::Handle;
use crate::imports::HeapBlock;
use crate::nt::{self, Sid, imports as ntdll};
use crate::owned::Owned;
use crate::ptr::{GuestPtr, GuestSlice, Pod};
use crate::security::{GenericMapping, LuidAndAttributes, PrivilegeSet, assigned, verdict};

/// `TOKEN_IMPERSONATE`, `TOKEN_QUERY`; `TokenImpersonation`.
const TOKEN_IMPERSONATE: u32 = 4;
pub(crate) const TOKEN_QUERY: u32 = 8;
const TOKEN_IMPERSONATION: u32 = 2;

/// `TOKEN_GROUPS`, which only the NT layer looks into.
pub enum TokenGroups {}

/// `SECURITY_QUALITY_OF_SERVICE`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct QualityOfService {
    length: u32,
    /// `SECURITY_IMPERSONATION_LEVEL`.
    level: u32,
    /// `ContextTrackingMode`, which is static, and `EffectiveOnly`.
    modes: [u8; 4],
}

impl QualityOfService {
    pub fn new(level: u32) -> QualityOfService {
        QualityOfService { length: size_of::<QualityOfService>() as u32, level, modes: [0; 4] }
    }
}

/// `SID_AND_ATTRIBUTES`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SidAndAttributes {
    sid: GuestPtr<Sid>,
    /// And what is behind them, up to a pointer's width.
    attributes: Ptr,
}

/// `NtDuplicateToken` at `level`: its status. The call itself stores the handle at
/// `new`, so that a bad pointer there is `ERROR_NOACCESS` and leaves no handle
/// (D1327).
fn duplicate(token: Handle, access: u32, attributes: u32, level: u32, kind: u32, new: GuestPtr<Handle>) -> NtStatus {
    let mut qos = QualityOfService::new(level);
    let mut attributes = ObjectAttributes::new(0, attributes);
    attributes.security_quality_of_service = GuestPtr::of(&mut qos).arg();
    ntdll::NtDuplicateToken(token, access, GuestPtr::of(&mut attributes), 0, kind, new)
}

/// An impersonation token like `token`, whose handle needs `TOKEN_DUPLICATE`,
/// for `SetThreadToken`: the new handle, stored at `new`, has
/// `TOKEN_IMPERSONATE` and `TOKEN_QUERY` (Learn).
fn impersonation_copy(token: Handle, level: u32, new: GuestPtr<Handle>) -> NtStatus {
    duplicate(token, TOKEN_IMPERSONATE | TOKEN_QUERY, 0, level, TOKEN_IMPERSONATION, new)
}

/// [`impersonation_copy`]'s token.
pub(crate) fn to_impersonate(token: Handle, level: u32) -> N<Owned> {
    let mut new = Handle::NULL;
    success(impersonation_copy(token, level, GuestPtr::of(&mut new)))?;
    Ok(Owned::new(new))
}

/// `BOOL DuplicateToken(HANDLE ExistingTokenHandle, SECURITY_IMPERSONATION_LEVEL
/// ImpersonationLevel, PHANDLE DuplicateTokenHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn DuplicateToken(token: Handle, level: u32, new: GuestPtr<Handle>) -> u32 {
    boolean(check(impersonation_copy(token, level, new)))
}

/// `BOOL DuplicateTokenEx(HANDLE hExistingToken, DWORD dwDesiredAccess,
/// LPSECURITY_ATTRIBUTES lpTokenAttributes, SECURITY_IMPERSONATION_LEVEL
/// ImpersonationLevel, TOKEN_TYPE TokenType, PHANDLE phNewToken)`: access 0 is
/// that of the existing handle (Learn). Of the attributes only
/// `bInheritHandle` counts: a token keeps no descriptor (D1300).
#[unsafe(no_mangle)]
pub extern "system" fn DuplicateTokenEx(
    token: Handle,
    access: u32,
    attributes: GuestPtr<SecurityAttributes>,
    level: u32,
    kind: u32,
    new: GuestPtr<Handle>,
) -> u32 {
    boolean(check(duplicate(token, access, nt::inherit(attributes), level, kind, new)))
}

/// `BOOL SetTokenInformation(HANDLE TokenHandle, TOKEN_INFORMATION_CLASS
/// TokenInformationClass, LPVOID TokenInformation, DWORD
/// TokenInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn SetTokenInformation(token: Handle, class: u32, info: GuestPtr<u8>, length: u32) -> u32 {
    boolean(check(ntdll::NtSetInformationToken(token, class, info, length)))
}

/// `BOOL PrivilegeCheck(HANDLE ClientToken, PPRIVILEGE_SET RequiredPrivileges,
/// LPBOOL pfResult)`: the result is stored only when the call succeeds.
#[unsafe(no_mangle)]
pub extern "system" fn PrivilegeCheck(token: Handle, set: GuestPtr<PrivilegeSet>, result: GuestPtr<u32>) -> u32 {
    let mut held = 0;
    let status = ntdll::NtPrivilegeCheck(token, set, GuestPtr::of(&mut held));
    // Written on failure too (run 51923981536, D1401; that it is FALSE then is
    // inferred).
    result.write(held.into());
    boolean(check(status))
}

/// `BOOL AdjustTokenGroups(HANDLE TokenHandle, BOOL ResetToDefault,
/// PTOKEN_GROUPS NewState, DWORD BufferLength, PTOKEN_GROUPS PreviousState,
/// PDWORD ReturnLength)`. A group the token lacks leaves the call a success
/// with the last error `ERROR_NOT_ALL_ASSIGNED`, which is 0 otherwise
/// (inferred from `AdjustTokenPrivileges`, where Learn says so).
#[unsafe(no_mangle)]
pub extern "system" fn AdjustTokenGroups(
    token: Handle,
    reset: u32,
    new: GuestPtr<TokenGroups>,
    length: u32,
    previous: GuestPtr<TokenGroups>,
    needed: GuestPtr<u32>,
) -> u32 {
    assigned(ntdll::NtAdjustGroupsToken(token, (reset != 0).into(), new, length, previous, needed))
}

/// A list with its count before it, as `TOKEN_GROUPS` and `TOKEN_PRIVILEGES` have
/// it.
struct Counted(HeapBlock);

impl Counted {
    /// The `count` elements at `items`, behind a head of `head` bytes. None of none; a
    /// count without a list is `ERROR_INVALID_PARAMETER` (run 51923981536, D1326),
    /// one whose list has 4 GiB `ERROR_ARITHMETIC_OVERFLOW`, and one there is no
    /// memory for `ERROR_NO_SYSTEM_RESOURCES` (run 52106714478, D1417).
    fn of<T: Pod>(items: GuestSlice<T>, head: usize) -> N<Option<Counted>> {
        if items.is_empty() {
            return Ok(None);
        }
        if items.is_null() {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        // Nothing of 2 GiB is a list.
        const MOST: u64 = 0x7FFF_0000;
        let bytes = match items.len() as u64 * size_of::<T>() as u64 {
            n if n > u32::MAX.into() => return Err(NtStatus::INTEGER_OVERFLOW),
            n if n >= MOST => return Err(NtStatus::INSUFFICIENT_RESOURCES),
            n => n,
        };
        let block = HeapBlock::new(head as u64 + bytes).ok_or(NtStatus::INSUFFICIENT_RESOURCES)?;
        let list = Counted(block);
        list.at::<u32>().write(items.len() as u32);
        crate::ptr::copy(list.at::<u8>().add(head).addr(), items.ptr().addr(), bytes);
        Ok(Some(list))
    }

    fn at<T>(&self) -> GuestPtr<T> {
        GuestPtr::new(self.0.addr()) // raw-address: guest-common's blocks have no type
    }
}

/// Where a list is, NULL for none.
fn list_at<T>(list: &Option<Counted>) -> GuestPtr<T> {
    list.as_ref().map_or(GuestPtr::null(), Counted::at)
}

/// Read something of each page of `items`: a list that is not there faults now, while
/// nothing is allocated.
fn touch_list<T: Pod>(items: GuestSlice<T>) {
    if items.is_null() || items.is_empty() {
        return;
    }
    // `read_once`: a `read` that nobody looks at is not in a release build.
    let last = items.len() - 1;
    (0..last).step_by(PAGE / size_of::<T>()).chain([last]).for_each(|i| _ = items.ptr().add(i).read_once());
}

const PAGE: usize = 0x1000;

/// `BOOL CreateRestrictedToken(HANDLE ExistingTokenHandle, DWORD Flags, DWORD
/// DisableSidCount, PSID_AND_ATTRIBUTES SidsToDisable, DWORD
/// DeletePrivilegeCount, PLUID_AND_ATTRIBUTES PrivilegesToDelete, DWORD
/// RestrictedSidCount, PSID_AND_ATTRIBUTES SidsToRestrict, PHANDLE
/// NewTokenHandle)`: a list whose count is 0 is not read.
#[unsafe(no_mangle)]
pub extern "system" fn CreateRestrictedToken(
    token: Handle,
    flags: u32,
    disable_count: u32,
    disable: GuestPtr<SidAndAttributes>,
    delete_count: u32,
    delete: GuestPtr<LuidAndAttributes>,
    restrict_count: u32,
    restrict: GuestPtr<SidAndAttributes>,
    new: GuestPtr<Handle>,
) -> u32 {
    // What is behind the count of `TOKEN_GROUPS` is aligned as a pointer.
    const GROUPS: usize = size_of::<Ptr>();
    const PRIVILEGES: usize = size_of::<u32>();
    let disable = GuestSlice::new(disable, disable_count as usize);
    let delete = GuestSlice::new(delete, delete_count as usize);
    let restrict = GuestSlice::new(restrict, restrict_count as usize);
    touch_list(disable);
    touch_list(delete);
    touch_list(restrict);
    let made = || {
        let disable = Counted::of(disable, GROUPS)?;
        let delete = Counted::of(delete, PRIVILEGES)?;
        let restrict = Counted::of(restrict, GROUPS)?;
        let (disable, delete, restrict) = (list_at(&disable), list_at(&delete), list_at(&restrict));
        success(ntdll::NtFilterToken(token, flags, disable, delete, restrict, new))
    };
    boolean(made().map_err(of_status))
}

/// `BOOL ImpersonateAnonymousToken(HANDLE ThreadHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn ImpersonateAnonymousToken(thread: Handle) -> u32 {
    boolean(check(ntdll::NtImpersonateAnonymousToken(thread)))
}

/// `BOOL AccessCheckByType(PSECURITY_DESCRIPTOR, PSID PrincipalSelfSid, HANDLE
/// ClientToken, DWORD DesiredAccess, POBJECT_TYPE_LIST, DWORD
/// ObjectTypeListLength, PGENERIC_MAPPING, PPRIVILEGE_SET, LPDWORD
/// PrivilegeSetLength, LPDWORD GrantedAccess, LPBOOL AccessStatus)`: a denied
/// access is a success with `*AccessStatus` FALSE and the last error why.
#[unsafe(no_mangle)]
pub extern "system" fn AccessCheckByType(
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
    to: GuestPtr<u32>,
) -> u32 {
    let mut answer = NtStatus::SUCCESS;
    let status = ntdll::NtAccessCheckByType(
        sd,
        principal,
        token,
        desired,
        types,
        count,
        mapping,
        privileges,
        privileges_length,
        granted,
        GuestPtr::of(&mut answer),
    );
    boolean(check(status).map(|()| verdict(answer, to)))
}

/// `AccessCheckByType` with an answer for each type: `GrantedAccessList` and
/// `AccessStatusList` have `ObjectTypeListLength` elements. A status is 0 for
/// success, else "the specific error" (Learn), a Win32 one (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn AccessCheckByTypeResultList(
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
    status: GuestPtr<Win32>,
) -> u32 {
    // `NtAccessCheckByTypeResultList` puts its statuses where the errors go.
    let statuses = GuestSlice::new(status.cast::<NtStatus>(), count as usize);
    let done = ntdll::NtAccessCheckByTypeResultList(
        sd,
        principal,
        token,
        desired,
        types,
        count,
        mapping,
        privileges,
        privileges_length,
        granted,
        statuses.ptr(),
    );
    boolean(check(done).map(|()| {
        for (i, one) in statuses.iter().enumerate() {
            status.add(i).write(of_status(one));
        }
    }))
}
