//! The policy hook (plan §4.4).
//!
//! `check` runs on the decoded request before the handler. From M3 it will
//! receive the normalized request (canonical NT path, resolved handle object
//! and granted access), never raw guest strings, and handlers re-enforce the
//! same constraint when they touch the host.

use nt_abi::NtRequest;
use nt_types::NtStatus;

use crate::CallCtx;

pub trait Policy: Send + std::fmt::Debug {
    fn check(&self, ctx: &CallCtx, req: &NtRequest) -> Result<(), NtStatus>;
}

/// Allows every request. The starting point; tightened in M3 (virtual FS)
/// and M9 (hardening).
#[derive(Debug, Default)]
pub struct AllowAll;

impl Policy for AllowAll {
    fn check(&self, _ctx: &CallCtx, _req: &NtRequest) -> Result<(), NtStatus> {
        Ok(())
    }
}
