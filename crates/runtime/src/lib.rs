//! The guest-process runtime (plan §2).
//!
//! Milestones (plan §5):
//! - M2: VA manager (64 KiB granularity, reserve vs commit, per-page
//!   protections, `MAP_FIXED_NOREPLACE` only, never W+X), KUSER_SHARED_DATA
//!   and gate page mapping, guest and host stacks, entry.
//! - M3: dispatcher behind the gate: `Local` calls handled here, `Broker`
//!   calls sent through `NtGateway`, unknown numbers return
//!   `STATUS_NOT_IMPLEMENTED`; `catch_unwind` around every call.
//! - M6: thread creation mechanics, `NtWaitForAlertByThreadId` /
//!   `NtAlertThreadByThreadId` on futex.
//!
//! All raw operations go through `sys`; this crate stays `forbid(unsafe)`.
