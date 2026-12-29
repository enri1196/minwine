//! Tokens and privileges (M11, D1273): the parts of a token the security
//! functions ask for, membership, impersonation of the process itself, and
//! privileges, over the token calls (D1300).

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::NtStatus;
use nt_types::abi::Acl;
use rtl::privilege::PRIVILEGES;
use rtl::{acl, descriptor, sid};

use crate::copies::{Bytes, built, give, whole};
use crate::heap::HeapBlock;
use crate::ownhandle::OwnedHandle;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::secabi::{GenericMapping, Luid, Privilege, PrivilegeSet, Sid, SidEntry, TokenPrivileges, TokenStatistics};
use crate::secdesc::{SdCopy, code};
use crate::sid::{SidCopy, failure};
use crate::stubs;

/// `TOKEN_ADJUST_PRIVILEGES`, `TOKEN_QUERY`.
const TOKEN_ADJUST_PRIVILEGES: u32 = 0x20;
const TOKEN_QUERY: u32 = 0x08;
/// `TOKEN_INFORMATION_CLASS`.
const USER: u32 = 1;
const GROUPS: u32 = 2;
const OWNER: u32 = 4;
const PRIMARY_GROUP: u32 = 5;
const DEFAULT_DACL: u32 = 6;
const TYPE: u32 = 8;
const STATISTICS: u32 = 10;
const INTEGRITY_LEVEL: u32 = 25;
/// `SE_GROUP_ENABLED`, `SE_GROUP_OWNER`, `SE_GROUP_USE_FOR_DENY_ONLY`.
const GROUP_ENABLED: u32 = 4;
const GROUP_OWNER: u32 = 8;
const GROUP_DENY_ONLY: u32 = 0x10;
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

/// What a call answers in a block of a size that is not known: `ask(block, size,
/// need)` until its answer fits.
fn sized(ask: impl Fn(GuestPtr<u8>, u32, GuestPtr<u32>) -> u32) -> Result<HeapBlock, NtStatus> {
    let mut size = 128;
    loop {
        let block = HeapBlock::new_zeroed(size.into()).ok_or(NtStatus::NO_MEMORY)?;
        let mut need = 0;
        match NtStatus(ask(block.start(), size, GuestPtr::of(&mut need))) {
            // It can grow between two calls.
            NtStatus::BUFFER_TOO_SMALL if need > size => size = need,
            s => return check(s.0).map(|()| block),
        }
    }
}

/// A token's handle: the caller's, or one this closes.
pub(crate) struct Token {
    handle: Handle,
    _owned: Option<OwnedHandle>,
}

impl Token {
    fn owned(handle: OwnedHandle) -> Token {
        Token { handle: handle.get(), _owned: Some(handle) }
    }

    /// The process's own token.
    pub(crate) fn process(access: u32) -> Result<Token, NtStatus> {
        OwnedHandle::made(|out| stubs::NtOpenProcessToken(Handle::CURRENT_PROCESS.arg(), access, out)).map(Token::owned)
    }

    /// The calling thread's own token.
    fn thread(access: u32) -> Result<Token, NtStatus> {
        OwnedHandle::made(|out| stubs::NtOpenThreadToken(Handle::CURRENT_THREAD.arg(), access, 0, out))
            .map(Token::owned)
    }

    /// The token in effect: the thread's, or the process's without one.
    pub(crate) fn effective(access: u32) -> Result<Token, NtStatus> {
        match Token::thread(access) {
            Err(NtStatus::NO_TOKEN) => Token::process(access),
            r => r,
        }
    }

    /// The process's, to ask for its defaults and check its privileges.
    pub(crate) fn for_defaults() -> Result<Token, NtStatus> {
        Token::process(TOKEN_QUERY)
    }

    pub(crate) fn handle(&self) -> Handle {
        self.handle
    }

    /// The caller's `handle`.
    pub(crate) fn of(handle: Handle) -> Token {
        Token { handle, _owned: None }
    }

    /// `handle`, or the token in effect, opened with `access`, for NULL.
    pub(crate) fn or_effective(handle: Handle, access: u32) -> Result<Token, NtStatus> {
        if handle.is_null() { Token::effective(access) } else { Ok(Token::of(handle)) }
    }

    /// The information of `class`.
    fn query(&self, class: u32) -> Result<HeapBlock, NtStatus> {
        sized(|block, size, need| {
            stubs::NtQueryInformationToken(self.handle.arg(), class, block.arg(), size, need.arg())
        })
    }

    /// A class whose answer is a number.
    fn number(&self, class: u32) -> Result<u32, NtStatus> {
        self.query(class).map(|b| b.start().read())
    }

    /// A class whose answer starts with the address of a SID; `None` for one that is
    /// not valid.
    fn sid(&self, class: u32) -> Result<Option<SidCopy>, NtStatus> {
        self.query(class).map(|b| SidCopy::read(b.start::<GuestPtr<Sid>>().read()))
    }

    /// The token's modification LUID.
    pub(crate) fn modified(&self) -> Result<Luid, NtStatus> {
        self.query(STATISTICS).map(|b| b.start::<TokenStatistics>().read().modified_id)
    }

    /// The integrity level.
    fn level(&self) -> Result<u32, NtStatus> {
        Ok(self.sid(INTEGRITY_LEVEL)?.and_then(|s| sid::label_level(s.bytes())).unwrap_or(0))
    }

    /// The attributes of `s` in the token; the user counts as an enabled
    /// group unless it is for denying only.
    fn attributes_of(&self, s: &[u8]) -> Result<Option<u32>, NtStatus> {
        let entry = |e: SidEntry| SidCopy::read(e.sid).is_some_and(|own| own.bytes() == s).then_some(e.attributes);
        let user = self.query(USER)?;
        if let Some(a) = entry(user.start().read()) {
            return Ok(Some(if a & GROUP_DENY_ONLY == 0 { a | GROUP_ENABLED } else { a }));
        }
        let groups = self.query(GROUPS)?;
        // TOKEN_GROUPS: the count, then the entries at a pointer's alignment.
        let first = groups.start::<GuestPtr<Sid>>().add(1).cast();
        Ok(GuestSlice::new(first, groups.start::<u32>().read() as usize).iter().find_map(entry))
    }

    /// Is `s` the token's user or one of its enabled groups?
    fn is_member(&self, s: &[u8]) -> Result<bool, NtStatus> {
        Ok(self.attributes_of(s)?.is_some_and(|a| a & GROUP_ENABLED != 0))
    }

    /// May the client own an object as `s`: its user, its default owner, or
    /// a group that is `SE_GROUP_OWNER`?
    pub(crate) fn may_own(&self, s: &[u8]) -> bool {
        let is = |class| self.sid(class).is_ok_and(|own| own.is_some_and(|own| own.bytes() == s));
        is(USER) || is(OWNER) || self.attributes_of(s).is_ok_and(|a| a.is_some_and(|a| a & GROUP_OWNER != 0))
    }

    /// Give every one of the `n` privileges of `state` its attributes there. The old
    /// ones of those that changed go to `previous`, unless it is NULL.
    fn adjust(
        &self,
        state: GuestPtr<TokenPrivileges>,
        n: u32,
        previous: GuestPtr<TokenPrivileges>,
    ) -> Result<NtStatus, NtStatus> {
        let (mut need, len) = (0u32, privileges_size(n));
        let need = GuestPtr::of(&mut need);
        let s = stubs::NtAdjustPrivilegesToken(self.handle.arg(), 0, state.arg(), len, previous.arg(), need.arg());
        check(s).map(|()| NtStatus(s))
    }

    /// Give the `n` privileges of `new` their attributes there. One that the token
    /// does not hold is `STATUS_PRIVILEGE_NOT_HELD` if it is the only one.
    fn change(self, new: GuestPtr<TokenPrivileges>, n: u32) -> Result<Changed, NtStatus> {
        let old = HeapBlock::new_zeroed(privileges_size(n).into()).ok_or(NtStatus::NO_MEMORY)?;
        let done = self.adjust(new, n, old.start())?;
        if done == NtStatus::NOT_ALL_ASSIGNED && n == 1 {
            return Err(NtStatus::PRIVILEGE_NOT_HELD);
        }
        Ok(Changed { token: self, old: Some(old) })
    }

    /// The privileges of `old`, a `TOKEN_PRIVILEGES`, get back the attributes there.
    fn restore(&self, old: &HeapBlock) {
        let n = old.start::<TokenPrivileges>().read().count;
        if n != 0 {
            let _ = self.adjust(old.start(), n, GuestPtr::null());
        }
    }

    /// Is `privilege` held and enabled (`NtPrivilegeCheck`)?
    pub(crate) fn has_enabled(&self, privilege: u32) -> Result<bool, NtStatus> {
        let mut set = PrivilegeSet { count: 1, control: 0, first: privilege_with(privilege, 0) };
        let mut yes = 0u8;
        let (set, out) = (GuestPtr::of(&mut set), GuestPtr::of(&mut yes));
        check(crate::ntbase::token::NtPrivilegeCheck(self.handle.arg(), set.arg(), out.arg()))?;
        Ok(yes != 0)
    }

    /// The defaults a new object takes.
    pub(crate) fn defaults(&self) -> Result<Defaults, NtStatus> {
        let list = self.query(DEFAULT_DACL)?;
        let at = list.start::<GuestPtr<Acl>>().read();
        Ok(Defaults {
            owner: self.sid(OWNER)?,
            group: self.sid(PRIMARY_GROUP)?,
            dacl: if at.is_null() { None } else { Some(whole(at)?) },
            label: self.sid(INTEGRITY_LEVEL)?,
        })
    }
}

/// Privileges of a token that a call has changed. They get back what they had on drop,
/// unless [`kept`](Self::kept).
struct Changed {
    token: Token,
    old: Option<HeapBlock>,
}

impl Changed {
    /// The attributes that they had: a `TOKEN_PRIVILEGES` with those that changed.
    fn old(&self) -> TokenPrivileges {
        self.old.as_ref().map_or_else(Default::default, |old| old.start().read())
    }

    /// The change stays.
    fn kept(mut self) -> Option<HeapBlock> {
        self.old.take()
    }
}

impl Drop for Changed {
    fn drop(&mut self) {
        if let Some(old) = &self.old {
            self.token.restore(old);
        }
    }
}

/// What a token has in `TOKEN_OWNER`, `TOKEN_PRIMARY_GROUP`, `TOKEN_DEFAULT_DACL` and
/// `TOKEN_MANDATORY_LABEL`.
pub(crate) struct Defaults {
    owner: Option<SidCopy>,
    group: Option<SidCopy>,
    dacl: Option<Bytes>,
    label: Option<SidCopy>,
}

impl Defaults {
    pub(crate) fn token(&self) -> rtl::object_security::Token<'_> {
        rtl::object_security::Token {
            owner: self.owner.as_ref().map(SidCopy::bytes),
            group: self.group.as_ref().map(SidCopy::bytes),
            dacl: self.dacl.as_deref(),
            label: self.label.as_ref().map(SidCopy::bytes),
        }
    }
}

/// The size of a `TOKEN_PRIVILEGES` of `n`.
const fn privileges_size(n: u32) -> u32 {
    4 + 12 * n
}

/// A privilege, whose LUID is a small number, with its attributes.
const fn privilege_with(low_part: u32, attributes: u32) -> Privilege {
    Privilege { luid: Luid { low_part, high_part: 0 }, attributes }
}

/// A `TOKEN_PRIVILEGES` of one.
const fn one_privilege(privilege: u32, attributes: u32) -> TokenPrivileges {
    TokenPrivileges { count: 1, first: privilege_with(privilege, attributes) }
}

/// Store `list` as the `TOKEN_PRIVILEGES` at `state`, which has room.
fn store(state: GuestPtr<TokenPrivileges>, list: impl Iterator<Item = Privilege>) -> u32 {
    let mut n = 0;
    for p in list {
        field!(state, TokenPrivileges.first).add(n).write(p);
        n += 1;
    }
    field!(state, TokenPrivileges.count).write(n as u32);
    n as u32
}

/// `RtlAdjustPrivilege`: a privilege of the thread's token (`client`) or
/// the process's turned on or off, and what it was before. One the token
/// does not hold is `STATUS_PRIVILEGE_NOT_HELD`. A place that cannot be written for
/// what it was raises once the privilege is changed (run A40) and nothing is held any
/// more.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAdjustPrivilege(privilege: u32, enable: u8, client: u8, was: GuestPtr<u8>) -> NtStatus {
    code((|| {
        let access = TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY;
        let token = if client != 0 { Token::thread(access)? } else { Token::process(access)? };
        let mut new = one_privilege(privilege, if enable != 0 { ENABLED } else { 0 });
        let changed = token.change(GuestPtr::of(&mut new), 1)?;
        let old = changed.old();
        // Nothing is reported for a privilege that was so already.
        let before = if old.count == 0 { enable != 0 } else { old.first.attributes & ENABLED != 0 };
        drop(changed.kept());
        was.write(before.into());
        Ok(())
    })())
}

/// `RTL_ACQUIRE_PRIVILEGE_REVERT | RTL_ACQUIRE_PRIVILEGE_PROCESS`.
const ACQUIRE_FLAGS: u32 = 3;
/// The most privileges there are.
const MAXIMUM: u32 = PRIVILEGES.len() as u32;

/// What `RtlAcquirePrivilege` gives the program: a `TOKEN_PRIVILEGES`, as many of the
/// array as it counts.
type State = GuestPtr<TokenPrivileges>;

/// `RtlAcquirePrivilege`: enable `n` privileges until
/// `RtlReleasePrivilege` of the state stored. Windows gives the thread a
/// token of its own for them unless told `PROCESS`; here they are enabled
/// on the process's token either way (`limit impersonation-privileges`).
/// The state is a process heap block holding the `TOKEN_PRIVILEGES` of those
/// this call turned on, which are what its release turns off, whoever else
/// acquired them meanwhile. Of several, those the token does not hold are
/// left out without an error (both run 52106714478, D1417); a single one is
/// `STATUS_PRIVILEGE_NOT_HELD` (run A40).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquirePrivilege(
    list: GuestPtr<u32>,
    n: u32,
    flags: u32,
    state: GuestPtr<State>,
) -> NtStatus {
    code((|| {
        if flags & !ACQUIRE_FLAGS != 0 || n == 0 || n > MAXIMUM {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let mut wanted = [0; MAXIMUM as usize];
        let wanted = &mut wanted[..n as usize];
        GuestSlice::new(list, wanted.len()).read_into(wanted);
        let token = Token::process(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY)?;
        let new = HeapBlock::new_zeroed(privileges_size(n).into()).ok_or(NtStatus::NO_MEMORY)?;
        store(new.start(), wanted.iter().map(|&p| privilege_with(p, ENABLED)));
        let changed = token.change(new.start(), n)?;
        drop(new);
        let (changed, ()) = ptr::keeping(changed, |changed| {
            state.write(changed.old.as_ref().map_or(GuestPtr::null(), HeapBlock::start));
        });
        // The program has the block now.
        let _ = changed.kept().map(HeapBlock::into_raw);
        Ok(())
    })())
}

/// The privileges get back the attributes the state lists; the error of a
/// token that cannot be changed any more has nowhere to go (the function is
/// VOID).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleasePrivilege(state: State) {
    let Some(old) = HeapBlock::from_ptr(state) else { return };
    if let Ok(token) = Token::process(TOKEN_ADJUST_PRIVILEGES) {
        token.restore(&old);
    }
}

/// Every known privilege that is not in the list is removed for good; those
/// the token does not hold are no error.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemovePrivileges(token: Handle, keep: GuestPtr<u32>, n: u32) -> NtStatus {
    let bit = |p: u32| 1u64.checked_shl(p).unwrap_or(0);
    let keeps = GuestSlice::new(keep, n as usize).iter().fold(0, |all, p| all | bit(p));
    code((|| {
        let b = HeapBlock::new_zeroed(privileges_size(MAXIMUM).into()).ok_or(NtStatus::NO_MEMORY)?;
        let gone = PRIVILEGES.iter().map(|&(_, p)| p).filter(|&p| keeps & bit(p) == 0);
        let count = store(b.start(), gone.map(|p| privilege_with(p, REMOVED)));
        if count != 0 {
            Token::of(token).adjust(b.start(), count, GuestPtr::null())?;
        }
        Ok(())
    })())
}

/// The thread impersonates the process's own identity at `level`, by
/// `NtImpersonateThread` of itself (as `ImpersonateSelf`, D909).
#[unsafe(no_mangle)]
pub extern "system" fn RtlImpersonateSelf(level: u32) -> NtStatus {
    /// `SecurityDelegation`, the last `SECURITY_IMPERSONATION_LEVEL`.
    const DELEGATION: u32 = 3;
    if level > DELEGATION {
        return NtStatus::BAD_IMPERSONATION_LEVEL;
    }
    // SECURITY_QUALITY_OF_SERVICE: Length, ImpersonationLevel,
    // ContextTrackingMode and EffectiveOnly.
    let mut qos: [u32; 3] = [12, level, 0];
    let thread = Handle::CURRENT_THREAD.arg();
    NtStatus(stubs::NtImpersonateThread(thread, thread, GuestPtr::of(&mut qos).arg()))
}

/// The same, and a handle to the thread's new token with `access` besides
/// `TOKEN_IMPERSONATE` (inferred) when the caller asks for one. A bad place for it
/// raises (run A41), and the thread impersonates all the same (run A42).
#[unsafe(no_mangle)]
pub extern "system" fn RtlImpersonateSelfEx(level: u32, access: u32, token: GuestPtr<Handle>) -> NtStatus {
    /// `TOKEN_IMPERSONATE`, `ThreadImpersonationToken`.
    const IMPERSONATE: u32 = 4;
    const THREAD_TOKEN: u32 = 5;
    let s = RtlImpersonateSelf(level);
    if !s.is_success() || token.is_null() {
        return s;
    }
    /// The thread's own identity again.
    fn revert() {
        let mut none = Handle::NULL;
        let (at, size) = (GuestPtr::of(&mut none).arg(), size_of::<Handle>() as u32);
        stubs::NtSetInformationThread(Handle::CURRENT_THREAD.arg(), THREAD_TOKEN, at, size);
    }
    let thread = Handle::CURRENT_THREAD.arg();
    match OwnedHandle::made(|out| stubs::NtOpenThreadToken(thread, access | IMPERSONATE, 1, out)) {
        Err(s) => {
            revert();
            s
        }
        Ok(own) => {
            let (own, ()) = ptr::keeping(own, |own| token.write(own.get()));
            // The program closes it.
            let _ = own.into_raw();
            NtStatus::SUCCESS
        }
    }
}

/// `CTMF_INCLUDE_APPCONTAINER | CTMF_INCLUDE_LPAC`.
const CTMF_VALID: u32 = 3;

/// NULL is the token in effect; a handle must be an impersonation token's,
/// a primary one's is `STATUS_NO_IMPERSONATION_TOKEN` (Learn's
/// `CheckTokenMembership`). No process here is in an app container, so the
/// flags change nothing. A SID that cannot be read is `STATUS_ACCESS_VIOLATION`, no
/// exception, and NULL `STATUS_INVALID_SECURITY_DESCR` (run A41).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckTokenMembershipEx(
    token: Handle,
    s: GuestPtr<Sid>,
    flags: u32,
    member: GuestPtr<u8>,
) -> NtStatus {
    member.write(0);
    if flags & !CTMF_VALID != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    if s.is_null() {
        return NtStatus::INVALID_SECURITY_DESCR;
    }
    let s = match ptr::attempt(|| SidCopy::present(s)) {
        None => return NtStatus::ACCESS_VIOLATION,
        Some(None) => return NtStatus::INVALID_SID,
        Some(Some(s)) => s,
    };
    let answer = Token::or_effective(token, TOKEN_QUERY).and_then(|t| {
        /// `TokenPrimary`.
        const PRIMARY: u32 = 1;
        if !token.is_null() && t.number(TYPE)? == PRIMARY {
            return Err(NtStatus::NO_IMPERSONATION_TOKEN);
        }
        t.is_member(s.bytes())
    });
    code(answer.map(|yes| member.write(yes.into())))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckTokenMembership(token: Handle, s: GuestPtr<Sid>, member: GuestPtr<u8>) -> NtStatus {
    RtlCheckTokenMembershipEx(token, s, 0, member)
}

/// A token below medium integrity is a sandbox's (inferred; no token here
/// is an app container's).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCheckSandboxedToken(token: Handle, sandboxed: GuestPtr<u8>) -> NtStatus {
    sandboxed.write(0);
    let level = Token::or_effective(token, TOKEN_QUERY).and_then(|t| t.level());
    code(level.map(|l| sandboxed.write((l < MEDIUM).into())))
}

/// The level of the mandatory label of the object `handle`; `None` without a label.
fn object_level(handle: Handle) -> Result<Option<u32>, NtStatus> {
    let label = sized(|block, size, need| {
        stubs::NtQuerySecurityObject(handle.arg(), descriptor::LABEL, block.arg(), size, need.arg())
    });
    let label = match label {
        Err(NtStatus::OBJECT_TYPE_MISMATCH) => return Ok(None),
        label => SdCopy::read(label?.start())?,
    };
    let mut level = None;
    for e in label.parts().sacl.into_iter().flat_map(acl::entries) {
        let (_, a) = e.map_err(failure)?;
        if level.is_none() && a[0] == acl::MANDATORY_LABEL {
            level = acl::sid_of(a).and_then(sid::label_level);
        }
    }
    Ok(level)
}

/// An object whose mandatory label is below medium is untrusted; one
/// without a label is medium (Learn's "Mandatory Integrity Control").
/// `object` is a kernel address, which no program has: it is
/// `STATUS_INVALID_PARAMETER` without a handle. An object of a type minwine
/// keeps no descriptor for, an event for one, has no label (Windows answers
/// for an event: run 51923981536, D1401).
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsUntrustedObject(
    handle: Handle,
    _object: GuestPtr<()>,
    untrusted: GuestPtr<u8>,
) -> NtStatus {
    untrusted.write(0);
    if handle.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    code(object_level(handle).map(|level| untrusted.write(level.is_some_and(|l| l < MEDIUM).into())))
}

/// The host id is a security attribute of packaged programs' tokens, and
/// no program here is packaged: `STATUS_NOT_FOUND` for any token.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryTokenHostIdAsUlong64(token: Handle, id: GuestPtr<u64>) -> NtStatus {
    id.write(0);
    code(Token::of(token).number(TYPE).and(Err(NtStatus::NOT_FOUND)))
}

/// `RtlNewSecurityGrantedAccess`: the access asked for with its generic
/// rights mapped, less `ACCESS_SYSTEM_SECURITY` when the token has
/// `SeSecurityPrivilege` enabled, which is then in the `PRIVILEGE_SET`
/// (20 bytes, with room for one). Without it, `STATUS_PRIVILEGE_NOT_HELD`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNewSecurityGrantedAccess(
    desired: u32,
    set: GuestPtr<PrivilegeSet>,
    len: GuestPtr<u32>,
    token: Handle,
    mapping: GuestPtr<GenericMapping>,
    remaining: GuestPtr<u32>,
) -> NtStatus {
    /// `sizeof(PRIVILEGE_SET)`, `SE_PRIVILEGE_USED_FOR_ACCESS`.
    const SET_SIZE: u32 = size_of::<PrivilegeSet>() as u32;
    const USED_FOR_ACCESS: u32 = 0x8000_0000;
    const SYSTEM_SECURITY: u32 = rtl::access::ACCESS_SYSTEM_SECURITY;
    let mapped = rtl::secdesc::map_generic(desired, &crate::sid::mapping(mapping));
    code((|| {
        let room = len.read_once();
        len.write(SET_SIZE);
        if room < SET_SIZE {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        set.write(PrivilegeSet::default());
        if mapped & SYSTEM_SECURITY != 0 {
            if !Token::or_effective(token, TOKEN_QUERY)?.has_enabled(SECURITY)? {
                return Err(NtStatus::PRIVILEGE_NOT_HELD);
            }
            set.write(PrivilegeSet { count: 1, control: 0, first: privilege_with(SECURITY, USED_FOR_ACCESS) });
        }
        remaining.write(mapped & !SYSTEM_SECURITY);
        Ok(())
    })())
}

/// The DACL of a named pipe created without a descriptor (Learn's
/// `CreateNamedPipe`): full control for LocalSystem, Administrators and the
/// creator, read for Everyone and Anonymous; on the process heap. The owner
/// is that of the token in effect; the order is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDefaultNpAcl(list: GuestPtr<GuestPtr<Acl>>) -> NtStatus {
    const GENERIC_ALL: u32 = 0x1000_0000;
    const GENERIC_READ: u32 = 0x8000_0000;
    list.write(GuestPtr::null());
    code((|| {
        let owner = Token::effective(TOKEN_QUERY)?.sid(OWNER)?.ok_or(NtStatus::INVALID_OWNER)?;
        let entries: [(u32, &[u8]); 5] = [
            (GENERIC_ALL, &sid::LOCAL_SYSTEM),
            (GENERIC_ALL, &sid::BUILTIN_ADMINISTRATORS),
            (GENERIC_ALL, owner.bytes()),
            (GENERIC_READ, &sid::EVERYONE),
            (GENERIC_READ, &sid::ANONYMOUS),
        ];
        let made = built(|put| {
            let mut w = rtl::object_security::Writer::new(0, put);
            for (mask, s) in entries {
                w.ace(&acl::Ace::plain(acl::ACCESS_ALLOWED_ACE_TYPE, 0, mask, s)).map_err(failure)?;
            }
            w.finish().map_err(failure)
        })?;
        give(list, made)
    })())
}

/// The levels are `PS_PROTECTION` bytes, passed by value.
#[unsafe(no_mangle)]
pub extern "system" fn RtlTestProtectedAccess(source: u8, target: u8) -> u8 {
    rtl::protection::allows(source, target).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlMapSecurityErrorToNtStatus(error: u32) -> NtStatus {
    NtStatus(rtl::secerror::to_status(error))
}
