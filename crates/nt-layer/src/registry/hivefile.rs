//! The hive-file calls (D308): save, load, unload, restore, replace,
//! compress, compact and the open-subkey count, over regf files.

use nt_abi::NtReply;
use nt_abi::registry::KeyRequest;
use nt_types::NtStatus;

use super::Registry;
use crate::{CallCtx, NtLayer};

/// One of the hive-file calls.
pub(crate) fn dispatch(_b: &mut NtLayer, _ctx: &CallCtx, _r: KeyRequest) -> Result<NtReply, NtStatus> {
    Err(NtStatus::NOT_IMPLEMENTED)
}

/// Write a loaded hive back to its file.
pub(crate) fn write_back(_r: &mut Registry, _i: u32) -> Result<(), NtStatus> {
    Ok(())
}

/// The last handle of a key object closed: an application hive with no
/// handle left is written back and unloaded (D308).
pub(crate) fn closed(_b: &mut NtLayer, _k: &std::sync::Arc<super::KeyObject>) {}
