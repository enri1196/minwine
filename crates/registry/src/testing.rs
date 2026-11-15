//! Crash injection and knobs for the crate's own tests (D304's crash
//! points). Production code never sets them: with the defaults every hook
//! is one relaxed atomic load.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

/// Where a test process aborts, as a host crash of that process would stop it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CrashPoint {
    None = 0,
    /// Half of a record written to the journal.
    MidAppend,
    /// The whole record written, before the shared sequence is raised.
    AfterAppend,
    /// The new checkpoint written to `<hive>.hive.tmp` and fsync'd.
    CheckpointTmp,
    /// The new checkpoint renamed into place, the old journal still there.
    CheckpointRenamed,
    /// The new journal written to `<hive>.log.tmp`, not renamed.
    CheckpointLogTmp,
    /// Store creation: the classes and user hives written, not the machine's.
    CreateHalfway,
}

static POINT: AtomicU8 = AtomicU8::new(0);
static CHECKPOINT_MIN: AtomicU64 = AtomicU64::new(1 << 20);

/// Abort this process at `p` (tests that run as their own process only).
pub fn crash_at(p: CrashPoint) {
    POINT.store(p as u8, Ordering::SeqCst);
}

pub(crate) fn is(p: CrashPoint) -> bool {
    POINT.load(Ordering::Relaxed) == p as u8 && p != CrashPoint::None
}

pub(crate) fn hit(p: CrashPoint) {
    if POINT.load(Ordering::Relaxed) == p as u8 && p != CrashPoint::None {
        std::process::abort();
    }
}

/// The journal size above which a commit checkpoints (default 1 MiB).
pub fn set_checkpoint_min(bytes: u64) {
    CHECKPOINT_MIN.store(bytes, Ordering::SeqCst);
}

pub(crate) fn checkpoint_min() -> u64 {
    CHECKPOINT_MIN.load(Ordering::Relaxed)
}
