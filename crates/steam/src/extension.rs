//! The Steam host extension (D837): what `steamclient64.dll` and the
//! `steam.exe` helper reach through `MinwineExtension` with
//! [`steam_abi::EXTENSION_ID`]. The CLI registers it under `--steam`
//! ([`provide`]); the runtime knows only its id.
//!
//! One instance per guest process, shared by its threads: its [`Engine`]
//! keeps the client objects the process holds. A call runs on the calling
//! thread's host gate stack (8 MiB, D761), so a client call that waits on
//! its IPC blocks that thread only.

use std::sync::Arc;

use guest_mem::GuestMemory;
use nt_types::NtStatus;
use runtime::extension::{Call, Extension, PathMap};
use steam_abi::{BLOCK_SIZE, BLOCK_SLOTS, EXTENSION_ID};

use crate::host::SysHost;
use crate::{CallError, Engine, Fault, Host, Memory};

/// The guest's memory, for the engine.
struct Guest<'a>(&'a dyn GuestMemory);

impl Memory for Guest<'_> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        self.0.read(addr, buf).map_err(|_| Fault)
    }

    fn write(&self, addr: u64, buf: &[u8]) -> Result<(), Fault> {
        self.0.write(addr, buf).map_err(|_| Fault)
    }
}

/// The status of a call that did not run (D787 §4, `docs/abi.md`).
pub fn status_of(e: &CallError) -> NtStatus {
    match e {
        CallError::Fault => NtStatus::ACCESS_VIOLATION,
        CallError::NotLoaded => NtStatus::DLL_NOT_FOUND,
        CallError::UnknownObject => NtStatus::INVALID_HANDLE,
        CallError::NotBridged => NtStatus::NOT_IMPLEMENTED,
    }
}

/// A block as the engine reads it: exactly [`BLOCK_SIZE`] bytes, else
/// `STATUS_INVALID_PARAMETER`.
pub fn block_of(bytes: &[u8]) -> Result<[u64; BLOCK_SLOTS], NtStatus> {
    if bytes.len() != BLOCK_SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(core::array::from_fn(|i| u64::from_le_bytes(bytes[8 * i..8 * i + 8].try_into().expect("8 bytes"))))
}

/// One call over `host`: the operation's result, or the status the guest
/// gets instead.
pub fn serve(
    engine: &Engine,
    host: &dyn Host,
    mem: &dyn Memory,
    paths: &dyn PathMap,
    log: &dyn Fn(&str),
    operation: u64,
    block: &[u8],
) -> Result<u64, NtStatus> {
    let block = block_of(block)?;
    engine.call(host, mem, paths, log, operation, &block).map_err(|e| status_of(&e))
}

/// The Steam extension of one process.
#[derive(Debug, Default)]
pub struct Steam {
    engine: Engine,
}

impl Extension for Steam {
    fn call(&self, c: &Call<'_>) -> Result<u64, NtStatus> {
        serve(&self.engine, &SysHost, &Guest(c.mem), c.paths, c.log, c.operation, c.block)
    }
}

/// The embedder's provider for this crate's extension: a new [`Steam`] for
/// [`EXTENSION_ID`], nothing for any other id.
pub fn provide(id: u32) -> Option<Arc<dyn Extension>> {
    (id == EXTENSION_ID).then(|| Arc::new(Steam::default()) as Arc<dyn Extension>)
}
