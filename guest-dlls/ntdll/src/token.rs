//! Tokens and privileges (M11, D1163): the parts of a token the security
//! functions ask for, membership, impersonation of the process itself, and
//! privileges, over the token calls. What the NT layer answers of a token
//! is its limit: the groups and privileges are not listed, and privileges
//! change on the process token alone (D798, D909).

use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::{Handle, NtStatus, Ptr, wide};
use rtl::privilege::{Holds, PRIVILEGES};
use rtl::{acl, descriptor, sid};

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, read_u32, write_u8, write_u32};
use crate::secabi::{Privilege, PrivilegeSet, TokenPrivileges, TokenStatistics};
use crate::secdesc::code;
use crate::stubs;

/// `TOKEN_ADJUST_PRIVILEGES`, `TOKEN_QUERY`.
const TOKEN_ADJUST_PRIVILEGES: u32 = 0x20;
const TOKEN_QUERY: u32 = 0x08;
/// `TOKEN_INFORMATION_CLASS`.
const USER: u32 = 1;
const OWNER: u32 = 4;
const PRIMARY_GROUP: u32 = 5;
const DEFAULT_DACL: u32 = 6;
const TYPE: u32 = 8;
const STATISTICS: u32 = 10;
const ELEVATION: u32 = 20;
const INTEGRITY_LEVEL: u32 = 25;
/// `SE_PRIVILEGE_ENABLED`, `SE_PRIVILEGE_REMOVED`.
const ENABLED: u32 = 2;
const REMOVED: u32 = 4;
/// `SECURITY_MANDATORY_MEDIUM_RID`.
const MEDIUM: u32 = 0x2000;
/// `SeSecurityPrivilege`.
pub(crate) const SECURITY: u32 = 8;

fn check(s: u32) -> Result<(), NtStatus> {
    if NtStatus(s).is_success() { Ok(()) } else { Err(NtStatus(s)) }
}

/// The address of a local, as an export's argument.
fn out<T>(v: &mut T) -> Ptr {
    nt_types::narrow(ptr::addr_of(v))
}

/// A token handle: the caller's, or one this closes.
pub(crate) struct Token {
    handle: Ptr,
    owned: bool,
}

impl Drop for Token {
    fn drop(&mut self) {
        if self.owned {
            stubs::NtClose(self.handle);
        }
    }
}

const PROCESS: Ptr = nt_types::narrow(Handle::CURRENT_PROCESS.0);
const THREAD: Ptr = nt_types::narrow(Handle::CURRENT_THREAD.0);

impl Token {
    /// The process's own token.
    pub(crate) fn process(access: u32) -> Result<Token, NtStatus> {
        let mut h: Ptr = 0;
        check(stubs::NtOpenProcessToken(PROCESS, access, out(&mut h)))?;
        Ok(Token { handle: h, owned: true })
    }

    /// The calling thread's own token.
    fn thread(access: u32) -> Result<Token, NtStatus> {
        let mut h: Ptr = 0;
        check(stubs::NtOpenThreadToken(THREAD, access, 0, out(&mut h)))?;
        Ok(Token { handle: h, owned: true })
    }

    /// The token in effect: the thread's, or the process's without one.
    pub(crate) fn effective(access: u32) -> Result<Token, NtStatus> {
        match Token::thread(access) {
            Err(NtStatus::NO_TOKEN) => Token::process(access),
            r => r,
        }
    }

    /// The process's, to ask for its defaults and change its privileges.
    pub(crate) fn for_defaults() -> Result<Token, NtStatus> {
        Token::process(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY)
    }

    pub(crate) fn handle(&self) -> Ptr {
        self.handle
    }

    /// The caller's `handle`.
    pub(crate) fn of(handle: Ptr) -> Token {
        Token { handle, owned: false }
    }

    /// `handle`, or the token in effect, opened with `access`, for NULL.
    pub(crate) fn or_effective(handle: Ptr, access: u32) -> Result<Token, NtStatus> {
        if handle == 0 { Token::effective(access) } else { Ok(Token::of(handle)) }
    }

    /// The information of `class`.
    fn query(&self, class: u32) -> Result<HeapBlock, NtStatus> {
        let mut need = 0u32;
        let s = stubs::NtQueryInformationToken(self.handle, class, 0, 0, out(&mut need));
        if NtStatus(s) != NtStatus::BUFFER_TOO_SMALL {
            check(s)?;
        }
        let b = HeapBlock::new_zeroed(u64::from(need.max(16))).ok_or(NtStatus::NO_MEMORY)?;
        check(stubs::NtQueryInformationToken(self.handle, class, nt_types::narrow(b.addr()), need, out(&mut need)))?;
        Ok(b)
    }

    /// A class whose answer is a number.
    fn number(&self, class: u32) -> Result<u32, NtStatus> {
        self.query(class).map(|b| read_u32(b.addr()))
    }

    pub(crate) fn elevated(&self) -> Result<bool, NtStatus> {
        self.number(ELEVATION).map(|e| e != 0)
    }

    /// The token's modification LUID.
    pub(crate) fn modified(&self) -> Result<u64, NtStatus> {
        self.query(STATISTICS).map(|b| GuestPtr::<TokenStatistics>::new(b.addr()).read().modified_id)
    }

    /// The integrity level.
    fn level(&self) -> Result<u32, NtStatus> {
        let b = self.query(INTEGRITY_LEVEL)?;
        Ok(crate::sid::at(ptr::read_ptr(b.addr())).and_then(sid::label_level).unwrap_or(0))
    }

    /// Is `s` the token's user, or one of the enabled groups the token is
    /// known to have (`rtl::sid::is_enabled_group`, as `CheckTokenMembership`
    /// answers)?
    fn is_member(&self, s: &[u8]) -> Result<bool, NtStatus> {
        let user = self.query(USER)?;
        Ok(crate::sid::at(ptr::read_ptr(user.addr())) == Some(s) || sid::is_enabled_group(s, self.elevated()?))
    }

    /// May the client own an object as `s`: its user, its default owner, or
    /// Administrators when that group is enabled (the one group Windows
    /// marks `SE_GROUP_OWNER`; inferred).
    pub(crate) fn may_own(&self, s: &[u8]) -> bool {
        self.query(USER).is_ok_and(|b| crate::sid::at(ptr::read_ptr(b.addr())) == Some(s))
            || self.query(OWNER).is_ok_and(|b| crate::sid::at(ptr::read_ptr(b.addr())) == Some(s))
            || (s == sid::BUILTIN_ADMINISTRATORS && self.elevated() == Ok(true))
    }

    /// Give every one of the `n` privileges of `state` (a
    /// `TOKEN_PRIVILEGES` at an address) its attributes there. The old
    /// ones of those that changed go to `previous`, unless it is 0.
    fn adjust(&self, state: u64, n: u32, previous: u64) -> Result<NtStatus, NtStatus> {
        let mut need = 0u32;
        let len = privileges_size(n);
        let previous = nt_types::narrow(previous);
        let s = stubs::NtAdjustPrivilegesToken(self.handle, 0, nt_types::narrow(state), len, previous, out(&mut need));
        check(s).map(|()| NtStatus(s))
    }

    /// Is `privilege` held and enabled? Asked through `NtAdjustPrivilegesToken`
    /// without changing anything (`rtl::privilege::is_enabled`). That call
    /// needs `TOKEN_ADJUST_PRIVILEGES`, where Windows' own check needs only
    /// `TOKEN_QUERY`: for a handle that can be queried but not adjusted the
    /// answer is not known, `STATUS_NOT_IMPLEMENTED`, until the NT layer
    /// has `NtPrivilegeCheck` or answers `TokenPrivileges`.
    pub(crate) fn has_enabled(&self, privilege: u32) -> Result<bool, NtStatus> {
        /// The size of a `TOKEN_PRIVILEGES` of none.
        const COUNT: u32 = privileges_size(0);
        let mut new = one_privilege(privilege, ENABLED);
        let (mut old, mut need) = (0u32, 0u32);
        let s = stubs::NtAdjustPrivilegesToken(self.handle, 0, out(&mut new), COUNT, out(&mut old), out(&mut need));
        match rtl::privilege::is_enabled(NtStatus(s)) {
            Err(NtStatus::ACCESS_DENIED) if self.number(TYPE).is_ok() => Err(NtStatus::NOT_IMPLEMENTED),
            r => r,
        }
    }

    /// The defaults a new object takes.
    pub(crate) fn defaults(&self) -> Result<Defaults, NtStatus> {
        Ok(Defaults {
            owner: self.query(OWNER)?,
            group: self.query(PRIMARY_GROUP)?,
            dacl: self.query(DEFAULT_DACL)?,
            label: self.query(INTEGRITY_LEVEL)?,
        })
    }
}

/// `TOKEN_OWNER`, `TOKEN_PRIMARY_GROUP`, `TOKEN_DEFAULT_DACL` and
/// `TOKEN_MANDATORY_LABEL`, which all start with an address.
pub(crate) struct Defaults {
    owner: HeapBlock,
    group: HeapBlock,
    dacl: HeapBlock,
    label: HeapBlock,
}

impl Defaults {
    pub(crate) fn token(&self) -> rtl::object_security::Token<'_> {
        let sid = |b: &HeapBlock| crate::sid::at(ptr::read_ptr(b.addr()));
        rtl::object_security::Token {
            owner: sid(&self.owner),
            group: sid(&self.group),
            dacl: Some(ptr::read_ptr(self.dacl.addr())).filter(|&a| a != 0).map(crate::acl::at),
            label: sid(&self.label),
        }
    }
}

/// The size of a `TOKEN_PRIVILEGES` of `n`.
const fn privileges_size(n: u32) -> u32 {
    4 + 12 * n
}

/// A privilege, whose LUID is a small number, with its attributes.
const fn privilege_with(low_part: u32, attributes: u32) -> Privilege {
    Privilege { low_part, high_part: 0, attributes }
}

/// A `TOKEN_PRIVILEGES` of one.
const fn one_privilege(privilege: u32, attributes: u32) -> TokenPrivileges {
    TokenPrivileges { count: 1, first: privilege_with(privilege, attributes) }
}

/// Store `list` as the `TOKEN_PRIVILEGES` at `state`, which has room.
fn store(state: u64, list: impl Iterator<Item = Privilege>) -> u32 {
    let state = GuestPtr::<TokenPrivileges>::new(state);
    let mut n = 0;
    for p in list {
        field!(state, TokenPrivileges.first).add(n).write(p);
        n += 1;
    }
    field!(state, TokenPrivileges.count).write(n as u32);
    n as u32
}

/// The entries of the `TOKEN_PRIVILEGES` at `state`.
fn privileges(state: u64) -> impl Iterator<Item = Privilege> {
    let state = GuestPtr::<TokenPrivileges>::new(state);
    let n = field!(state, TokenPrivileges.count).read();
    (0..n as usize).map(move |i| field!(state, TokenPrivileges.first).add(i).read())
}

/// Item `i` of the array of privilege numbers at `list`.
fn number_of(list: Ptr, i: u32) -> u32 {
    GuestPtr::new(wide(list)).add(i as usize).read()
}

/// `RtlAdjustPrivilege`: a privilege of the thread's token (`client`) or
/// the process's turned on or off, and what it was before. One the token
/// does not hold is `STATUS_PRIVILEGE_NOT_HELD`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAdjustPrivilege(privilege: u32, enable: u8, client: u8, was: Ptr) -> u32 {
    code((|| {
        let access = TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY;
        let token = if client != 0 { Token::thread(access)? } else { Token::process(access)? };
        let mut new = one_privilege(privilege, if enable != 0 { ENABLED } else { 0 });
        let mut old = TokenPrivileges::default();
        if token.adjust(ptr::addr_of(&mut new), 1, ptr::addr_of(&mut old))? == NtStatus::NOT_ALL_ASSIGNED {
            return Err(NtStatus::PRIVILEGE_NOT_HELD);
        }
        // Nothing is reported for a privilege that was so already.
        let before = if old.count == 0 { enable != 0 } else { old.first.attributes & ENABLED != 0 };
        write_u8(wide(was), before.into());
        Ok(())
    })())
}

/// `RTL_ACQUIRE_PRIVILEGE_REVERT | RTL_ACQUIRE_PRIVILEGE_PROCESS`.
const ACQUIRE_FLAGS: u32 = 3;
/// The most privileges there are.
const MAXIMUM: u32 = PRIVILEGES.len() as u32;

/// Who holds which privileges; the lock is held while they change.
static HOLDS: SpinLock<Holds> = SpinLock::new(Holds::new());

/// `RtlAcquirePrivilege`: enable `n` privileges until
/// `RtlReleasePrivilege` of the state stored. Windows gives the thread a
/// token of its own for them unless told `PROCESS`; here they are enabled
/// on the process's token either way (`limit impersonation-privileges`),
/// until the last of the threads that hold them releases them (D1164).
/// The state is a process heap block holding a `TOKEN_PRIVILEGES` of those
/// held, each once.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquirePrivilege(list: Ptr, n: u32, flags: u32, state: Ptr) -> u32 {
    code((|| {
        if flags & !ACQUIRE_FLAGS != 0 || n == 0 || n > MAXIMUM {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let token = Token::process(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY)?;
        let room = || HeapBlock::new_zeroed(privileges_size(n).into()).ok_or(NtStatus::NO_MEMORY);
        let (new, old) = (room()?, room()?);
        let first = |&i: &u32| (0..i).all(|j| number_of(list, j) != number_of(list, i));
        let once = (0..n).filter(first).map(|i| privilege_with(number_of(list, i), ENABLED));
        let n = store(new.addr(), once);
        let mut holds = HOLDS.lock();
        let s = token.adjust(new.addr(), n, old.addr())?;
        if s == NtStatus::NOT_ALL_ASSIGNED {
            restore(&token, old.addr());
            return Err(NtStatus::PRIVILEGE_NOT_HELD);
        }
        for p in privileges(new.addr()) {
            holds.acquire(p.low_part, privileges(old.addr()).any(|o| o.low_part == p.low_part));
        }
        drop(holds);
        ptr::write_ptr(wide(state), new.into_raw());
        Ok(())
    })())
}

/// Give the privileges a `TOKEN_PRIVILEGES` lists the attributes there; the
/// error of a token that cannot be changed any more has nowhere to go (the
/// function is VOID).
fn restore(token: &Token, state: u64) {
    let n = read_u32(state);
    if n != 0 {
        let _ = token.adjust(state, n, 0);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlReleasePrivilege(state: Ptr) {
    let Some(b) = HeapBlock::from_raw(wide(state)) else { return };
    let token = Token::process(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY);
    let mut holds = HOLDS.lock();
    // Those nobody holds any more, over the list they are read from, which
    // is never behind.
    store(
        b.addr(),
        privileges(b.addr()).filter(|p| holds.release(p.low_part)).map(|p| Privilege { attributes: 0, ..p }),
    );
    if let Ok(token) = &token {
        restore(token, b.addr());
    }
}

/// Every known privilege that is not in the list is removed for good; those
/// the token does not hold are no error.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemovePrivileges(token: Ptr, keep: Ptr, n: u32) -> u32 {
    code((|| {
        let keeps = |p: u32| (0..n).any(|i| number_of(keep, i) == p);
        let b = HeapBlock::new_zeroed(privileges_size(MAXIMUM).into()).ok_or(NtStatus::NO_MEMORY)?;
        let gone = PRIVILEGES.iter().filter(|&&(_, p)| !keeps(p)).map(|&(_, p)| privilege_with(p, REMOVED));
        let count = store(b.addr(), gone);
        if count != 0 {
            Token::of(token).adjust(b.addr(), count, 0)?;
        }
        Ok(())
    })())
}

/// The thread impersonates the process's own identity at `level`, by
/// `NtImpersonateThread` of itself (as `ImpersonateSelf`, D909).
#[unsafe(no_mangle)]
pub extern "system" fn RtlImpersonateSelf(level: u32) -> u32 {
    /// `SecurityDelegation`, the last `SECURITY_IMPERSONATION_LEVEL`.
    const DELEGATION: u32 = 3;
    if level > DELEGATION {
        return NtStatus::BAD_IMPERSONATION_LEVEL.0;
    }
    // SECURITY_QUALITY_OF_SERVICE: Length, ImpersonationLevel,
    // ContextTrackingMode and EffectiveOnly.
    let mut qos: [u32; 3] = [12, level, 0];
    stubs::NtImpersonateThread(THREAD, THREAD, out(&mut qos))
}

/// The same, and a handle to the thread's new token with `access` besides
/// `TOKEN_IMPERSONATE` (inferred) when the caller asks for one.
#[unsafe(no_mangle)]
pub extern "system" fn RtlImpersonateSelfEx(level: u32, access: u32, token: Ptr) -> u32 {
    /// `TOKEN_IMPERSONATE`, `ThreadImpersonationToken`.
    const IMPERSONATE: u32 = 4;
    const THREAD_TOKEN: u32 = 5;
    let s = RtlImpersonateSelf(level);
    if !NtStatus(s).is_success() || token == 0 {
        return s;
    }
    let s = stubs::NtOpenThreadToken(THREAD, access | IMPERSONATE, 1, token);
    if !NtStatus(s).is_success() {
        let mut none: Ptr = 0;
        stubs::NtSetInformationThread(THREAD, THREAD_TOKEN, out(&mut none), size_of::<Ptr>() as u32);
    }
    s
}

/// `CTMF_INCLUDE_APPCONTAINER | CTMF_INCLUDE_LPAC`.
const CTMF_VALID: u32 = 3;

/// NULL is the token in effect; a handle must be an impersonation token's,
/// a primary one's is `STATUS_NO_IMPERSONATION_TOKEN` (Learn's
/// `CheckTokenMembership`). No process here is in an app container, so the
/// flags change nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckTokenMembershipEx(token: Ptr, s: Ptr, flags: u32, member: Ptr) -> u32 {
    write_u8(wide(member), 0);
    if flags & !CTMF_VALID != 0 {
        return NtStatus::INVALID_PARAMETER.0;
    }
    let Some(s) = crate::sid::at(wide(s)) else { return NtStatus::INVALID_SID.0 };
    let answer = Token::or_effective(token, TOKEN_QUERY).and_then(|t| {
        /// `TokenPrimary`.
        const PRIMARY: u32 = 1;
        if token != 0 && t.number(TYPE)? == PRIMARY {
            return Err(NtStatus::NO_IMPERSONATION_TOKEN);
        }
        t.is_member(s)
    });
    code(answer.map(|yes| write_u8(wide(member), yes.into())))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckTokenMembership(token: Ptr, s: Ptr, member: Ptr) -> u32 {
    RtlCheckTokenMembershipEx(token, s, 0, member)
}

/// A token below medium integrity is a sandbox's (inferred; no token here
/// is an app container's).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckSandboxedToken(token: Ptr, sandboxed: Ptr) -> u32 {
    write_u8(wide(sandboxed), 0);
    let level = Token::or_effective(token, TOKEN_QUERY).and_then(|t| t.level());
    code(level.map(|l| write_u8(wide(sandboxed), (l < MEDIUM).into())))
}

/// An object whose mandatory label is below medium is untrusted; one
/// without a label is medium (Learn's "Mandatory Integrity Control").
/// `object` is a kernel address, which no program has: it is
/// `STATUS_INVALID_PARAMETER` without a handle (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsUntrustedObject(handle: Ptr, _object: Ptr, untrusted: Ptr) -> u32 {
    write_u8(wide(untrusted), 0);
    if handle == 0 {
        return NtStatus::INVALID_PARAMETER.0;
    }
    code((|| {
        let mut need = 0u32;
        let s = stubs::NtQuerySecurityObject(handle, descriptor::LABEL, 0, 0, out(&mut need));
        if NtStatus(s) != NtStatus::BUFFER_TOO_SMALL {
            check(s)?;
        }
        let b = HeapBlock::new_zeroed(u64::from(need.max(20))).ok_or(NtStatus::NO_MEMORY)?;
        check(stubs::NtQuerySecurityObject(
            handle,
            descriptor::LABEL,
            nt_types::narrow(b.addr()),
            need,
            out(&mut need),
        ))?;
        let mut label = None;
        for e in crate::secdesc::parts(b.addr())?.sacl.into_iter().flat_map(acl::entries) {
            let (_, a) = e.map_err(|e| NtStatus(e.status()))?;
            if label.is_none() && a[0] == acl::MANDATORY_LABEL {
                label = acl::sid_of(a).and_then(sid::label_level);
            }
        }
        write_u8(wide(untrusted), label.is_some_and(|l| l < MEDIUM).into());
        Ok(())
    })())
}

/// The host id is a security attribute of packaged programs' tokens, and
/// no program here is packaged: `STATUS_NOT_FOUND` for any token.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryTokenHostIdAsUlong64(token: Ptr, id: Ptr) -> u32 {
    ptr::write_u64(wide(id), 0);
    code(Token::of(token).number(TYPE).and(Err(NtStatus::NOT_FOUND)))
}

/// `RtlNewSecurityGrantedAccess`: the access asked for with its generic
/// rights mapped, less `ACCESS_SYSTEM_SECURITY` when the token has
/// `SeSecurityPrivilege` enabled, which is then in the `PRIVILEGE_SET`
/// (20 bytes, with room for one). Without it, `STATUS_PRIVILEGE_NOT_HELD`;
/// when the token does not tell ([`Token::has_enabled`]), its error.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNewSecurityGrantedAccess(
    desired: u32,
    set: Ptr,
    len: Ptr,
    token: Ptr,
    mapping: Ptr,
    remaining: Ptr,
) -> u32 {
    /// `sizeof(PRIVILEGE_SET)`, `SE_PRIVILEGE_USED_FOR_ACCESS`.
    const SET_SIZE: u32 = size_of::<PrivilegeSet>() as u32;
    const USED_FOR_ACCESS: u32 = 0x8000_0000;
    const SYSTEM_SECURITY: u32 = rtl::access::ACCESS_SYSTEM_SECURITY;
    let mapped = rtl::secdesc::map_generic(desired, &crate::sid::mapping(wide(mapping)));
    code((|| {
        let room = read_u32(wide(len));
        write_u32(wide(len), SET_SIZE);
        if room < SET_SIZE {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        ptr::fill(wide(set), SET_SIZE.into(), 0);
        if mapped & SYSTEM_SECURITY != 0 {
            if !Token::or_effective(token, TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY)?.has_enabled(SECURITY)? {
                return Err(NtStatus::PRIVILEGE_NOT_HELD);
            }
            let first = privilege_with(SECURITY, USED_FOR_ACCESS);
            GuestPtr::new(wide(set)).write(PrivilegeSet { count: 1, control: 0, first });
        }
        write_u32(wide(remaining), mapped & !SYSTEM_SECURITY);
        Ok(())
    })())
}

/// The DACL of a named pipe created without a descriptor (Learn's
/// `CreateNamedPipe`): full control for LocalSystem, Administrators and the
/// creator, read for Everyone and Anonymous; on the process heap. The owner
/// is that of the token in effect; the order is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDefaultNpAcl(list: Ptr) -> u32 {
    const GENERIC_ALL: u32 = 0x1000_0000;
    const GENERIC_READ: u32 = 0x8000_0000;
    ptr::write_ptr(wide(list), 0);
    code((|| {
        let info = Token::effective(TOKEN_QUERY)?.query(OWNER)?;
        let owner = crate::sid::at(ptr::read_ptr(info.addr())).ok_or(NtStatus::INVALID_OWNER)?;
        let entries: [(u32, &[u8]); 5] = [
            (GENERIC_ALL, &sid::LOCAL_SYSTEM),
            (GENERIC_ALL, &sid::BUILTIN_ADMINISTRATORS),
            (GENERIC_ALL, owner),
            (GENERIC_READ, &sid::EVERYONE),
            (GENERIC_READ, &sid::ANONYMOUS),
        ];
        let (b, _) = crate::secdesc::block(&|put| {
            let mut w = rtl::object_security::Writer::new(0, put);
            for (mask, s) in entries {
                w.ace(&acl::Ace::plain(acl::ACCESS_ALLOWED_ACE_TYPE, 0, mask, s)).map_err(|e| NtStatus(e.status()))?;
            }
            w.finish().map_err(|e| NtStatus(e.status()))
        })?;
        ptr::write_ptr(wide(list), b.into_raw());
        Ok(())
    })())
}

/// The levels are `PS_PROTECTION` bytes, passed by value.
#[unsafe(no_mangle)]
pub extern "system" fn RtlTestProtectedAccess(source: u8, target: u8) -> u8 {
    rtl::protection::allows(source, target).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlMapSecurityErrorToNtStatus(error: u32) -> u32 {
    rtl::secerror::to_status(error)
}
