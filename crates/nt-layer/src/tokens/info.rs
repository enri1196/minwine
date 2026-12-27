//! `NtQueryInformationToken` (D543, D794, D802, D1138, D1300).

use std::sync::Arc;

use guest_mem::{GuestPtr, to_bytes};
use nt_abi::token::Group;
use nt_abi::{NtReply, Output};
use nt_types::abi::{Plain, SidAndAttributes};
use nt_types::token::{TokenGroupsAndPrivileges, TokenSource, TokenStatistics, access as ta, class as tc, group};
use nt_types::{Handle, NtStatus};

use super::{
    ANONYMOUS, ELEVATION_FULL, ELEVATION_LIMITED, IDENTIFICATION, INTEGRITY_ATTRIBUTES, TokenKind, TokenObject,
    integrity_level, of_process, sid_of, token_of, token_privileges,
};
use crate::{CallCtx, NtLayer};

/// `GetCurrentProcessToken()`, `GetCurrentThreadToken()` and
/// `GetCurrentThreadEffectiveToken()` (`processthreadsapi.h`): handles for
/// asking only.
const PROCESS_TOKEN: Handle = Handle(-4i64 as u64);
const THREAD_TOKEN: Handle = Handle(-5i64 as u64);
const EFFECTIVE_TOKEN: Handle = Handle(-6i64 as u64);

/// The token `h` names, to ask class `class` of: `TokenSource` needs
/// `TOKEN_QUERY_SOURCE`, the others `TOKEN_QUERY` (Learn).
fn asked(b: &mut NtLayer, ctx: &CallCtx, h: Handle, class: u32) -> Result<Arc<TokenObject>, NtStatus> {
    let of_thread = |b: &mut NtLayer| crate::threads::impersonation(b, ctx, Handle::CURRENT_THREAD, 0);
    match h {
        PROCESS_TOKEN => of_process(b),
        THREAD_TOKEN => of_thread(b)?.ok_or(NtStatus::NO_TOKEN),
        EFFECTIVE_TOKEN => match of_thread(b)? {
            Some(t) => Ok(t),
            None => of_process(b),
        },
        h => token_of(b, h, if class == tc::SOURCE { ta::QUERY_SOURCE } else { ta::QUERY }),
    }
}

/// An answer that lands at `at`: its fixed part, and what the pointers there
/// point to, after it. The addresses wrap: `at` is the caller's, and one it
/// does not reach is refused when the answer is written.
struct Image {
    at: u64,
    head: usize,
    tail: Vec<u8>,
}

impl Image {
    fn new(at: u64, head: usize) -> Image {
        Image { at, head, tail: Vec::new() }
    }

    /// Put `data` after the rest: its address.
    fn put(&mut self, data: &[u8]) -> u64 {
        let to = self.at.wrapping_add((self.head + self.tail.len()) as u64);
        self.tail.extend_from_slice(data);
        to
    }

    /// `groups` as `SID_AND_ATTRIBUTES`, their SIDs put after the rest.
    fn list(&mut self, groups: &[Group]) -> Vec<u8> {
        let one = |(sid, attributes): &Group| {
            to_bytes(&SidAndAttributes { sid: self.put(sid), attributes: *attributes, ..Default::default() })
        };
        groups.iter().flat_map(one).collect()
    }

    fn finish(self, mut head: Vec<u8>) -> Vec<u8> {
        debug_assert_eq!(head.len(), self.head);
        head.extend(self.tail);
        head
    }
}

/// `TOKEN_GROUPS`; of none, its count and what aligns the list after it (run
/// 51923981536 for `AdjustTokenGroups`' previous state, D1401).
pub(super) fn token_groups(at: u64, groups: &[Group]) -> Vec<u8> {
    if groups.is_empty() {
        return vec![0; 8];
    }
    let mut image = Image::new(at, 8 + SidAndAttributes::SIZE * groups.len());
    let list = image.list(groups);
    let mut head = u64::from(groups.len() as u32).to_le_bytes().to_vec();
    head.extend(list);
    image.finish(head)
}

/// A structure of one pointer: `TOKEN_OWNER`, `TOKEN_PRIMARY_GROUP`,
/// `TOKEN_DEFAULT_DACL`, `TOKEN_APPCONTAINER_INFORMATION`; NULL for nothing.
fn pointer_to(at: u64, data: Option<&[u8]>) -> Vec<u8> {
    let mut image = Image::new(at, 8);
    let p = data.map_or(0, |d| image.put(d));
    image.finish(p.to_le_bytes().to_vec())
}

/// The bytes `groups` take: their list and their SIDs.
fn length_of(groups: &[Group]) -> u32 {
    groups.iter().map(|(s, _)| (SidAndAttributes::SIZE + s.len()) as u32).sum()
}

fn halves(luid: u64) -> [u32; 2] {
    [luid as u32, (luid >> 32) as u32]
}

/// The answer of `t` for `class` as it lands at `at`.
fn answer(t: &TokenObject, class: u32, at: u64) -> Result<Vec<u8>, NtStatus> {
    /// "Never", what Windows gives for the expiration it does not have
    /// (Learn), and the default charge of a token's dynamic part (inferred).
    const NEVER: u64 = i64::MAX as u64;
    const DYNAMIC: u32 = 4096;
    let s = t.state();
    let number = |v: u32| Ok(v.to_le_bytes().to_vec());
    // The groups as a token lists them: the mandatory label is the last.
    let groups = || {
        let mut g = s.groups.clone();
        g.push((sid_of(16, &[s.integrity]), INTEGRITY_ATTRIBUTES));
        g
    };
    match class {
        tc::USER => {
            let mut image = Image::new(at, SidAndAttributes::SIZE);
            let head = image.list(std::slice::from_ref(&s.user));
            Ok(image.finish(head))
        }
        tc::GROUPS => Ok(token_groups(at, &groups())),
        tc::PRIVILEGES => Ok(token_privileges(s.privileges.list())),
        tc::OWNER => Ok(pointer_to(at, Some(&s.owner))),
        tc::PRIMARY_GROUP => Ok(pointer_to(at, Some(&s.primary_group))),
        tc::DEFAULT_DACL => Ok(pointer_to(at, s.default_dacl.as_deref())),
        // The logon process's name, of eight characters (inferred: the
        // interactive logon's, as programs show it).
        tc::SOURCE => Ok(to_bytes(&TokenSource { name: *b"User32 \0", id: halves(t.authentication) })),
        // D909: `TokenPrimary` or `TokenImpersonation`; a primary token has
        // no level (`STATUS_INVALID_INFO_CLASS`, inferred).
        tc::TYPE => number(if t.kind == TokenKind::Primary { 1 } else { 2 }),
        tc::IMPERSONATION_LEVEL => match t.kind {
            TokenKind::Impersonation(level) => number(level),
            TokenKind::Primary => Err(NtStatus::INVALID_INFO_CLASS),
        },
        tc::STATISTICS => {
            let (token_type, impersonation_level) = match t.kind {
                TokenKind::Primary => (1, ANONYMOUS),
                TokenKind::Impersonation(level) => (2, level),
            };
            let taken = s.primary_group.len() + s.default_dacl.as_ref().map_or(0, Vec::len);
            Ok(to_bytes(&TokenStatistics {
                token_id: halves(t.id),
                authentication_id: halves(t.authentication),
                expiration_time: halves(NEVER),
                token_type,
                impersonation_level,
                dynamic_charged: DYNAMIC,
                dynamic_available: DYNAMIC.saturating_sub(taken as u32),
                group_count: groups().len() as u32,
                privilege_count: s.privileges.list().len() as u32,
                modified_id: halves(s.modified),
            }))
        }
        tc::RESTRICTED_SIDS => Ok(token_groups(at, &s.restricting)),
        tc::SESSION_ID => number(s.session),
        tc::GROUPS_AND_PRIVILEGES => {
            // "The SIDs in the access token" (Learn): the user's is the first.
            // Inferred: run 52106714478 had not the groups alone (D1417).
            let mut all = vec![s.user.clone()];
            all.extend(groups());
            let restricting = &s.restricting;
            let privileges = token_privileges(s.privileges.list()).split_off(4);
            let lists = SidAndAttributes::SIZE * (all.len() + restricting.len());
            let head = TokenGroupsAndPrivileges::SIZE;
            let mut image = Image::new(at, head + lists);
            let mut both = image.list(&all);
            both.extend(image.list(restricting));
            let sids = at.wrapping_add(head as u64);
            let info = TokenGroupsAndPrivileges {
                sid_count: all.len() as u32,
                sid_length: length_of(&all),
                sids,
                restricted_sid_count: restricting.len() as u32,
                restricted_sid_length: length_of(restricting),
                restricted_sids: match restricting.len() {
                    0 => 0,
                    _ => sids.wrapping_add((SidAndAttributes::SIZE * all.len()) as u64),
                },
                privilege_count: s.privileges.list().len() as u32,
                privilege_length: privileges.len() as u32,
                privileges: image.put(&privileges),
                authentication_id: halves(t.authentication),
            };
            let mut head = to_bytes(&info);
            head.extend(both);
            Ok(image.finish(head))
        }
        tc::SANDBOX_INERT => number(s.sandbox_inert.into()),
        tc::ORIGIN => Ok(t.origin.to_le_bytes().to_vec()),
        tc::ELEVATION_TYPE => number(s.elevation),
        tc::ELEVATION => number((s.elevation == ELEVATION_FULL).into()),
        // A `BOOLEAN` (run 51923981536, D1401).
        tc::HAS_RESTRICTIONS => Ok(vec![s.filtered.into()]),
        tc::VIRTUALIZATION_ALLOWED => number(s.virtualization_allowed.into()),
        tc::VIRTUALIZATION_ENABLED => number(s.virtualization_enabled.into()),
        tc::INTEGRITY_LEVEL => Ok(integrity_level(at, s.integrity).to_vec()),
        tc::MANDATORY_POLICY => number(s.policy),
        tc::LOGON_SID => {
            let logon = |(_, a): &&Group| a & group::LOGON_ID == group::LOGON_ID;
            let sid = s.groups.iter().find(logon).ok_or(NtStatus::NOT_FOUND)?;
            Ok(token_groups(at, std::slice::from_ref(sid)))
        }
        tc::IS_RESTRICTED => number(s.restricted.into()),
        // No program here runs in an app container or a silo, or with user
        // interface access, and no device takes part in a logon.
        tc::UI_ACCESS
        | tc::IS_APP_CONTAINER
        | tc::APP_CONTAINER_NUMBER
        | tc::PRIVATE_NAME_SPACE
        | tc::IS_LESS_PRIVILEGED_APP_CONTAINER
        | tc::IS_SANDBOXED => number(0),
        tc::CAPABILITIES | tc::DEVICE_GROUPS | tc::RESTRICTED_DEVICE_GROUPS => Ok(token_groups(at, &[])),
        // `TOKEN_PROCESS_TRUST_LEVEL`: no program here is a protected one.
        tc::APP_CONTAINER_SID | tc::PROCESS_TRUST_LEVEL => Ok(pointer_to(at, None)),
        c if c != 0 && c < tc::MAX => Err(NtStatus::NOT_IMPLEMENTED),
        _ => Err(NtStatus::INVALID_INFO_CLASS),
    }
}

/// `NtQueryInformationToken`: what the token says for `class`. A buffer too
/// small is `STATUS_BUFFER_TOO_SMALL` with the size in `ReturnLength`;
/// `TokenElevation` takes a buffer of its size only
/// (`STATUS_INFO_LENGTH_MISMATCH`; run 51923981536, D1401).
pub(crate) fn query(
    b: &mut NtLayer,
    ctx: &CallCtx,
    token: Handle,
    class: u32,
    buffer: u64,
    length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let t = asked(b, ctx, token, class)?;
    if class == tc::LINKED_TOKEN {
        return linked(b, &t, buffer, length, return_length);
    }
    let data = answer(&t, class, buffer)?;
    let size = data.len() as u32;
    let mut outputs = Vec::new();
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, size));
    }
    if class == tc::ELEVATION && length != size {
        return Ok(NtReply::Out { status: NtStatus::INFO_LENGTH_MISMATCH, outputs });
    }
    if length < size {
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    outputs.insert(0, Output::new(buffer, data));
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// `TokenLinkedToken`: a handle to the other token of a user who has two. An
/// elevated token's is the limited one, for identification only (Learn: a
/// caller without `SeTcbPrivilege`); a standard user has one token, so there
/// is none, `STATUS_NO_SUCH_LOGON_SESSION`. A buffer of another size is
/// `STATUS_INFO_LENGTH_MISMATCH` before that, and the size is given back in
/// each case (run 51923981536, D1326).
fn linked(
    b: &mut NtLayer,
    t: &TokenObject,
    buffer: u64,
    length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    const SIZE: u32 = 8;
    let mut state = t.state().clone();
    let extra: Vec<_> = return_length.map(|rl| Output::u32(rl, SIZE)).into_iter().collect();
    if length != SIZE {
        return Ok(NtReply::Out { status: NtStatus::INFO_LENGTH_MISMATCH, outputs: extra });
    }
    if state.elevation != ELEVATION_FULL {
        return Ok(NtReply::Out { status: NtStatus::NO_SUCH_LOGON_SESSION, outputs: extra });
    }
    super::change::limit(&mut state);
    debug_assert_eq!(state.elevation, ELEVATION_LIMITED);
    let copy = super::change::copy_of(b, t, TokenKind::Impersonation(IDENTIFICATION), state);
    match super::reply(b, copy, ta::ALL, false, GuestPtr::new(buffer))? {
        NtReply::Handle { status, handle, handle_out, .. } => Ok(NtReply::Handle { status, handle, handle_out, extra }),
        r => Ok(r),
    }
}
