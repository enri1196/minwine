//! The policy hook (plan §4.4).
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
    /// asks for (generic rights mapped) and the create disposition.
    Open { path: &'a NtPath, access: u32, disposition: u32 },
}

pub trait Policy: Send + std::fmt::Debug {
    fn check(&self, ctx: &CallCtx, req: &Request<'_>) -> Result<(), NtStatus>;
}

/// Allows every request. The starting point; tightened in M9 (hardening).
#[derive(Debug, Default)]
pub struct AllowAll;

impl Policy for AllowAll {
    fn check(&self, _ctx: &CallCtx, _req: &Request<'_>) -> Result<(), NtStatus> {
        Ok(())
    }
}
