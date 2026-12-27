//! Tokens (D543, D798, D909, D1300): a process has one, a thread may
//! impersonate with another, and a program can copy, filter and change them.
//!
//! - A process's token is made at its first use: the prefix's one user
//!   (D794), a standard user's groups and privileges at the medium integrity
//!   level or, elevated, Administrators too and the high one (D1138). It is
//!   an object of its own ([`TokenObject`]): each handle to it sees what
//!   another changed.
//! - The process's own token and a thread's are opened with any token right,
//!   as the default DACL grants the user `GENERIC_ALL`. Another process's
//!   token answers as a fresh one of this user does: what that process changed
//!   on it is not seen here, so the rights to change it are refused (`limit
//!   token-adjust-own`).
//! - Nothing is protected by a token here (D89): it says who the program is,
//!   and `NtAccessCheck` and its kin decide by it, but files, keys and
//!   processes are opened the same whatever a thread impersonates.
//!
//! What a token says of itself is in [`info`], what changes or copies one in
//! [`change`], and the access checks in [`check`].

use std::sync::{Arc, Mutex, MutexGuard};

use guest_mem::GuestPtr;
use nt_abi::token::{Group, TokenRequest};
use nt_abi::{NtReply, Output};
use nt_types::abi::{AccessAllowedAce, AceHeader, Acl, Plain, Sid, SidAndAttributes, TokenMandatoryLabel};
use nt_types::sync::process as pr;
use nt_types::sync::{self, thread as th};
use nt_types::token::{access as ta, group};
use nt_types::{Handle, NtStatus};

use crate::handles::Entry;
use crate::inherit::objects::{Pack, Unpack};
use crate::{Access, CallCtx, NtLayer, Object};

mod change;
mod check;
mod info;

pub(crate) use check::access_check;
pub(crate) use info::query;

/// The kind of a token (D909).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// A primary token: a process's, or a copy of one.
    Primary,
    /// An impersonation token, at its `SECURITY_IMPERSONATION_LEVEL`.
    Impersonation(u32),
}

/// `SecurityAnonymous`, `SecurityIdentification`, `SecurityImpersonation`,
/// `SecurityDelegation`.
const ANONYMOUS: u32 = 0;
const IDENTIFICATION: u32 = 1;
pub(crate) const IMPERSONATION: u32 = 2;
const DELEGATION: u32 = 3;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const GENERIC_EXECUTE: u32 = 0x2000_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const OBJ_INHERIT: u32 = 2;

/// The rights another process's token is opened with: all but changing it.
const GRANTABLE_OTHER: u32 =
    ta::ALL & !(ta::ADJUST_PRIVILEGES | ta::ADJUST_GROUPS | ta::ADJUST_DEFAULT | ta::ADJUST_SESSIONID);

/// `TokenElevationTypeDefault`, `...Full`, `...Limited` (D1138).
const ELEVATION_DEFAULT: u32 = 1;
const ELEVATION_FULL: u32 = 2;
const ELEVATION_LIMITED: u32 = 3;
/// `DOMAIN_GROUP_RID_USERS` (513): a workgroup machine's "None" group.
const DOMAIN_GROUP_RID_USERS: u32 = 513;
/// `S-1-5-18`, LocalSystem.
const LOCAL_SYSTEM: [u8; 12] = rtl::sid::LOCAL_SYSTEM;
/// `SECURITY_MANDATORY_MEDIUM_RID`.
pub const MEDIUM_RID: u32 = 0x2000;
/// `SECURITY_MANDATORY_HIGH_RID`: an elevated process's level (D1138).
pub const HIGH_RID: u32 = 0x3000;
/// `SECURITY_MANDATORY_UNTRUSTED_RID`: the anonymous token's.
const UNTRUSTED_RID: u32 = 0;
/// `SE_GROUP_INTEGRITY | SE_GROUP_INTEGRITY_ENABLED`.
const INTEGRITY_ATTRIBUTES: u32 = group::INTEGRITY | group::INTEGRITY_ENABLED;
/// `TOKEN_MANDATORY_LABEL` (16 bytes) and the label SID after it (12).
pub const INTEGRITY_LEVEL_SIZE: usize = TokenMandatoryLabel::SIZE + Sid::SIZE;
/// `TOKEN_MANDATORY_POLICY_NO_WRITE_UP | ..._NEW_PROCESS_MIN` (inferred for
/// a user's token).
const MANDATORY_POLICY: u32 = 3;

/// A user's group attributes: mandatory, enabled by default, enabled.
const GROUP: u32 = group::MANDATORY | group::ENABLED_BY_DEFAULT | group::ENABLED;
/// The LUID of the user's logon session, and its logon SID's last two
/// sub-authorities (`S-1-5-5-X-Y`): one per prefix, the same in each of its
/// processes. Windows gives each logon new ones.
const LOGON_SESSION: u64 = 0x0002_5A1C;
const LOGON_SID: [u32; 3] = [5, 0, 0x0002_59F0];
/// `ANONYMOUS_LOGON_LUID` and `SYSTEM_LUID` (`winnt.h`).
const ANONYMOUS_LOGON: u64 = 0x3E6;
const SYSTEM_LOGON: u64 = 0x3E7;

/// A token.
#[derive(Debug)]
pub struct TokenObject {
    id: u64,
    /// The logon session, and the one it came from (`TokenOrigin`).
    authentication: u64,
    origin: u64,
    /// The token this one was filtered from.
    parent: u64,
    pub(crate) kind: TokenKind,
    state: Mutex<State>,
}

/// What a token holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct State {
    /// The LUID each change gives anew (`TOKEN_STATISTICS.ModifiedId`).
    modified: u64,
    user: Group,
    groups: Vec<Group>,
    /// A restricted token's SIDs, and whether they count for writing only. It
    /// stays restricted with no SID left, which then allows nothing.
    restricted: bool,
    restricting: Vec<Group>,
    write_restricted: bool,
    privileges: Privileges,
    owner: Vec<u8>,
    primary_group: Vec<u8>,
    default_dacl: Option<Vec<u8>>,
    session: u32,
    integrity: u32,
    policy: u32,
    elevation: u32,
    sandbox_inert: bool,
    /// It was made by filtering, or is a copy of one that was.
    filtered: bool,
    virtualization_allowed: bool,
    virtualization_enabled: bool,
}

impl TokenObject {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Is `sid` its user or an enabled group?
    pub(crate) fn holds(&self, sid: &[u8]) -> bool {
        self.state().holds(sid, false)
    }

    pub(crate) fn integrity(&self) -> u32 {
        self.state().integrity
    }
}

/// The type of a token that is no impersonation token, in [`TokenObject::pack`]'s
/// bytes.
const PRIMARY: u32 = u32::MAX;

impl TokenObject {
    /// The token as it is now, for a child that inherits a handle to it.
    pub(crate) fn pack(&self) -> Vec<u8> {
        // Every field, so that a new one is not forgotten.
        let State {
            modified,
            user,
            groups,
            restricted,
            restricting,
            write_restricted,
            privileges,
            owner,
            primary_group,
            default_dacl,
            session,
            integrity,
            policy,
            elevation,
            sandbox_inert,
            filtered,
            virtualization_allowed,
            virtualization_enabled,
        } = &*self.state();
        let mut p = Pack::default();
        for n in [self.id, self.authentication, self.origin, self.parent, *modified] {
            p.u64(n);
        }
        let kind = match self.kind {
            TokenKind::Primary => PRIMARY,
            TokenKind::Impersonation(level) => level,
        };
        for n in [kind, *session, *integrity, *policy, *elevation] {
            p.u32(n);
        }
        let flags = [
            restricted,
            write_restricted,
            sandbox_inert,
            filtered,
            virtualization_allowed,
            virtualization_enabled,
            &default_dacl.is_some(),
        ];
        for f in flags {
            p.u32((*f).into());
        }
        for list in [std::slice::from_ref(user), groups, restricting] {
            p.u32(list.len() as u32);
            for (sid, attributes) in list {
                p.bytes(sid);
                p.u32(*attributes);
            }
        }
        p.u32(privileges.0.len() as u32);
        for (luid, attributes) in &privileges.0 {
            p.u64(*luid);
            p.u32(*attributes);
        }
        for b in [owner, primary_group, default_dacl.as_ref().unwrap_or(&Vec::new())] {
            p.bytes(b);
        }
        p.0
    }

    /// The token of [`pack`](Self::pack)'s bytes, `None` for any others.
    pub(crate) fn unpack(data: &[u8]) -> Option<TokenObject> {
        let mut p = Unpack(data);
        let (id, authentication, origin, parent, modified) = (p.u64()?, p.u64()?, p.u64()?, p.u64()?, p.u64()?);
        let kind = match p.u32()? {
            PRIMARY => TokenKind::Primary,
            level @ ANONYMOUS..=DELEGATION => TokenKind::Impersonation(level),
            _ => return None,
        };
        let (session, integrity, policy, elevation) = (p.u32()?, p.u32()?, p.u32()?, p.u32()?);
        let (restricted, write_restricted, sandbox_inert) = (p.flag()?, p.flag()?, p.flag()?);
        let (filtered, virtualization_allowed, virtualization_enabled) = (p.flag()?, p.flag()?, p.flag()?);
        let has_dacl = p.flag()?;
        let mut list = || -> Option<Vec<Group>> {
            (0..p.u32()?)
                .map(|_| {
                    let sid = p.bytes()?;
                    Some((rtl::sid::decode(&sid).is_some().then_some(sid)?, p.u32()?))
                })
                .collect()
        };
        let user = <[Group; 1]>::try_from(list()?).ok()?;
        let [user] = user;
        let (groups, restricting) = (list()?, list()?);
        let privileges = Privileges((0..p.u32()?).map(|_| Some((p.u64()?, p.u32()?))).collect::<Option<_>>()?);
        let (owner, primary_group, dacl) = (p.bytes()?, p.bytes()?, p.bytes()?);
        let state = State {
            modified,
            user,
            groups,
            restricted,
            restricting,
            write_restricted,
            privileges,
            owner,
            primary_group,
            default_dacl: has_dacl.then_some(dacl),
            session,
            integrity,
            policy,
            elevation,
            sandbox_inert,
            filtered,
            virtualization_allowed,
            virtualization_enabled,
        };
        let state = Mutex::new(state);
        p.0.is_empty().then_some(TokenObject { id, authentication, origin, parent, kind, state })
    }
}

impl State {
    /// Does the token hold `sid`? A deny-only one counts when `deny` is asked.
    fn holds(&self, sid: &[u8], deny: bool) -> bool {
        let counts =
            |(s, a): &Group| s == sid && (a & group::ENABLED != 0 || deny && a & group::USE_FOR_DENY_ONLY != 0);
        // The user has no attributes, unless it is for denying only.
        let user = self.user.0 == sid && (deny || self.user.1 & group::USE_FOR_DENY_ONLY == 0);
        user || self.groups.iter().any(counts)
    }

    /// Learn's `NtCompareTokens`: the same SIDs, restricting SIDs and
    /// privileges, in any order, neither or both restricted; with the same
    /// attributes (inferred, as they change what an access check says). The
    /// type, level and defaults do not count.
    fn equivalent(&self, other: &State) -> bool {
        fn sorted<T: Ord>(list: &[T]) -> Vec<&T> {
            let mut v: Vec<&T> = list.iter().collect();
            v.sort_unstable();
            v
        }
        self.user == other.user
            && sorted(&self.groups) == sorted(&other.groups)
            && self.restricted == other.restricted
            && sorted(&self.restricting) == sorted(&other.restricting)
            && sorted(self.privileges.list()) == sorted(other.privileges.list())
    }

    fn restricts(&self, sid: &[u8]) -> bool {
        self.restricting.iter().any(|(s, _)| s == sid)
    }
}

/// The process's token, and the LUIDs tokens take. The high half is the
/// process's id, as `NtAllocateLocallyUniqueId`'s is (D764), whose low halves
/// count from 1; these count from 0x80000000.
#[derive(Debug, Default)]
pub(crate) struct Tokens {
    process: Option<Arc<TokenObject>>,
    taken: u32,
}

/// A new LUID.
fn luid(b: &mut NtLayer) -> u64 {
    b.tokens.taken = b.tokens.taken.wrapping_add(1) & 0x7FFF_FFFF;
    b.process_id << 32 | u64::from(0x8000_0000 | b.tokens.taken)
}

/// The process's token is not made yet, or no longer valid: the next use
/// makes it.
pub(crate) fn forget(b: &mut NtLayer) {
    b.tokens.process = None;
}

/// The process's token.
pub(crate) fn of_process(b: &mut NtLayer) -> Result<Arc<TokenObject>, NtStatus> {
    if let Some(t) = &b.tokens.process {
        return Ok(t.clone());
    }
    let t = of_user(b)?;
    b.tokens.process = Some(t.clone());
    Ok(t)
}

/// The token the calling thread acts by: the one it impersonates with, or the
/// process's.
pub(crate) fn of_caller(b: &mut NtLayer, ctx: &CallCtx) -> Result<Arc<TokenObject>, NtStatus> {
    match crate::threads::impersonation(b, ctx, Handle::CURRENT_THREAD, 0)? {
        Some(t) => Ok(t),
        None => of_process(b),
    }
}

/// `(authority, sub-authorities)` as a SID's bytes.
fn sid_of(authority: u8, subs: &[u32]) -> Vec<u8> {
    let (bytes, len) = rtl::sid::encode([0, 0, 0, 0, 0, authority], subs);
    bytes[..len].to_vec()
}

/// The token a process of this user starts with, as elevated as this one.
/// Its groups are an interactive logon's (`rtl::sid::ENABLED_GROUPS`) with
/// the user's domain's "None" group and the logon SID (inferred: the native
/// token read, run 48656215886, showed no groups).
fn of_user(b: &mut NtLayer) -> Result<Arc<TokenObject>, NtStatus> {
    let elevated = b.elevated;
    let user = user_sid(b)?;
    let primary_group = domain_sid(&user, DOMAIN_GROUP_RID_USERS);
    let mut groups = vec![(primary_group.clone(), GROUP)];
    if elevated {
        let (authority, subs) = rtl::sid::ADMINISTRATORS;
        groups.push((sid_of(authority, subs), GROUP | group::OWNER));
    }
    groups.extend(rtl::sid::ENABLED_GROUPS.iter().map(|&(authority, subs)| (sid_of(authority, subs), GROUP)));
    groups.push((sid_of(5, &LOGON_SID), GROUP | group::LOGON_ID));
    let state = State {
        modified: luid(b),
        groups,
        restricted: false,
        restricting: Vec::new(),
        write_restricted: false,
        privileges: Privileges::default(),
        owner: user.clone(),
        primary_group,
        default_dacl: Some(default_dacl(&user)),
        user: (user, 0),
        session: sync::SESSION_ID,
        integrity: if elevated { HIGH_RID } else { MEDIUM_RID },
        policy: MANDATORY_POLICY,
        elevation: if elevated { ELEVATION_FULL } else { ELEVATION_DEFAULT },
        sandbox_inert: false,
        filtered: false,
        virtualization_allowed: !elevated,
        virtualization_enabled: false,
    };
    Ok(Arc::new(TokenObject {
        id: luid(b),
        authentication: LOGON_SESSION,
        origin: SYSTEM_LOGON,
        parent: 0,
        kind: TokenKind::Primary,
        state: Mutex::new(state),
    }))
}

/// Token rights with the generic ones mapped, and `MAXIMUM_ALLOWED` as
/// `grantable`.
fn map_for(access: u32, grantable: u32) -> u32 {
    const GENERIC: [(u32, u32); 4] =
        [(GENERIC_READ, ta::READ), (GENERIC_WRITE, ta::WRITE), (GENERIC_EXECUTE, ta::EXECUTE), (GENERIC_ALL, ta::ALL)];
    let mut a = access & !(0xF000_0000 | MAXIMUM_ALLOWED);
    for (_, rights) in GENERIC.iter().filter(|(g, _)| access & g != 0) {
        a |= rights;
    }
    if access & MAXIMUM_ALLOWED != 0 {
        a |= grantable;
    }
    a
}

/// The rights for a duplicate of a token's handle.
pub(crate) fn map(access: u32) -> u32 {
    map_for(access, 0)
}

/// The rights a token is opened with: `STATUS_ACCESS_DENIED` for one that is
/// not in `grantable`.
fn granted(access: u32, grantable: u32) -> Result<u32, NtStatus> {
    match map_for(access, grantable) {
        a if a & !grantable == 0 => Ok(a),
        _ => Err(NtStatus::ACCESS_DENIED),
    }
}

/// The handle attributes a token call takes: `OBJ_INHERIT`.
fn inherits(attributes: u32) -> Result<bool, NtStatus> {
    if attributes & !OBJ_INHERIT != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(attributes & OBJ_INHERIT != 0)
}

/// A new handle to `token`, as a call's reply.
fn reply(
    b: &mut NtLayer,
    token: Arc<TokenObject>,
    access: u32,
    inherit: bool,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    let entry = Entry { object: Object::Token(token), access: Access(access), inherit, protect: false };
    let handle = b.handles.insert_entry(entry)?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The token behind `h`, and the rights the handle has.
fn token_and_access(b: &NtLayer, h: Handle) -> Result<(Arc<TokenObject>, u32), NtStatus> {
    if h == Handle::CURRENT_PROCESS || h == Handle::CURRENT_THREAD {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::Token(t) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    Ok((t.clone(), e.access.0))
}

/// The token behind `h`, whose handle must have every right in `needed`.
fn token_of(b: &NtLayer, h: Handle, needed: u32) -> Result<Arc<TokenObject>, NtStatus> {
    let (t, access) = token_and_access(b, h)?;
    if access & needed != needed { Err(NtStatus::ACCESS_DENIED) } else { Ok(t) }
}

/// The token calls of D1300.
pub(crate) fn dispatch(b: &mut NtLayer, ctx: &CallCtx, r: TokenRequest) -> Result<NtReply, NtStatus> {
    match r {
        TokenRequest::Duplicate { token, access, attributes, level, effective_only, token_type, handle_out } => {
            let copy =
                change::Copy { access, attributes, level: level.unwrap_or(ANONYMOUS), effective_only, token_type };
            change::duplicate(b, token, copy, handle_out)
        }
        TokenRequest::Set { token, class, value } => change::set(b, token, class, value),
        TokenRequest::Filter { token, flags, disable, delete, restrict, handle_out } => {
            change::filter(b, token, flags, &disable, &delete, restrict, handle_out)
        }
        TokenRequest::AdjustGroups { token, reset, groups, length, previous, return_length } => {
            change::adjust_groups(b, token, (!reset).then_some(groups.as_slice()), length, previous, return_length)
        }
        TokenRequest::PrivilegeCheck { token, set, control, privileges, result } => {
            check::privileges(b, token, set, control, privileges, result)
        }
        TokenRequest::CheckByType(c) => check::by_type(b, &c),
        TokenRequest::Compare { first, second, equal } => {
            let (first, second) = (token_of(b, first, ta::QUERY)?, token_of(b, second, ta::QUERY)?);
            let same = Arc::ptr_eq(&first, &second) || {
                let other = second.state().clone();
                first.state().equivalent(&other)
            };
            let outputs = vec![Output::new(equal.addr(), vec![same.into()])];
            Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
        }
        TokenRequest::ImpersonateAnonymous { thread } => impersonate_anonymous(b, ctx, thread),
    }
}

/// `SE_PRIVILEGE_ENABLED_BY_DEFAULT`, `SE_PRIVILEGE_ENABLED`,
/// `SE_PRIVILEGE_REMOVED` (`winnt.h`).
pub const ENABLED_BY_DEFAULT: u32 = 0x1;
pub const ENABLED: u32 = 0x2;
pub const REMOVED: u32 = 0x4;
/// The LUIDs of `SeShutdownPrivilege`, `SeChangeNotifyPrivilege`,
/// `SeUndockPrivilege`, `SeIncreaseWorkingSetPrivilege` and
/// `SeTimeZonePrivilege` (the SDK's `SE_*_PRIVILEGE` values).
pub const SHUTDOWN: u64 = 19;
pub const CHANGE_NOTIFY: u64 = 23;
pub const UNDOCK: u64 = 25;
pub const INCREASE_WORKING_SET: u64 = 33;
pub const TIME_ZONE: u64 = 34;

/// The process token's privileges (D798): (LUID, attributes), in LUID
/// order. A process starts with what a standard user's token at the medium
/// level holds: the five above, only `SeChangeNotifyPrivilege` enabled
/// (and enabled by default). Inferred from Windows' standard user rights;
/// no native run has listed them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Privileges(Vec<(u64, u32)>);

impl Default for Privileges {
    fn default() -> Privileges {
        Privileges(vec![
            (SHUTDOWN, 0),
            (CHANGE_NOTIFY, ENABLED_BY_DEFAULT | ENABLED),
            (UNDOCK, 0),
            (INCREASE_WORKING_SET, 0),
            (TIME_ZONE, 0),
        ])
    }
}

impl Privileges {
    /// Is the privilege held and enabled?
    pub fn enabled(&self, luid: u64) -> bool {
        self.0.iter().any(|&(l, a)| l == luid && a & ENABLED != 0)
    }

    /// The privileges as (LUID, attributes).
    pub fn list(&self) -> &[(u64, u32)] {
        &self.0
    }

    /// `NtAdjustPrivilegesToken`'s change (Learn's `AdjustTokenPrivileges`):
    /// with `disable_all` every enabled privilege is disabled; otherwise
    /// each entry enables (`SE_PRIVILEGE_ENABLED`), disables (no flag) or
    /// removes (`SE_PRIVILEGE_REMOVED`, which wins) a privilege the token
    /// holds, in order. Returns the previous state of each privilege whose
    /// attributes changed (a removed one not included, Learn) and whether
    /// every entry named a privilege the token holds.
    pub fn adjust(&mut self, disable_all: bool, entries: &[(u64, u32)]) -> (Vec<(u64, u32)>, bool) {
        let mut previous: Vec<(u64, u32)> = Vec::new();
        let note = |previous: &mut Vec<(u64, u32)>, luid: u64, old: u32| {
            if !previous.iter().any(|(l, _)| *l == luid) {
                previous.push((luid, old));
            }
        };
        if disable_all {
            for (luid, attributes) in &mut self.0 {
                if *attributes & ENABLED != 0 {
                    note(&mut previous, *luid, *attributes);
                    *attributes &= !ENABLED;
                }
            }
            return (previous, true);
        }
        let mut all = true;
        for &(luid, want) in entries {
            let Some(i) = self.0.iter().position(|(l, _)| *l == luid) else {
                all = false;
                continue;
            };
            let old = self.0[i].1;
            if want & REMOVED != 0 {
                self.0.remove(i);
                previous.retain(|(l, _)| *l != luid);
                continue;
            }
            let new = if want & ENABLED != 0 { old | ENABLED } else { old & !ENABLED };
            if new != old {
                note(&mut previous, luid, old);
                self.0[i].1 = new;
            }
        }
        (previous, all)
    }
}

/// A `TOKEN_PRIVILEGES` of `entries`: the count, then 12-byte
/// `LUID_AND_ATTRIBUTES`.
pub fn token_privileges(entries: &[(u64, u32)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 12 * entries.len());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for &(luid, attributes) in entries {
        out.extend_from_slice(&(luid as u32).to_le_bytes());
        out.extend_from_slice(&((luid >> 32) as u32).to_le_bytes());
        out.extend_from_slice(&attributes.to_le_bytes());
    }
    out
}

/// `NtAdjustPrivilegesToken` (D798): the handle needs
/// `TOKEN_ADJUST_PRIVILEGES`, and `TOKEN_QUERY` for a previous state
/// (Learn). A previous-state buffer too small is `STATUS_BUFFER_TOO_SMALL`
/// with nothing changed and the size in `ReturnLength` (Learn): it must have
/// room for every privilege given, whether it would change or not (run
/// 52106714478, D1417). `ReturnLength` gets the size of the state in every
/// other answer (inferred). An entry the
/// token does not hold makes the answer `STATUS_NOT_ALL_ASSIGNED`, a success
/// (Learn's `ERROR_NOT_ALL_ASSIGNED`).
pub(crate) fn adjust(
    b: &mut NtLayer,
    token: Handle,
    disable_all: bool,
    entries: &[(u64, u32)],
    length: u32,
    previous: u64,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let query = if previous != 0 { ta::QUERY } else { 0 };
    let t = token_of(b, token, ta::ADJUST_PRIVILEGES | query)?;
    let need = if disable_all { 0 } else { (4 + 12 * entries.len()) as u32 };
    if previous != 0 && length < need {
        let outputs = return_length.map(|rl| Output::u32(rl, need)).into_iter().collect();
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    let mut next = t.state().privileges.clone();
    let (changed, all) = next.adjust(disable_all, entries);
    let status = if all { NtStatus::SUCCESS } else { NtStatus::NOT_ALL_ASSIGNED };
    let r = with_previous(status, token_privileges(&changed), length, previous, return_length);
    if r.0 {
        t.state().privileges = next;
        t.state().modified = luid(b);
    }
    Ok(r.1)
}

/// The reply of an adjustment that gives the `previous` state: whether it
/// fits, which it must for anything to change.
fn with_previous(
    status: NtStatus,
    data: Vec<u8>,
    length: u32,
    previous: u64,
    return_length: Option<GuestPtr<u32>>,
) -> (bool, NtReply) {
    let mut outputs = Vec::new();
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, data.len() as u32));
    }
    if previous != 0 {
        if (length as usize) < data.len() {
            return (false, NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
        }
        outputs.insert(0, Output::new(previous, data));
    }
    (true, NtReply::Out { status, outputs })
}

/// `NtOpenProcessToken(Ex)` (D543): the token of the process itself, a
/// child or a family member, through a process handle with
/// `PROCESS_QUERY_LIMITED_INFORMATION`.
pub(crate) fn open(
    b: &mut NtLayer,
    process: Handle,
    access: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    let inherit = inherits(attributes)?;
    let (token, grantable) = match crate::process::process_of(b, process, pr::QUERY_LIMITED_INFORMATION)? {
        crate::process::Proc::Current => (of_process(b)?, ta::ALL),
        _ => (of_user(b)?, GRANTABLE_OTHER),
    };
    reply(b, token, granted(access, grantable)?, inherit, handle_out)
}

/// The `TOKEN_MANDATORY_LABEL` of the level `rid` as it lands at `buffer`:
/// the label's SID pointer is to the SID right after it.
pub fn integrity_level(buffer: u64, rid: u32) -> [u8; INTEGRITY_LEVEL_SIZE] {
    let mut out = [0u8; INTEGRITY_LEVEL_SIZE];
    // The SID right after the label.
    let sid_at = buffer.wrapping_add(TokenMandatoryLabel::SIZE as u64);
    let label = SidAndAttributes { sid: sid_at, attributes: INTEGRITY_ATTRIBUTES, ..Default::default() };
    TokenMandatoryLabel { label }.write_to(&mut out);
    // S-1-16-rid: revision 1, one sub-authority, authority 16.
    let sid =
        Sid { revision: 1, sub_authority_count: 1, identifier_authority: [0, 0, 0, 0, 0, 16], sub_authority: [rid] };
    sid.write_to(&mut out[TokenMandatoryLabel::SIZE..]);
    out
}

/// `v`'s bytes.
fn encoded<T: Plain>(v: T) -> Vec<u8> {
    let mut out = vec![0u8; T::SIZE];
    v.write_to(&mut out);
    out
}

/// The user's SID with its last sub-authority (the RID) replaced by `rid`:
/// another account of the user's machine domain.
pub(crate) fn domain_sid(user_sid: &[u8], rid: u32) -> Vec<u8> {
    let Some((authority, mut subs, count)) = rtl::sid::decode(user_sid).filter(|&(_, _, n)| n > 0) else {
        return user_sid.to_vec();
    };
    subs[count - 1] = rid;
    let (bytes, len) = rtl::sid::encode(authority, &subs[..count]);
    bytes[..len].to_vec()
}

/// A standard user's default DACL (D802): `GENERIC_ALL` for the user and
/// for LocalSystem, in that order. The observed token (native run
/// 48656215886) was an elevated administrator's, with Administrators in
/// the user's place and a third ACE, `GENERIC_READ | GENERIC_EXECUTE` for
/// the logon session's SID (`S-1-5-5-0-…`). minwine leaves that ACE out
/// (`limit token-logon-sid`): its token has a logon SID since D1300, but every
/// object made without a descriptor would change with it. The standard user's
/// DACL is inferred from the administrator's.
fn default_dacl(user_sid: &[u8]) -> Vec<u8> {
    let aces: [&[u8]; 2] = [user_sid, &LOCAL_SYSTEM];
    let size = Acl::SIZE + aces.iter().map(|s| AccessAllowedAce::SIZE + s.len()).sum::<usize>();
    let acl = Acl { acl_revision: 2, acl_size: size as u16, ace_count: aces.len() as u16, ..Default::default() };
    let mut out = encoded(acl);
    for sid in aces {
        let ace = AccessAllowedAce {
            header: AceHeader { ace_type: 0, ace_flags: 0, ace_size: (AccessAllowedAce::SIZE + sid.len()) as u16 },
            mask: GENERIC_ALL,
        };
        out.extend_from_slice(&encoded(ace));
        out.extend_from_slice(sid);
    }
    out
}

/// The token to impersonate with, for `ThreadImpersonationToken` (D909): the
/// handle needs `TOKEN_IMPERSONATE`, asked for first (run 51923981536, D1401);
/// a primary token is `STATUS_BAD_TOKEN_TYPE` (Learn's `SetThreadToken`).
pub(crate) fn to_impersonate(b: &NtLayer, token: Handle) -> Result<Arc<TokenObject>, NtStatus> {
    let (t, access) = token_and_access(b, token)?;
    if access & ta::IMPERSONATE == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    match t.kind {
        TokenKind::Primary => Err(NtStatus::BAD_TOKEN_TYPE),
        TokenKind::Impersonation(_) => Ok(t),
    }
}

/// `NtOpenThreadToken(Ex)` (D909): the thread's impersonation token. The
/// thread handle needs `THREAD_QUERY_LIMITED_INFORMATION` (inferred). A
/// thread with none is `STATUS_NO_TOKEN`, an anonymous one
/// `STATUS_CANT_OPEN_ANONYMOUS` (Learn's `OpenThreadToken`). `OpenAsSelf`
/// changes nothing: the thread and the process are the same user.
pub(crate) fn open_thread(
    b: &mut NtLayer,
    ctx: &CallCtx,
    thread: Handle,
    access: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    let inherit = inherits(attributes)?;
    let t = crate::threads::impersonation(b, ctx, thread, th::QUERY_LIMITED_INFORMATION)?.ok_or(NtStatus::NO_TOKEN)?;
    if t.kind == TokenKind::Impersonation(ANONYMOUS) {
        return Err(NtStatus::CANT_OPEN_ANONYMOUS);
    }
    reply(b, t, granted(access, ta::ALL)?, inherit, handle_out)
}

/// `NtImpersonateThread` (D909): the server thread (`THREAD_IMPERSONATE`)
/// impersonates the client thread (`THREAD_DIRECT_IMPERSONATION`) at the
/// quality of service's level, at most the client's own when the client
/// impersonates (inferred). It gets a copy of the client's token, or of the
/// process's. A level past `SecurityDelegation` is
/// `STATUS_BAD_IMPERSONATION_LEVEL` (inferred).
pub(crate) fn impersonate_thread(
    b: &mut NtLayer,
    ctx: &CallCtx,
    server: Handle,
    client: Handle,
    level: u32,
) -> Result<NtReply, NtStatus> {
    if level > DELEGATION {
        return Err(NtStatus::BAD_IMPERSONATION_LEVEL);
    }
    crate::threads::impersonation(b, ctx, server, th::IMPERSONATE)?;
    let client = match crate::threads::impersonation(b, ctx, client, th::DIRECT_IMPERSONATION)? {
        Some(t) => t,
        None => of_process(b)?,
    };
    let level = match client.kind {
        TokenKind::Impersonation(own) => own.min(level),
        TokenKind::Primary => level,
    };
    let state = client.state().clone();
    let copy = change::copy_of(b, &client, TokenKind::Impersonation(level), state);
    crate::threads::set_impersonation(b, ctx, server, th::IMPERSONATE, Some(copy))?;
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// The token a pipe's server gets of its client (D1281): the one a process of
/// this user starts with, as a client's own token does not reach the server's
/// process (`limit pipe-client-token`).
pub(crate) fn of_client(b: &mut NtLayer, level: u32) -> Result<Arc<TokenObject>, NtStatus> {
    let token = of_user(b)?;
    let state = token.state().clone();
    Ok(change::copy_of(b, &token, TokenKind::Impersonation(level), state))
}

/// `NtImpersonateAnonymousToken`: the thread (`THREAD_IMPERSONATE`, Learn)
/// gets the anonymous logon's token, at the impersonation level: the user
/// S-1-5-7 at the untrusted level, no privilege and, as "Everyone includes
/// anonymous users" is off by default, no group (inferred but for the user).
/// A process with a restricted token may not (Learn).
fn impersonate_anonymous(b: &mut NtLayer, ctx: &CallCtx, thread: Handle) -> Result<NtReply, NtStatus> {
    crate::threads::impersonation(b, ctx, thread, th::IMPERSONATE)?;
    if !of_process(b)?.state().restricting.is_empty() {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let user = rtl::sid::ANONYMOUS.to_vec();
    let state = State {
        modified: luid(b),
        groups: Vec::new(),
        restricted: false,
        restricting: Vec::new(),
        write_restricted: false,
        privileges: Privileges(Vec::new()),
        owner: user.clone(),
        primary_group: user.clone(),
        default_dacl: Some(default_dacl(&user)),
        user: (user, 0),
        session: sync::SESSION_ID,
        integrity: UNTRUSTED_RID,
        policy: MANDATORY_POLICY,
        elevation: ELEVATION_DEFAULT,
        sandbox_inert: false,
        filtered: false,
        virtualization_allowed: false,
        virtualization_enabled: false,
    };
    let token = TokenObject {
        id: luid(b),
        authentication: ANONYMOUS_LOGON,
        origin: 0,
        parent: 0,
        kind: TokenKind::Impersonation(IMPERSONATION),
        state: Mutex::new(state),
    };
    crate::threads::set_impersonation(b, ctx, thread, th::IMPERSONATE, Some(Arc::new(token)))?;
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// The prefix's user SID's bytes (D794).
pub(crate) fn user_sid(b: &mut NtLayer) -> Result<Vec<u8>, NtStatus> {
    let sid = b.registry.sid()?;
    crate::registry::security::sid(&sid).ok_or(NtStatus::INTERNAL_ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_standard_users_owner_group_and_default_dacl() {
        // S-1-5-21-1-2-3-1001.
        let user = [1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 0xE9, 3, 0, 0];
        let group = domain_sid(&user, 513);
        assert_eq!(&group[..24], &user[..24]);
        assert_eq!(&group[24..], &513u32.to_le_bytes());
        let dacl = default_dacl(&user);
        // ACL 8 + (8 + 28) + (8 + 12) = 64, two ACEs, revision 2.
        assert_eq!((dacl[0], u16::from_le_bytes([dacl[2], dacl[3]]), dacl[4]), (2, 64, 2));
        assert_eq!(dacl.len(), 64);
        assert_eq!(&dacl[8..16], &[0, 0, 36, 0, 0, 0, 0, 0x10]);
        assert_eq!(&dacl[16..44], &user);
        assert_eq!(&dacl[52..64], &LOCAL_SYSTEM);
    }

    #[test]
    fn a_process_s_own_token_has_every_right_and_another_s_cannot_be_changed() {
        assert_eq!(granted(ta::QUERY, GRANTABLE_OTHER), Ok(ta::QUERY));
        assert_eq!(granted(GENERIC_READ, GRANTABLE_OTHER), Ok(ta::READ));
        assert_eq!(granted(MAXIMUM_ALLOWED, GRANTABLE_OTHER), Ok(GRANTABLE_OTHER));
        for right in [ta::ADJUST_PRIVILEGES, ta::ADJUST_GROUPS, ta::ADJUST_DEFAULT, ta::ALL, GENERIC_WRITE] {
            assert_eq!(granted(right | ta::QUERY, GRANTABLE_OTHER), Err(NtStatus::ACCESS_DENIED));
            assert!(granted(right, ta::ALL).is_ok());
        }
        assert_eq!(granted(ta::ALL, ta::ALL), Ok(ta::ALL));
        assert_eq!(granted(GENERIC_ALL, ta::ALL), Ok(ta::ALL));
        assert_eq!(granted(MAXIMUM_ALLOWED, ta::ALL), Ok(ta::ALL));
        // No token right: SYNCHRONIZE, and one no bit names.
        assert_eq!(granted(0x0010_0000, ta::ALL), Err(NtStatus::ACCESS_DENIED));
        assert_eq!(granted(0x200, ta::ALL), Err(NtStatus::ACCESS_DENIED));
    }

    #[test]
    fn privileges_enable_disable_and_remove() {
        const DEBUG: u64 = 20;
        let mut p = Privileges::default();
        // SeDebugPrivilege is not held: nothing changes, not all assigned.
        assert_eq!(p.adjust(false, &[(DEBUG, ENABLED)]), (vec![], false));
        assert_eq!(p, Privileges::default());
        // Enabling one held: its previous state; enabling it again changes nothing.
        assert_eq!(p.adjust(false, &[(SHUTDOWN, ENABLED), (DEBUG, ENABLED)]), (vec![(SHUTDOWN, 0)], false));
        assert_eq!(p.adjust(false, &[(SHUTDOWN, ENABLED)]), (vec![], true));
        // Disabling every one: the enabled ones' previous states.
        assert_eq!(
            p.adjust(true, &[]),
            (vec![(SHUTDOWN, ENABLED), (CHANGE_NOTIFY, ENABLED_BY_DEFAULT | ENABLED)], true)
        );
        assert_eq!(p.list()[1], (CHANGE_NOTIFY, ENABLED_BY_DEFAULT));
        // A removed privilege goes, is not in the previous state, and is not
        // held afterwards.
        assert_eq!(p.adjust(false, &[(UNDOCK, ENABLED), (UNDOCK, REMOVED | ENABLED)]), (vec![], true));
        assert_eq!(p.list().len(), 4);
        assert_eq!(p.adjust(false, &[(UNDOCK, ENABLED)]), (vec![], false));
        let t = token_privileges(&[(SHUTDOWN, ENABLED)]);
        assert_eq!(t, [1, 0, 0, 0, 19, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0]);
    }

    #[test]
    fn the_integrity_level_is_medium_with_its_sid_after_the_label() {
        let l = integrity_level(0x1000, MEDIUM_RID);
        assert_eq!(u64::from_le_bytes(l[0..8].try_into().unwrap()), 0x1010);
        assert_eq!(u32::from_le_bytes(l[8..12].try_into().unwrap()), 0x60);
        assert_eq!(&l[16..24], &[1, 1, 0, 0, 0, 0, 0, 16]);
        assert_eq!(u32::from_le_bytes(l[24..28].try_into().unwrap()), 0x2000);
    }
}
