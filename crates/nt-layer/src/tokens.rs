//! Process tokens (D543): `NtOpenProcessToken(Ex)` on a process
//! `NtOpenProcess` can open, and `NtQueryInformationToken` for
//! `TokenIntegrityLevel` and `TokenUser` (D794). Every process of a prefix
//! runs as the prefix's one user, at the medium integrity level or, elevated,
//! at the high one (D1138), so a token object holds nothing but its handle's
//! rights. Another process's token answers as this process's own does.
//!
//! D798: the process's own token can also be opened with
//! `TOKEN_ADJUST_PRIVILEGES`, and `NtAdjustPrivilegesToken` enables and
//! disables its privileges, which the NT layer keeps for the process
//! ([`Privileges`]). Another process's token stays query-only: its
//! privileges live in that process.

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::abi::{
    AccessAllowedAce, AceHeader, Acl, Plain, Sid, SidAndAttributes, TokenDefaultDacl, TokenMandatoryLabel, TokenOwner,
    TokenPrimaryGroup,
};
use nt_types::sync::process as pr;
use nt_types::{Handle, NtStatus};

use crate::handles::Entry;
use crate::{Access, NtLayer, Object};

/// `TOKEN_QUERY`, `TOKEN_QUERY_SOURCE` and `READ_CONTROL`: the rights any
/// token is opened with (D543).
pub const QUERY: u32 = 0x0008;
pub const QUERY_SOURCE: u32 = 0x0010;
pub const READ_CONTROL: u32 = 0x0002_0000;
const GRANTABLE: u32 = QUERY | QUERY_SOURCE | READ_CONTROL;
/// `TOKEN_ADJUST_PRIVILEGES`: also granted on the process's own token
/// (D798).
pub const ADJUST_PRIVILEGES: u32 = 0x0020;
const GRANTABLE_OWN: u32 = GRANTABLE | ADJUST_PRIVILEGES;

/// What a token handle names (D909).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// A process's primary token (D543).
    Primary,
    /// A thread's impersonation token, at its `SECURITY_IMPERSONATION_LEVEL`.
    Impersonation(u32),
}

/// `TOKEN_ALL_ACCESS`, `TOKEN_IMPERSONATE`, `TOKEN_WRITE` (`winnt.h`):
/// an impersonation token of the process's own identity is opened with any
/// token right, as the default DACL grants its user `GENERIC_ALL` (D802).
const TOKEN_ALL_ACCESS: u32 = 0x000F_01FF;
pub const IMPERSONATE: u32 = 0x0004;
const TOKEN_WRITE: u32 = READ_CONTROL | 0xE0;
const GENERIC_WRITE: u32 = 0x4000_0000;
/// `SECURITY_IMPERSONATION_LEVEL`.
pub const ANONYMOUS: u32 = 0;
pub const IDENTIFICATION: u32 = 1;
pub const IMPERSONATION: u32 = 2;
pub const DELEGATION: u32 = 3;
/// `TokenType`, `TokenImpersonationLevel`.
const TOKEN_TYPE: u32 = 8;
const TOKEN_IMPERSONATION_LEVEL: u32 = 9;
/// `TOKEN_READ` and `TOKEN_EXECUTE`, what GENERIC_READ and GENERIC_EXECUTE
/// map to.
const TOKEN_READ: u32 = READ_CONTROL | QUERY;
const TOKEN_EXECUTE: u32 = READ_CONTROL;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_EXECUTE: u32 = 0x2000_0000;
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const OBJ_INHERIT: u32 = 2;

/// `TokenUser`.
pub const TOKEN_USER: u32 = 1;
/// `TokenOwner`, `TokenPrimaryGroup`, `TokenDefaultDacl`.
pub const TOKEN_OWNER: u32 = 4;
pub const TOKEN_PRIMARY_GROUP: u32 = 5;
pub const TOKEN_DEFAULT_DACL: u32 = 6;
/// `TokenRestrictedSids` (D1175).
pub const TOKEN_RESTRICTED_SIDS: u32 = 11;
/// `TokenElevationType`, and its values `TokenElevationTypeDefault` and
/// `TokenElevationTypeFull`; `TokenElevation` (D1138).
pub const TOKEN_ELEVATION_TYPE: u32 = 18;
const ELEVATION_DEFAULT: u32 = 1;
const ELEVATION_FULL: u32 = 2;
pub const TOKEN_ELEVATION: u32 = 20;
/// `TokenIntegrityLevel`.
pub const TOKEN_INTEGRITY_LEVEL: u32 = 25;
/// `DOMAIN_GROUP_RID_USERS` (513): a workgroup machine's "None" group.
const DOMAIN_GROUP_RID_USERS: u32 = 513;
/// `GENERIC_ALL`, and `GENERIC_READ | GENERIC_EXECUTE`.
const GENERIC_ALL: u32 = 0x1000_0000;
/// `S-1-5-18`, LocalSystem.
const LOCAL_SYSTEM: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
/// One past the last `TOKEN_INFORMATION_CLASS` value 10.0.26100 defines:
/// the others below it fail with `STATUS_NOT_IMPLEMENTED`.
const MAX_TOKEN_CLASS: u32 = 49;
/// `SECURITY_MANDATORY_MEDIUM_RID`.
pub const MEDIUM_RID: u32 = 0x2000;
/// `SECURITY_MANDATORY_HIGH_RID`: an elevated process's level (D1138).
pub const HIGH_RID: u32 = 0x3000;
/// `SE_GROUP_INTEGRITY | SE_GROUP_INTEGRITY_ENABLED`.
const INTEGRITY_ATTRIBUTES: u32 = 0x60;
/// `TOKEN_MANDATORY_LABEL` (16 bytes) and the label SID after it (12).
pub const INTEGRITY_LEVEL_SIZE: usize = TokenMandatoryLabel::SIZE + Sid::SIZE;

/// Token rights with GENERIC_READ and GENERIC_EXECUTE mapped (and
/// MAXIMUM_ALLOWED as every query right), for a duplicate's check.
pub(crate) fn map(access: u32) -> u32 {
    map_for(access, GRANTABLE)
}

fn map_for(access: u32, grantable: u32) -> u32 {
    let mut a = access & !(GENERIC_READ | GENERIC_EXECUTE | MAXIMUM_ALLOWED);
    if access & GENERIC_READ != 0 {
        a |= TOKEN_READ;
    }
    if access & GENERIC_EXECUTE != 0 {
        a |= TOKEN_EXECUTE;
    }
    if access & MAXIMUM_ALLOWED != 0 {
        a |= grantable;
    }
    a
}

/// The rights a token handle is opened with, or `ACCESS_DENIED` for a
/// right beyond querying, or beyond querying and adjusting privileges on
/// the process's own token (`own`, D798).
fn granted(access: u32, own: bool) -> Result<u32, NtStatus> {
    let grantable = if own { GRANTABLE_OWN } else { GRANTABLE };
    let a = map_for(access, grantable);
    if a & !grantable != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(a)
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
/// (Learn). Only the process's own token is opened with that right, so the
/// privileges changed are the process's. A previous-state buffer too small
/// is `STATUS_BUFFER_TOO_SMALL` with nothing changed and the size in
/// `ReturnLength` (Learn); `ReturnLength` gets the size in every answer
/// (inferred). An entry the token does not hold makes the answer
/// `STATUS_NOT_ALL_ASSIGNED`, a success (Learn's `ERROR_NOT_ALL_ASSIGNED`).
pub(crate) fn adjust(
    b: &mut NtLayer,
    token: Handle,
    disable_all: bool,
    entries: &[(u64, u32)],
    length: u32,
    previous: u64,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let e = b.handles.get(token)?;
    match e.object {
        Object::Token(TokenKind::Primary) => {}
        // A thread's own privileges are not kept (D909, `limit
        // impersonation-privileges`).
        Object::Token(TokenKind::Impersonation(_)) => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
    if e.access.0 & ADJUST_PRIVILEGES == 0 || previous != 0 && e.access.0 & QUERY == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let mut next = b.privileges.clone();
    let (changed, all) = next.adjust(disable_all, entries);
    let data = token_privileges(&changed);
    let mut outputs = Vec::new();
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, data.len() as u32));
    }
    if previous != 0 {
        if (length as usize) < data.len() {
            return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
        }
        outputs.insert(0, Output::new(previous, data));
    }
    b.privileges = next;
    let status = if all { NtStatus::SUCCESS } else { NtStatus::NOT_ALL_ASSIGNED };
    Ok(NtReply::Out { status, outputs })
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
    if attributes & !OBJ_INHERIT != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let own =
        matches!(crate::process::process_of(b, process, pr::QUERY_LIMITED_INFORMATION)?, crate::process::Proc::Current);
    let access = granted(access, own)?;
    let entry = Entry {
        object: Object::Token(TokenKind::Primary),
        access: Access(access),
        inherit: attributes & OBJ_INHERIT != 0,
        protect: false,
    };
    let handle = b.handles.insert_entry(entry)?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The `TOKEN_MANDATORY_LABEL` of the level `rid` as it lands at `buffer`:
/// the label's SID pointer is to the SID right after it.
pub fn integrity_level(buffer: u64, rid: u32) -> [u8; INTEGRITY_LEVEL_SIZE] {
    let mut out = [0u8; INTEGRITY_LEVEL_SIZE];
    // The SID right after the label.
    let sid_at = buffer + TokenMandatoryLabel::SIZE as u64;
    let label = SidAndAttributes { sid: sid_at, attributes: INTEGRITY_ATTRIBUTES, ..Default::default() };
    TokenMandatoryLabel { label }.write_to(&mut out);
    // S-1-16-rid: revision 1, one sub-authority, authority 16.
    let sid =
        Sid { revision: 1, sub_authority_count: 1, identifier_authority: [0, 0, 0, 0, 0, 16], sub_authority: [rid] };
    sid.write_to(&mut out[TokenMandatoryLabel::SIZE..]);
    out
}

/// The `TOKEN_USER` of the prefix's user (D794) as it lands at `buffer`:
/// a `SID_AND_ATTRIBUTES` whose SID follows it, attributes 0 (Learn: the
/// user's attributes are not used). The SID is the one the registry store
/// made for the prefix, `S-1-5-21-a-b-c-1001`, whose hive is HKU's user
/// hive, so the token, HKCU and the registry's descriptors agree.
pub fn token_user(buffer: u64, user_sid: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; SidAndAttributes::SIZE];
    let user = SidAndAttributes { sid: buffer + SidAndAttributes::SIZE as u64, attributes: 0, ..Default::default() };
    user.write_to(&mut out);
    out.extend_from_slice(user_sid);
    out
}

/// A structure of one pointer (`TOKEN_OWNER`, `TOKEN_PRIMARY_GROUP`,
/// `TOKEN_DEFAULT_DACL`): the pointer to what follows it, then `tail`.
fn pointer_then<T: Plain>(head: T, tail: &[u8]) -> Vec<u8> {
    let mut out = encoded(head);
    out.extend_from_slice(tail);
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
/// the logon session's SID (`S-1-5-5-0-…`); minwine's token has no logon
/// session, so that ACE is left out (`limit token-logon-sid`). The
/// standard user's DACL is inferred from the administrator's.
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

/// `NtQueryInformationToken` (D543, D794, D802): `TokenUser`,
/// `TokenOwner`, `TokenPrimaryGroup`, `TokenDefaultDacl` and
/// `TokenIntegrityLevel`, with `TOKEN_QUERY`. The owner is the user and
/// the primary group the user's domain's RID 513, as a standard user's
/// token has them (D802: the run's token was an elevated administrator's,
/// whose owner is Administrators; its primary group was the user's
/// domain's 513, observed). A buffer too small is
/// `STATUS_BUFFER_TOO_SMALL` with the size in `ReturnLength`.
pub(crate) fn query(
    b: &mut NtLayer,
    token: Handle,
    class: u32,
    buffer: u64,
    length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let e = b.handles.get(token)?;
    let Object::Token(kind) = e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & QUERY == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let data = match class {
        // D909: `TokenPrimary` (1) or `TokenImpersonation` (2), and an
        // impersonation token's level; a primary token has no level
        // (`STATUS_INVALID_INFO_CLASS`, inferred).
        TOKEN_TYPE => (if kind == TokenKind::Primary { 1u32 } else { 2 }).to_le_bytes().to_vec(),
        TOKEN_IMPERSONATION_LEVEL => match kind {
            TokenKind::Impersonation(level) => level.to_le_bytes().to_vec(),
            TokenKind::Primary => return Err(NtStatus::INVALID_INFO_CLASS),
        },
        TOKEN_INTEGRITY_LEVEL => integrity_level(buffer, if b.elevated() { HIGH_RID } else { MEDIUM_RID }).to_vec(),
        TOKEN_ELEVATION_TYPE => (if b.elevated() { ELEVATION_FULL } else { ELEVATION_DEFAULT }).to_le_bytes().to_vec(),
        TOKEN_ELEVATION => u32::from(b.elevated()).to_le_bytes().to_vec(),
        TOKEN_USER => token_user(buffer, &user_sid(b)?),
        TOKEN_OWNER => {
            let at = buffer + TokenOwner::SIZE as u64;
            pointer_then(TokenOwner { owner: at }, &user_sid(b)?)
        }
        TOKEN_PRIMARY_GROUP => {
            let at = buffer + TokenPrimaryGroup::SIZE as u64;
            let group = domain_sid(&user_sid(b)?, DOMAIN_GROUP_RID_USERS);
            pointer_then(TokenPrimaryGroup { primary_group: at }, &group)
        }
        TOKEN_DEFAULT_DACL => {
            let at = buffer + TokenDefaultDacl::SIZE as u64;
            pointer_then(TokenDefaultDacl { default_dacl: at }, &default_dacl(&user_sid(b)?))
        }
        // No token here is restricted: a `TOKEN_GROUPS` of none, its count
        // alone (the size is inferred; D1175).
        TOKEN_RESTRICTED_SIDS => 0u32.to_le_bytes().to_vec(),
        2..MAX_TOKEN_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    let size = data.len() as u32;
    let mut outputs = Vec::new();
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, size));
    }
    if length < size {
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    outputs.insert(0, Output::new(buffer, data));
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// An impersonation token's level, for `ThreadImpersonationToken` (D909):
/// the handle needs `TOKEN_IMPERSONATE`; a primary token is
/// `STATUS_BAD_TOKEN_TYPE` (Learn's `SetThreadToken`).
pub(crate) fn impersonation_level(b: &NtLayer, token: Handle) -> Result<u32, NtStatus> {
    let e = b.handles.get(token)?;
    match e.object {
        Object::Token(TokenKind::Impersonation(level)) if e.access.0 & IMPERSONATE != 0 => Ok(level),
        Object::Token(TokenKind::Impersonation(_)) => Err(NtStatus::ACCESS_DENIED),
        Object::Token(TokenKind::Primary) => Err(NtStatus::BAD_TOKEN_TYPE),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// Rights on an impersonation token (D909): any token right, generic ones
/// mapped; another right is `STATUS_ACCESS_DENIED`.
fn granted_impersonation(access: u32) -> Result<u32, NtStatus> {
    let mut a = map_for(access & !GENERIC_WRITE & !GENERIC_ALL, TOKEN_ALL_ACCESS);
    if access & GENERIC_WRITE != 0 {
        a |= TOKEN_WRITE;
    }
    if access & GENERIC_ALL != 0 {
        a |= TOKEN_ALL_ACCESS;
    }
    if a & !TOKEN_ALL_ACCESS != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(a)
}

/// `NtOpenThreadToken(Ex)` (D909): the thread's impersonation token. The
/// thread handle needs `THREAD_QUERY_LIMITED_INFORMATION` (inferred). A
/// thread with none is `STATUS_NO_TOKEN`, an anonymous one
/// `STATUS_CANT_OPEN_ANONYMOUS` (Learn's `OpenThreadToken`). `OpenAsSelf`
/// changes nothing: the thread and the process are the same user.
pub(crate) fn open_thread(
    b: &mut NtLayer,
    ctx: &crate::CallCtx,
    thread: Handle,
    access: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    if attributes & !OBJ_INHERIT != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let level = crate::threads::impersonation(b, ctx, thread, nt_types::sync::thread::QUERY_LIMITED_INFORMATION)?
        .ok_or(NtStatus::NO_TOKEN)?;
    if level == ANONYMOUS {
        return Err(NtStatus::CANT_OPEN_ANONYMOUS);
    }
    let access = granted_impersonation(access)?;
    let entry = Entry {
        object: Object::Token(TokenKind::Impersonation(level)),
        access: Access(access),
        inherit: attributes & OBJ_INHERIT != 0,
        protect: false,
    };
    let handle = b.handles.insert_entry(entry)?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// `NtImpersonateThread` (D909): the server thread (`THREAD_IMPERSONATE`)
/// impersonates the client thread (`THREAD_DIRECT_IMPERSONATION`) at the
/// quality of service's level, at most the client's own when the client
/// impersonates (inferred). Every thread of a process is the process's
/// user, so the token is the process's identity. A level past
/// `SecurityDelegation` is `STATUS_BAD_IMPERSONATION_LEVEL` (inferred).
pub(crate) fn impersonate_thread(
    b: &mut NtLayer,
    ctx: &crate::CallCtx,
    server: Handle,
    client: Handle,
    level: u32,
) -> Result<NtReply, NtStatus> {
    use nt_types::sync::thread as th;
    if level > DELEGATION {
        return Err(NtStatus::BAD_IMPERSONATION_LEVEL);
    }
    crate::threads::impersonation(b, ctx, server, th::IMPERSONATE)?;
    let client_level = crate::threads::impersonation(b, ctx, client, th::DIRECT_IMPERSONATION)?;
    let level = client_level.map_or(level, |c| c.min(level));
    crate::threads::set_impersonation(b, ctx, server, th::IMPERSONATE, Some(level))?;
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// `PRIVILEGE_SET` with room for one `LUID_AND_ATTRIBUTES`: what
/// `NtAccessCheck` needs at least (Learn's `AccessCheck`: the buffer is
/// `ERROR_INSUFFICIENT_BUFFER` below it, the size given back).
pub const PRIVILEGE_SET_SIZE: u32 = 20;

/// `NtAccessCheck` (D909): the verdict of `rtl::access::check` for the
/// token's user and enabled groups. The token must be an impersonation
/// token (`STATUS_NO_IMPERSONATION_TOKEN`) at the identification level or
/// above (`STATUS_BAD_IMPERSONATION_LEVEL`), opened with `TOKEN_QUERY`
/// (Learn). The privilege set is written empty: no privilege is used.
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
    let e = b.handles.get(token)?;
    let level = match e.object {
        Object::Token(TokenKind::Impersonation(level)) => level,
        Object::Token(TokenKind::Primary) => return Err(NtStatus::NO_IMPERSONATION_TOKEN),
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    if e.access.0 & QUERY == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if level < IDENTIFICATION {
        return Err(NtStatus::BAD_IMPERSONATION_LEVEL);
    }
    let m = rtl::secdesc::Mapping { read: mapping[0], write: mapping[1], execute: mapping[2], all: mapping[3] };
    let user = user_sid(b)?;
    let elevated = b.elevated();
    let holds = |s: &[u8]| s == user.as_slice() || rtl::sid::is_enabled_group(s, elevated);
    let verdict = rtl::access::check(sd, &holds, desired, &m).map_err(|e| NtStatus(e.status()))?;
    if given_length < PRIVILEGE_SET_SIZE {
        let outputs = vec![Output::u32(privileges_length, PRIVILEGE_SET_SIZE)];
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    if privileges == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let (g, st) = match verdict {
        Ok(g) => (g, NtStatus::SUCCESS.to_raw()),
        Err(st) => (0, st),
    };
    let outputs = vec![Output::new(privileges, vec![0; 8]), Output::u32(granted, g), Output::u32(status, st)];
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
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
        let owner = pointer_then(TokenOwner { owner: 0x1008 }, &user);
        assert_eq!(&owner[..8], &0x1008u64.to_le_bytes());
        assert_eq!(owner.len(), 8 + 28);
    }

    #[test]
    fn only_query_rights_are_granted() {
        assert_eq!(granted(QUERY, false), Ok(QUERY));
        assert_eq!(granted(GENERIC_READ, false), Ok(TOKEN_READ));
        assert_eq!(granted(MAXIMUM_ALLOWED, false), Ok(GRANTABLE));
        // TOKEN_ADJUST_PRIVILEGES: the process's own token only (D798).
        assert_eq!(granted(0x20 | QUERY, false), Err(NtStatus::ACCESS_DENIED));
        assert_eq!(granted(0x20 | QUERY, true), Ok(0x28));
        assert_eq!(granted(MAXIMUM_ALLOWED, true), Ok(GRANTABLE_OWN));
        assert_eq!(granted(0x4000_0000, true), Err(NtStatus::ACCESS_DENIED), "GENERIC_WRITE");
        // TOKEN_ADJUST_GROUPS and TOKEN_ADJUST_DEFAULT stay refused.
        assert_eq!(granted(0x40, true), Err(NtStatus::ACCESS_DENIED));
        assert_eq!(granted(0x80, true), Err(NtStatus::ACCESS_DENIED));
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
    fn the_token_user_points_at_the_sid_after_it() {
        let sid = crate::registry::security::sid("S-1-5-21-1-2-3-1001").unwrap();
        let u = token_user(0x1000, &sid);
        assert_eq!(u.len(), 16 + 28);
        assert_eq!(u64::from_le_bytes(u[0..8].try_into().unwrap()), 0x1010);
        assert_eq!(u32::from_le_bytes(u[8..12].try_into().unwrap()), 0);
        assert_eq!(&u[16..], &sid[..]);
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
