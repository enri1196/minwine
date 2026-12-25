//! Private namespaces (D1169): a directory known by its boundary descriptor
//! (`rtl::boundary`) in place of a name (Learn, "Object namespaces").
//!
//! - Two descriptors are one boundary when their name, SIDs and label are
//!   the same, in the same order (inferred for the order).
//! - The caller must be in the boundary: its token holds each of the SIDs,
//!   and its integrity is the label's or higher.

use guest_mem::GuestPtr;
use nt_abi::NtReply;
use nt_types::sync::directory;
use nt_types::{Handle, NtStatus};
use rtl::boundary::{self, INTEGRITY_LABEL, NAME, SID};

use super::names::{base_of, catalog_name, find_shared, new_directory};
use super::{BaseObject, check_attributes, reply};
use crate::waits::Named;
use crate::{CallCtx, NtLayer};

/// The full names of private namespaces start with this; see
/// `names::UNNAMED`.
const PREFIX: &str = r"\*private-";

/// The full name of the namespace with this boundary: its entries' FNV-1a
/// hash in 128 bits, which no two boundaries of one prefix are expected to
/// share.
fn path_of(entries: &[(u32, &[u8])]) -> String {
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
    let mut hash = 0x6C62_272E_07BB_0142_62B8_2175_6295_C58Du128;
    let mut eat = |bytes: &[u8]| {
        for &x in bytes {
            hash = (hash ^ u128::from(x)).wrapping_mul(PRIME);
        }
    };
    for (ty, data) in entries {
        eat(&ty.to_le_bytes());
        eat(&(data.len() as u32).to_le_bytes());
        eat(data);
    }
    format!("{PREFIX}{hash:032x}")
}

/// `NtCreatePrivateNamespace` and `NtOpenPrivateNamespace`: one that exists
/// is `STATUS_OBJECT_NAME_COLLISION` to create (Learn: `ERROR_ALREADY_EXISTS`),
/// one that does not `STATUS_OBJECT_NAME_NOT_FOUND` to open (inferred). A
/// descriptor without exactly one name first is `STATUS_INVALID_PARAMETER`.
pub(super) fn open(
    b: &mut NtLayer,
    ctx: &CallCtx,
    create: bool,
    handle_out: GuestPtr<Handle>,
    access: u32,
    attributes: u32,
    descriptor: &[u8],
) -> Result<NtReply, NtStatus> {
    check_attributes(attributes)?;
    let entries: Vec<_> = boundary::entries(descriptor).collect();
    let word = |at: usize| u32::from_le_bytes(descriptor[at..at + 4].try_into().expect("a header"));
    let named = matches!(entries.as_slice(), [(NAME, _), rest @ ..] if rest.iter().all(|(t, _)| *t != NAME));
    if word(0) != boundary::VERSION || word(4) as usize != entries.len() || !named {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let caller = crate::tokens::of_caller(b, ctx)?;
    for (ty, data) in &entries[1..] {
        let inside = match *ty {
            SID => caller.holds(data),
            INTEGRITY_LABEL => {
                let level = rtl::sid::label_level(data).ok_or(NtStatus::INVALID_PARAMETER)?;
                caller.integrity() >= level
            }
            _ => return Err(NtStatus::INVALID_PARAMETER),
        };
        if !inside {
            return Err(NtStatus::ACCESS_DENIED);
        }
    }
    let path = path_of(&entries);
    let there = match b.names.find(&path, false) {
        Some(Named::Base(o)) => Some(o),
        _ => find_shared(b, &path)?,
    };
    let o = match (there, create) {
        (Some(_), true) => return Err(NtStatus::OBJECT_NAME_COLLISION),
        (None, false) => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        (Some(o), false) => o,
        (None, true) => new_directory(b, path)?,
    };
    reply(b, NtStatus::SUCCESS, o, directory::MAPPING.map(access), attributes, handle_out)
}

/// `NtDeletePrivateNamespace`: nobody opens the namespace by its boundary any
/// more; the handles there are stay. The handle needs `DELETE` (inferred).
pub(super) fn delete(b: &mut NtLayer, namespace: Handle) -> Result<NtReply, NtStatus> {
    let path = base_of(b, namespace, nt_types::file::access::DELETE, |o| match o {
        BaseObject::Directory(d) => Some(d.path.clone()),
        _ => None,
    })?;
    if !path.starts_with(PREFIX) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    b.names.forget(&path);
    if let Some(fam) = b.engine.family() {
        fam.remove_name(&fam.lock(), &catalog_name(&path));
    }
    Ok(NtReply::Status(NtStatus::SUCCESS))
}
