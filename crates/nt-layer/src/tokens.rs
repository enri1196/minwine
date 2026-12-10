//! Read-only process tokens (D543): `NtOpenProcessToken(Ex)` on a process
//! `NtOpenProcess` can open, and `NtQueryInformationToken` for
//! `TokenIntegrityLevel` and `TokenUser` (D794). Every process of a prefix
//! runs as the prefix's one user at the medium integrity level, so every
//! token says the same and a token object holds nothing but its handle's
//! rights.

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::abi::{Plain, Sid, SidAndAttributes, TokenMandatoryLabel};
use nt_types::sync::process as pr;
use nt_types::{Handle, NtStatus};

use crate::handles::Entry;
use crate::{Access, NtLayer, Object};

/// `TOKEN_QUERY`, `TOKEN_QUERY_SOURCE` and `READ_CONTROL`: the only rights
/// a token is opened with (D543).
pub const QUERY: u32 = 0x0008;
pub const QUERY_SOURCE: u32 = 0x0010;
pub const READ_CONTROL: u32 = 0x0002_0000;
const GRANTABLE: u32 = QUERY | QUERY_SOURCE | READ_CONTROL;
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
/// `TokenIntegrityLevel`.
pub const TOKEN_INTEGRITY_LEVEL: u32 = 25;
/// One past the last `TOKEN_INFORMATION_CLASS` value 10.0.26100 defines:
/// the others below it fail with `STATUS_NOT_IMPLEMENTED`.
const MAX_TOKEN_CLASS: u32 = 49;
/// `SECURITY_MANDATORY_MEDIUM_RID`.
pub const MEDIUM_RID: u32 = 0x2000;
/// `SE_GROUP_INTEGRITY | SE_GROUP_INTEGRITY_ENABLED`.
const INTEGRITY_ATTRIBUTES: u32 = 0x60;
/// `TOKEN_MANDATORY_LABEL` (16 bytes) and the label SID after it (12).
pub const INTEGRITY_LEVEL_SIZE: usize = TokenMandatoryLabel::SIZE + Sid::SIZE;

/// Token rights with GENERIC_READ and GENERIC_EXECUTE mapped (and
/// MAXIMUM_ALLOWED as every query right), for a duplicate's check.
pub(crate) fn map(access: u32) -> u32 {
    let mut a = access & !(GENERIC_READ | GENERIC_EXECUTE | MAXIMUM_ALLOWED);
    if access & GENERIC_READ != 0 {
        a |= TOKEN_READ;
    }
    if access & GENERIC_EXECUTE != 0 {
        a |= TOKEN_EXECUTE;
    }
    if access & MAXIMUM_ALLOWED != 0 {
        a |= GRANTABLE;
    }
    a
}

/// The rights a token handle is opened with, or `ACCESS_DENIED` for a
/// right beyond querying.
fn granted(access: u32) -> Result<u32, NtStatus> {
    let a = map(access);
    if a & !GRANTABLE != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(a)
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
    crate::process::process_of(b, process, pr::QUERY_LIMITED_INFORMATION)?;
    let access = granted(access)?;
    let entry =
        Entry { object: Object::Token, access: Access(access), inherit: attributes & OBJ_INHERIT != 0, protect: false };
    let handle = b.handles.insert_entry(entry)?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The `TOKEN_MANDATORY_LABEL` of the medium level as it lands at `buffer`:
/// the label's SID pointer is to the SID right after it.
pub fn integrity_level(buffer: u64) -> [u8; INTEGRITY_LEVEL_SIZE] {
    let mut out = [0u8; INTEGRITY_LEVEL_SIZE];
    // The SID right after the label.
    let sid_at = buffer + TokenMandatoryLabel::SIZE as u64;
    let label = SidAndAttributes { sid: sid_at, attributes: INTEGRITY_ATTRIBUTES, ..Default::default() };
    TokenMandatoryLabel { label }.write_to(&mut out);
    // S-1-16-8192: revision 1, one sub-authority, authority 16.
    let sid = Sid {
        revision: 1,
        sub_authority_count: 1,
        identifier_authority: [0, 0, 0, 0, 0, 16],
        sub_authority: [MEDIUM_RID],
    };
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

/// `NtQueryInformationToken` (D543, D794): `TokenIntegrityLevel` and
/// `TokenUser`, with `TOKEN_QUERY`. A buffer too small is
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
    if !matches!(e.object, Object::Token) {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    if e.access.0 & QUERY == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let data = match class {
        TOKEN_INTEGRITY_LEVEL => integrity_level(buffer).to_vec(),
        TOKEN_USER => {
            let sid = b.registry.sid()?;
            let bytes = crate::registry::security::sid(&sid).ok_or(NtStatus::INTERNAL_ERROR)?;
            token_user(buffer, &bytes)
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_query_rights_are_granted() {
        assert_eq!(granted(QUERY), Ok(QUERY));
        assert_eq!(granted(GENERIC_READ), Ok(TOKEN_READ));
        assert_eq!(granted(MAXIMUM_ALLOWED), Ok(GRANTABLE));
        // TOKEN_ADJUST_PRIVILEGES.
        assert_eq!(granted(0x20 | QUERY), Err(NtStatus::ACCESS_DENIED));
        assert_eq!(granted(0x4000_0000), Err(NtStatus::ACCESS_DENIED), "GENERIC_WRITE");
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
        let l = integrity_level(0x1000);
        assert_eq!(u64::from_le_bytes(l[0..8].try_into().unwrap()), 0x1010);
        assert_eq!(u32::from_le_bytes(l[8..12].try_into().unwrap()), 0x60);
        assert_eq!(&l[16..24], &[1, 1, 0, 0, 0, 0, 0, 16]);
        assert_eq!(u32::from_le_bytes(l[24..28].try_into().unwrap()), 0x2000);
    }
}
