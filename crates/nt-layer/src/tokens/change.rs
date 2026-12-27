//! Tokens copied, filtered and changed (D1300): `NtDuplicateToken`,
//! `NtFilterToken`, `NtAdjustGroupsToken` and `NtSetInformationToken`, by
//! Learn's `DuplicateTokenEx`, `CreateRestrictedToken`, `AdjustTokenGroups`
//! and `SetTokenInformation`.

use std::sync::{Arc, Mutex};

use guest_mem::GuestPtr;
use nt_abi::NtReply;
use nt_abi::token::{Group, TokenValue};
use nt_types::file::OBJ_VALID_ATTRIBUTES;
use nt_types::token::{access as ta, class as tc, filter as tf, group};
use nt_types::{Handle, NtStatus};

use super::{
    CHANGE_NOTIFY, DELEGATION, ELEVATION_FULL, ELEVATION_LIMITED, GROUP, IMPERSONATION, MEDIUM_RID, OBJ_INHERIT,
    Privileges, State, TokenKind, TokenObject, granted, info, luid, reply, token_and_access, token_of, with_previous,
};
use crate::NtLayer;

/// `TOKEN_TYPE`.
const PRIMARY: u32 = 1;
const IMPERSONATION_TYPE: u32 = 2;

/// What a duplicate is to be.
pub(super) struct Copy {
    pub(super) access: u32,
    pub(super) attributes: u32,
    pub(super) level: u32,
    pub(super) effective_only: bool,
    pub(super) token_type: u32,
}

/// A new token of `kind` like `t`, holding `state`.
pub(super) fn copy_of(b: &mut NtLayer, t: &TokenObject, kind: TokenKind, state: State) -> Arc<TokenObject> {
    Arc::new(TokenObject {
        id: luid(b),
        authentication: t.authentication,
        origin: t.origin,
        parent: t.parent,
        kind,
        state: Mutex::new(state),
    })
}

/// `NtDuplicateToken`: the handle needs `TOKEN_DUPLICATE`. No access asked is
/// the same as the handle's (Learn); the new token is the program's own, so
/// any right is granted. An impersonation token's copy cannot have a higher
/// level, nor be a primary one below the impersonation level
/// (`STATUS_BAD_IMPERSONATION_LEVEL`).
pub(super) fn duplicate(
    b: &mut NtLayer,
    token: Handle,
    c: Copy,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    if c.attributes & !OBJ_VALID_ATTRIBUTES != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let t = token_of(b, token, ta::DUPLICATE)?;
    let kind = match (c.token_type, t.kind) {
        (PRIMARY, TokenKind::Impersonation(level)) if level < IMPERSONATION => {
            return Err(NtStatus::BAD_IMPERSONATION_LEVEL);
        }
        (PRIMARY, _) => TokenKind::Primary,
        (IMPERSONATION_TYPE, own) => {
            let most = if let TokenKind::Impersonation(level) = own { level } else { DELEGATION };
            if c.level > most {
                return Err(NtStatus::BAD_IMPERSONATION_LEVEL);
            }
            TokenKind::Impersonation(c.level)
        }
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let access = match c.access {
        0 => token_and_access(b, token)?.1,
        a => granted(a, ta::ALL)?,
    };
    let mut state = t.state().clone();
    if c.effective_only {
        // What is not enabled goes; a deny-only group still denies.
        state.groups.retain(|(_, a)| a & (group::ENABLED | group::USE_FOR_DENY_ONLY) != 0);
        state.privileges.0.retain(|(_, a)| a & super::ENABLED != 0);
    }
    let copy = copy_of(b, &t, kind, state);
    reply(b, copy, access, c.attributes & OBJ_INHERIT != 0, handle_out)
}

/// Make the group `sid` one for denying only.
fn deny_only(g: &mut Group) {
    g.1 = g.1 & !(group::MANDATORY | group::ENABLED_BY_DEFAULT | group::ENABLED | group::OWNER)
        | group::USE_FOR_DENY_ONLY;
}

/// A token limited as a user account control token is: the medium level,
/// Administrators for denying only, a standard user's privileges. A user with
/// one token still has one (run 51923981536, D1331).
pub(super) fn limit(state: &mut State) {
    let (authority, subs) = rtl::sid::ADMINISTRATORS;
    let administrators = super::sid_of(authority, subs);
    state.groups.iter_mut().filter(|g| g.0 == administrators).for_each(deny_only);
    let standard = Privileges::default();
    state.privileges.0.retain(|(l, _)| standard.0.iter().any(|(s, _)| s == l));
    state.integrity = state.integrity.min(MEDIUM_RID);
    if state.owner == administrators {
        state.owner = state.user.0.clone();
    }
    if state.elevation == ELEVATION_FULL {
        state.elevation = ELEVATION_LIMITED;
    }
}

/// `NtFilterToken`: a copy, of the same type, of a token opened with
/// `TOKEN_DUPLICATE`, with groups for denying only, privileges deleted and
/// restricting SIDs; the handle has the rights of the one given. SIDs and
/// privileges the token lacks are ignored; the restricting SIDs of a token
/// that has some are those in both lists (Learn); with none in both, or when
/// one restricted for every access is to be one for writing only, the answer is
/// `STATUS_INVALID_PARAMETER`. A flag that has no meaning is ignored (run
/// 51923981536 shows these three, D1331).
pub(super) fn filter(
    b: &mut NtLayer,
    token: Handle,
    flags: u32,
    disable: &[Group],
    delete: &[(u64, u32)],
    restrict: Vec<Group>,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    // The attributes of restricting SIDs must be zero (Learn).
    if restrict.iter().any(|(_, a)| *a != 0) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let t = token_of(b, token, ta::DUPLICATE)?;
    let access = token_and_access(b, token)?.1;
    let mut state = t.state().clone();
    let State { user, groups, .. } = &mut state;
    for (sid, _) in disable {
        groups.iter_mut().chain([&mut *user]).filter(|g| g.0 == *sid).for_each(deny_only);
    }
    let every = flags & tf::DISABLE_MAX_PRIVILEGE != 0;
    let deleted = |l: u64| every && l != CHANGE_NOTIFY || delete.iter().any(|(d, _)| *d == l);
    state.privileges.0.retain(|(l, _)| !deleted(*l));
    if flags & tf::LUA_TOKEN != 0 {
        limit(&mut state);
    }
    if !restrict.is_empty() {
        let had = std::mem::take(&mut state.restricting);
        let new = restrict.into_iter().map(|(sid, _)| (sid, GROUP));
        state.restricting = new.filter(|(s, _)| !state.restricted || had.iter().any(|(h, _)| h == s)).collect();
        let write = flags & tf::WRITE_RESTRICTED != 0;
        if state.restricting.is_empty() || write && state.restricted && !state.write_restricted {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        state.write_restricted = write;
        state.restricted = true;
    }
    state.sandbox_inert |= flags & tf::SANDBOX_INERT != 0;
    state.filtered |= flags & (tf::DISABLE_MAX_PRIVILEGE | tf::LUA_TOKEN) != 0
        || state.restricted
        || !disable.is_empty()
        || !delete.is_empty();
    state.modified = luid(b);
    let filtered = TokenObject {
        id: luid(b),
        authentication: t.authentication,
        origin: t.origin,
        parent: t.id,
        kind: t.kind,
        state: Mutex::new(state),
    };
    reply(b, Arc::new(filtered), access, false, handle_out)
}

/// `NtAdjustGroupsToken`: groups enabled and disabled, or all of them as they
/// are by default (`new` none). The handle needs `TOKEN_ADJUST_GROUPS`, and
/// `TOKEN_QUERY` for a previous state. A mandatory group cannot be disabled
/// nor a deny-only one enabled, and nothing changes then; one the token lacks
/// makes the answer `STATUS_NOT_ALL_ASSIGNED`.
pub(super) fn adjust_groups(
    b: &mut NtLayer,
    token: Handle,
    new: Option<&[Group]>,
    length: u32,
    previous: u64,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let query = if previous != 0 { ta::QUERY } else { 0 };
    let t = token_of(b, token, ta::ADJUST_GROUPS | query)?;
    let old = t.state().groups.clone();
    let mut groups = old.clone();
    let mut status = NtStatus::SUCCESS;
    let by_default = |(s, a): &Group| {
        // A default is what "enabled by default" says; a deny-only group has
        // none to go back to.
        let enabled = if a & group::ENABLED_BY_DEFAULT != 0 { group::ENABLED } else { 0 };
        (a & group::USE_FOR_DENY_ONLY == 0).then(|| (s.clone(), enabled))
    };
    let defaults: Vec<Group> = if new.is_none() { old.iter().filter_map(by_default).collect() } else { Vec::new() };
    for (sid, want) in new.unwrap_or(&defaults) {
        let Some(g) = groups.iter_mut().find(|g| g.0 == *sid) else {
            status = NtStatus::NOT_ALL_ASSIGNED;
            continue;
        };
        match want & group::ENABLED != 0 {
            true if g.1 & group::USE_FOR_DENY_ONLY != 0 => return Err(NtStatus::CANT_ENABLE_DENY_ONLY),
            true => g.1 |= group::ENABLED,
            false if g.1 & group::MANDATORY != 0 => return Err(NtStatus::CANT_DISABLE_MANDATORY),
            false => g.1 &= !group::ENABLED,
        }
    }
    let changed: Vec<Group> = old.iter().zip(&groups).filter(|(o, n)| o != n).map(|(o, _)| o.clone()).collect();
    let (fits, r) = with_previous(status, info::token_groups(previous, &changed), length, previous, return_length);
    if fits {
        let modified = luid(b);
        let mut s = t.state();
        (s.groups, s.modified) = (groups, modified);
    }
    Ok(r)
}

/// `NtSetInformationToken`: the defaults of new objects and a lower integrity
/// level, with `TOKEN_ADJUST_DEFAULT`. The session, the origin, the policy,
/// user interface access and whether virtualization is allowed need
/// privileges no token here has (`STATUS_PRIVILEGE_NOT_HELD`; Learn's
/// `SetTokenInformation` and phnt). Another class is not set.
pub(super) fn set(b: &mut NtLayer, token: Handle, class: u32, value: TokenValue) -> Result<NtReply, NtStatus> {
    let needed = match class {
        tc::SESSION_ID => ta::ADJUST_DEFAULT | ta::ADJUST_SESSIONID,
        _ => ta::ADJUST_DEFAULT,
    };
    token_and_access(b, token)?;
    if value == TokenValue::Other {
        return Err(NtStatus::INVALID_INFO_CLASS);
    }
    let t = token_of(b, token, needed)?;
    let modified = luid(b);
    let mut s = t.state();
    match (class, value) {
        (tc::OWNER, TokenValue::Sid(sid)) => {
            let may = |(g, a): &Group| *g == sid && a & group::OWNER != 0 && a & group::USE_FOR_DENY_ONLY == 0;
            if s.user.0 != sid && !s.groups.iter().any(may) {
                return Err(NtStatus::INVALID_OWNER);
            }
            s.owner = sid;
        }
        (tc::PRIMARY_GROUP, TokenValue::Sid(sid)) => {
            if s.user.0 != sid && !s.groups.iter().any(|(g, _)| *g == sid) {
                return Err(NtStatus::INVALID_PRIMARY_GROUP);
            }
            s.primary_group = sid;
        }
        (tc::DEFAULT_DACL, TokenValue::Dacl(dacl)) => s.default_dacl = dacl,
        (tc::INTEGRITY_LEVEL, TokenValue::Label((sid, _))) => {
            let level = rtl::sid::label_level(&sid).ok_or(NtStatus::INVALID_LABEL)?;
            if level > s.integrity {
                return Err(NtStatus::PRIVILEGE_NOT_HELD);
            }
            s.integrity = level;
        }
        (tc::VIRTUALIZATION_ENABLED, TokenValue::Number(on)) => match on {
            0 => s.virtualization_enabled = false,
            1 if s.virtualization_allowed => s.virtualization_enabled = true,
            1 => return Err(NtStatus::ACCESS_DENIED),
            _ => return Err(NtStatus::INVALID_PARAMETER),
        },
        (tc::SANDBOX_INERT, _) => return Err(NtStatus::INVALID_INFO_CLASS),
        _ => return Err(NtStatus::PRIVILEGE_NOT_HELD),
    }
    s.modified = modified;
    Ok(NtReply::Status(NtStatus::SUCCESS))
}
