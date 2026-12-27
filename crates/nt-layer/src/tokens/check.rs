//! What a token may do (D909, D1300): `NtAccessCheck`, its forms by object
//! type, and `NtPrivilegeCheck`. `rtl::access` decides.

use guest_mem::GuestPtr;
use nt_abi::token::CheckByType;
use nt_abi::{NtReply, Output};
use nt_types::token::access as ta;
use nt_types::{Handle, NtStatus};
use rtl::access::{Client, Node, Used, check_tree, is_tree};
use rtl::secdesc::Mapping;

use super::{IDENTIFICATION, State, TokenKind, token_of, token_privileges};
use crate::NtLayer;

/// `SeSecurityPrivilege`, `SeTakeOwnershipPrivilege`.
const SECURITY: u64 = 8;
const TAKE_OWNERSHIP: u64 = 9;
/// `TOKEN_MANDATORY_POLICY_NO_WRITE_UP`: the integrity level counts.
const NO_WRITE_UP: u32 = 1;
/// `SE_PRIVILEGE_USED_FOR_ACCESS`, `PRIVILEGE_SET_ALL_NECESSARY`.
const USED_FOR_ACCESS: u32 = 0x8000_0000;
const ALL_NECESSARY: u32 = 1;

/// `PRIVILEGE_SET` with room for one `LUID_AND_ATTRIBUTES`: what
/// `NtAccessCheck` needs at least (Learn's `AccessCheck`: the buffer is
/// `ERROR_INSUFFICIENT_BUFFER` below it, the size given back).
const PRIVILEGE_SET_SIZE: u32 = 20;

/// The client's token for an access check: an impersonation token
/// (`STATUS_NO_IMPERSONATION_TOKEN`) at the identification level or above
/// (`STATUS_BAD_IMPERSONATION_LEVEL`), opened with `TOKEN_QUERY` (Learn).
fn client(b: &NtLayer, token: Handle) -> Result<State, NtStatus> {
    let (t, access) = super::token_and_access(b, token)?;
    match t.kind {
        TokenKind::Primary => Err(NtStatus::NO_IMPERSONATION_TOKEN),
        _ if access & ta::QUERY == 0 => Err(NtStatus::ACCESS_DENIED),
        TokenKind::Impersonation(level) if level < IDENTIFICATION => Err(NtStatus::BAD_IMPERSONATION_LEVEL),
        TokenKind::Impersonation(_) => {
            let s = t.state().clone();
            Ok(s)
        }
    }
}

/// The access granted when only one answer is given: all that was asked for,
/// or none.
fn whole(n: &Node) -> u32 {
    if n.status == 0 { n.granted } else { 0 }
}

/// Decide for each of `nodes`.
fn decide(
    s: &State,
    sd: &[u8],
    principal: Option<&[u8]>,
    desired: u32,
    mapping: [u32; 4],
    nodes: &mut [Node],
) -> Result<Used, NtStatus> {
    let [read, write, execute, all] = mapping;
    let holds = |sid: &[u8], deny: bool| s.holds(sid, deny);
    let restricts = |sid: &[u8], _: bool| s.restricts(sid);
    let client = Client {
        holds: &holds,
        restricting: if s.restricted { Some(&restricts) } else { None },
        write_only: s.write_restricted,
        security: s.privileges.enabled(SECURITY),
        take_ownership: s.privileges.enabled(TAKE_OWNERSHIP),
        integrity: (s.policy & NO_WRITE_UP != 0).then_some(s.integrity),
    };
    let m = Mapping { read, write, execute, all };
    check_tree(sd, &client, principal, desired, &m, nodes).map_err(|e| NtStatus(e.status()))
}

/// A NULL `PrivilegeSet` of any length but 0 is `STATUS_ACCESS_VIOLATION` and
/// leaves the length alone; of none it is too small as any other (run
/// 51923981536, D1326). That it comes before the access is looked at is
/// inferred.
fn has_set(set: u64, length: u32) -> Result<(), NtStatus> {
    if set == 0 && length != 0 { Err(NtStatus::ACCESS_VIOLATION) } else { Ok(()) }
}

/// The `PRIVILEGE_SET` of the privileges `used`, for a buffer of `given`
/// bytes at `set`; or the reply that asks for a larger one.
fn privilege_set(used: Used, set: u64, length: GuestPtr<u32>, given: u32) -> Result<Result<Output, NtReply>, NtStatus> {
    let list: Vec<(u64, u32)> = [(used.security, SECURITY), (used.take_ownership, TAKE_OWNERSHIP)]
        .into_iter()
        .filter(|(u, _)| *u)
        .map(|(_, p)| (p, USED_FOR_ACCESS))
        .collect();
    // PrivilegeCount, Control, Privilege[].
    let mut data = token_privileges(&list);
    data.splice(4..4, 0u32.to_le_bytes());
    let needed = PRIVILEGE_SET_SIZE.max(data.len() as u32);
    if given < needed {
        let outputs = vec![Output::u32(length, needed)];
        return Ok(Err(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs }));
    }
    Ok(Ok(Output::new(set, data)))
}

/// `NtAccessCheck`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn access_check(
    b: &mut NtLayer,
    sd: &[u8],
    token: Handle,
    desired: u32,
    mapping: [u32; 4],
    privileges: u64,
    privileges_length: GuestPtr<u32>,
    given_length: u32,
    granted: GuestPtr<u32>,
    status: GuestPtr<u32>,
) -> Result<NtReply, NtStatus> {
    let s = client(b, token)?;
    has_set(privileges, given_length)?;
    let mut nodes = [Node::default()];
    let used = decide(&s, sd, None, desired, mapping, &mut nodes)?;
    let set = match privilege_set(used, privileges, privileges_length, given_length)? {
        Ok(set) => set,
        Err(r) => return Ok(r),
    };
    let outputs = vec![set, Output::u32(granted, whole(&nodes[0])), Output::u32(status, nodes[0].status)];
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// `NtAccessCheckByType`, whose one answer is the root's, and
/// `NtAccessCheckByTypeResultList`, with one for each type. A list that is no
/// tree is `STATUS_INVALID_PARAMETER`, as is an empty one for the second
/// (Learn's `OBJECT_TYPE_LIST`); the first then checks without types.
pub(super) fn by_type(b: &mut NtLayer, c: &CheckByType) -> Result<NtReply, NtStatus> {
    let s = client(b, c.token)?;
    has_set(c.privileges, c.given_length)?;
    let mut nodes: Vec<Node> = c.types.iter().map(|&(level, guid)| Node::new(level, guid)).collect();
    if nodes.is_empty() && !c.list {
        nodes.push(Node::default());
    }
    if !is_tree(&nodes) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let used = decide(&s, &c.sd, c.principal.as_deref(), c.desired, c.mapping, &mut nodes)?;
    let set = match privilege_set(used, c.privileges, c.privileges_length, c.given_length)? {
        Ok(set) => set,
        Err(r) => return Ok(r),
    };
    let nodes = if c.list { &nodes[..] } else { &nodes[..1] };
    let list = |of: fn(&Node) -> u32| nodes.iter().flat_map(|n| of(n).to_le_bytes()).collect();
    let granted = list(if c.list { |n| n.granted } else { whole });
    let outputs = vec![set, Output::new(c.granted.addr(), granted), Output::new(c.status.addr(), list(|n| n.status))];
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// `NtPrivilegeCheck`: are the privileges of the `PRIVILEGE_SET` at `set`
/// enabled, all of them or any by `control`? Those that are get
/// `SE_PRIVILEGE_USED_FOR_ACCESS` there. The handle needs `TOKEN_QUERY`; an
/// impersonation token must be at the identification level at least (Learn's
/// `PrivilegeCheck`), a primary one is taken (inferred).
pub(super) fn privileges(
    b: &mut NtLayer,
    token: Handle,
    set: u64,
    control: u32,
    asked: Vec<(u64, u32)>,
    result: GuestPtr<u8>,
) -> Result<NtReply, NtStatus> {
    let t = token_of(b, token, ta::QUERY)?;
    if matches!(t.kind, TokenKind::Impersonation(level) if level < IDENTIFICATION) {
        return Err(NtStatus::BAD_IMPERSONATION_LEVEL);
    }
    let s = t.state();
    let has = |l: u64| s.privileges.enabled(l);
    let held = asked.iter().filter(|(l, _)| has(*l)).count();
    let yes = if control & ALL_NECESSARY != 0 { held == asked.len() } else { held > 0 };
    let marked: Vec<_> =
        asked.iter().map(|&(l, a)| (l, if has(l) { a | USED_FOR_ACCESS } else { a & !USED_FOR_ACCESS })).collect();
    // The array after PrivilegeCount and Control.
    let outputs = vec![
        Output::new(set + 8, token_privileges(&marked).split_off(4)),
        Output::new(result.addr(), vec![yes.into()]),
    ];
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}
