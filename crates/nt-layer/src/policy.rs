//! Legacy policy hook, retained during the mechanical rename (D90).
//!
//! `check` runs before the handler, on the normalized request: file opens
//! arrive with their canonical [`NtPath`] and requested access, never as
//! raw guest strings. Handlers re-enforce the same constraint when they
//! touch the host (the virtual FS refuses writes under read-only roots on
//! its own).

use nt_abi::NtRequest;
use nt_types::NtStatus;

use crate::CallCtx;
use crate::vfs::NtPath;

/// What policy sees.
#[derive(Clone, Copy, Debug)]
pub enum Request<'a> {
    /// A decoded call that names no path.
    Call(&'a NtRequest),
    /// A file open, after normalization: the canonical path, the access it
    /// asks for (generic rights mapped) and the create disposition. Path
    /// queries (`NtQueryAttributesFile`) and `NtDeleteFile` arrive as opens
    /// with the access they need.
    Open { path: &'a NtPath, access: u32, disposition: u32 },
    /// A rename (`FileRenameInformation`), both paths normalized.
    Rename { from: &'a NtPath, to: &'a NtPath },
}

pub trait Policy: Send + std::fmt::Debug {
    fn check(&self, ctx: &CallCtx, req: &Request<'_>) -> Result<(), NtStatus>;
}

/// Allows every request. The production policy during the M8a migration.
#[derive(Debug, Default)]
pub struct AllowAll;

impl Policy for AllowAll {
    fn check(&self, _ctx: &CallCtx, _req: &Request<'_>) -> Result<(), NtStatus> {
        Ok(())
    }
}
