//! Host extensions (D837): `MinwineExtension` (syscall 172) and what the
//! embedder sets up for a process.
//!
//! The embedder (the CLI) gives the runtime a [`Provider`]: extension ids
//! to implementations. A process's [`HostSetup`] names the ids it enables
//! and the loader's export redirects (D790) and added exports (D1610); a
//! child process inherits the
//! setup through its bootstrap (D271) and gets its own instances from its
//! embedder's provider. The runtime knows nothing of what an extension
//! does: it copies the call's block in, runs the extension on the calling
//! thread outside every runtime lock, and writes the result slot. An id
//! nothing is registered under is `STATUS_NOT_IMPLEMENTED`, as an unknown
//! syscall is (invariant 5).

use std::sync::Arc;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::NtStatus;

use crate::modules::{AddedExport, ExportRedirect};

mod paths;

pub use paths::PathMap;
pub(crate) use paths::VfsPaths;

/// One call of an extension.
pub struct Call<'a> {
    /// The operation, as the extension defines it.
    pub operation: u64,
    /// The argument block, copied in (at most
    /// [`nt_types::extension::MAX_BLOCK`] bytes).
    pub block: &'a [u8],
    /// The process's memory, for what the block points at.
    pub mem: &'a dyn GuestMemory,
    /// The process's file names, for a path the block carries (D1043).
    pub paths: &'a dyn PathMap,
    /// The runtime's diagnostic log (`MinwineLog`'s, D66).
    pub log: &'a dyn Fn(&str),
}

impl std::fmt::Debug for Call<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call").field("operation", &self.operation).field("block", &self.block.len()).finish()
    }
}

/// A host extension: what one id serves. It runs on the calling guest
/// thread's host gate stack (D761), so a call that blocks blocks that
/// thread only.
pub trait Extension: Send + Sync {
    /// The call's result (written to the guest's result slot), or the
    /// status the guest gets instead (the slot unwritten).
    fn call(&self, call: &Call<'_>) -> Result<u64, NtStatus>;
}

/// The embedder's extensions by id: a new instance for this process, or
/// `None` for an id it does not know.
pub type Provider<'a> = &'a dyn Fn(u32) -> Option<Arc<dyn Extension>>;

/// What the embedder set up for a process, inherited by its children: the
/// extensions it enables, the loader's export redirects and added exports, and
/// whether the log follows the programs it starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostSetup {
    /// Extension ids, each given to the embedder's [`Provider`].
    pub extensions: Vec<u32>,
    /// Export redirects (D790, D837).
    pub redirects: Vec<ExportRedirect>,
    /// Added exports (D1610).
    pub added_exports: Vec<AddedExport>,
    /// The log gets a line for each program that ends, with its exit code,
    /// and for each that does not start (D1614).
    pub report_programs: bool,
}

/// The most extension ids a setup holds.
pub const MAX_EXTENSIONS: usize = 64;
/// The most export redirects a setup holds.
pub const MAX_REDIRECTS: usize = 64;
/// The most added exports a setup holds.
pub const MAX_ADDED_EXPORTS: usize = 64;

/// A process's extensions by id.
#[derive(Clone, Default)]
pub struct Table {
    entries: Vec<(u32, Arc<dyn Extension>)>,
}

impl std::fmt::Debug for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Table").field("ids", &self.ids()).finish()
    }
}

impl Table {
    /// Register `extension` under `id`, replacing what was there.
    pub fn insert(&mut self, id: u32, extension: Arc<dyn Extension>) {
        match self.entries.iter_mut().find(|(i, _)| *i == id) {
            Some(e) => e.1 = extension,
            None => self.entries.push((id, extension)),
        }
    }

    /// The extension registered under `id`.
    pub fn get(&self, id: u32) -> Option<&Arc<dyn Extension>> {
        self.entries.iter().find(|(i, _)| *i == id).map(|(_, e)| e)
    }

    /// The ids registered, in registration order.
    pub fn ids(&self) -> Vec<u32> {
        self.entries.iter().map(|(i, _)| *i).collect()
    }

    /// The table of `ids` from `provider`; an id it does not know is
    /// logged and left out (its calls are then `STATUS_NOT_IMPLEMENTED`).
    pub fn from_ids(ids: &[u32], provider: Provider<'_>, log: &dyn Fn(&str)) -> Table {
        let mut t = Table::default();
        for &id in ids {
            match provider(id) {
                Some(e) => t.insert(id, e),
                None => log(&format!("host extension {id} is not provided by this embedder; its calls fail (D837)")),
            }
        }
        t
    }
}

/// One `MinwineExtension` call: the result slot written and
/// `STATUS_SUCCESS`, or the status of why it did not run (the slot
/// unwritten).
pub(crate) fn call(
    table: Option<&Table>,
    log: &dyn Fn(&str),
    mem: &dyn GuestMemory,
    paths: &dyn PathMap,
    (extension, operation, block): (u32, u64, &[u8]),
    result: GuestPtr<u64>,
) -> NtStatus {
    let Some(e) = table.and_then(|t| t.get(extension)) else { return NtStatus::NOT_IMPLEMENTED };
    match e.call(&Call { operation, block, mem, paths, log }) {
        Ok(v) => match mem.write_u64(result.addr(), v) {
            Ok(()) => NtStatus::SUCCESS,
            Err(_) => NtStatus::ACCESS_VIOLATION,
        },
        Err(s) => s,
    }
}

#[cfg(test)]
mod tests;
