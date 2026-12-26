//! Session objects and process activity references (D1301).
//!
//! - Every program runs in the one session there is, whose object is
//!   `\KernelObjects\Session1` (inferred from what lists a Windows machine's
//!   names). A user who is not elevated may look at it, not change it
//!   (inferred), so `NtNotifyChangeSession`, which the session manager calls,
//!   ends at its access check.
//! - An activity reference keeps a process from being suspended because
//!   nothing of it is seen. minwine never does that, so a reference holds
//!   nothing.

use std::sync::Arc;

use guest_mem::GuestPtr;
use nt_abi::{NtReply, ObjectAttributes};
use nt_types::file::access::MAXIMUM_ALLOWED;
use nt_types::sync::{SESSION_ID, activity_reference, process as pr, session};
use nt_types::{Handle, NtStatus};

use super::{BaseObject, check_attributes, names, reply};
use crate::NtLayer;

/// The full name of the session.
pub(super) const NAME: &str = r"\KernelObjects\Session1";
const _: () = assert!(SESSION_ID == 1, "NAME names session 1");

/// `PROCESS_ACTIVITY_TYPE` (phnt): `ProcessActivityTypeAudio` is the only one.
const AUDIO: u32 = 0;

/// `NtOpenSession`.
pub(super) fn open(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    check_attributes(object.attributes)?;
    let name = crate::vfs::utf16_name(object.name.as_deref().unwrap_or(&[]))?;
    if object.root != Handle::NULL || !name.eq_ignore_ascii_case(NAME) {
        // Another directory's object, or none.
        return Err(match names::object_name(b, object, names::Use::Open) {
            Ok(None) => NtStatus::OBJECT_PATH_SYNTAX_BAD,
            Ok(Some(n)) if b.names.find(&n, true).is_some() => NtStatus::OBJECT_TYPE_MISMATCH,
            Err(NtStatus::OBJECT_PATH_NOT_FOUND) if in_directory(&name) => NtStatus::OBJECT_NAME_NOT_FOUND,
            Ok(Some(_)) => NtStatus::OBJECT_NAME_NOT_FOUND,
            Err(s) => s,
        });
    }
    let want = session::MAPPING.map(access & !MAXIMUM_ALLOWED);
    let allowed = session::MAPPING.read;
    if want & !allowed != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let granted = if access & MAXIMUM_ALLOWED != 0 { want | allowed } else { want };
    reply(b, NtStatus::SUCCESS, Arc::new(BaseObject::Session), granted, object.attributes, handle_out)
}

/// Is `name` one of the directory the session is in?
fn in_directory(name: &str) -> bool {
    let leaf = name.rsplit('\\').next().unwrap_or_default();
    name.len() - leaf.len() == NAME.len() - "Session1".len()
        && name.is_char_boundary(name.len() - leaf.len())
        && name[..name.len() - leaf.len()].eq_ignore_ascii_case(r"\KernelObjects\")
}

/// `NtNotifyChangeSession`, whose payload is at most 0x100 bytes (phnt).
pub(super) fn notify(b: &NtLayer, h: Handle, payload: u32) -> Result<NtReply, NtStatus> {
    if payload > session::MAX_PAYLOAD {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    names::base_of(b, h, session::MODIFY, |o| matches!(o, BaseObject::Session).then_some(()))?;
    // No handle has the right.
    Err(NtStatus::ACCESS_DENIED)
}

/// `NtAcquireProcessActivityReference`. That the process handle needs
/// `PROCESS_SET_LIMITED_INFORMATION` is inferred, and so are the rights of the
/// new one.
pub(super) fn activity(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    process: Handle,
    kind: u32,
) -> Result<NtReply, NtStatus> {
    if kind != AUDIO {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    crate::process::process_of(b, process, pr::SET_LIMITED_INFORMATION)?;
    reply(b, NtStatus::SUCCESS, Arc::new(BaseObject::Activity), activity_reference::ALL_ACCESS, 0, handle_out)
}
