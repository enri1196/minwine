//! Keeps the tests that start child processes apart from the tests that need
//! a dropped descriptor's open file description to end at once (tests only).
//!
//! Until its `execve`, a child started by `clone3` or `std::process::Command`
//! holds a copy of every descriptor of the test process, close-on-exec ones
//! included. A test that drops one end of a socket, a pipe or a shared-memory
//! file and then checks, without waiting, for the end of the connection or
//! for its OFD locks to go can see the description still alive in another
//! test's child. Starting a child takes [`spawning`]; such a check takes
//! [`closing`] for the whole test.

use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

static FORKS: RwLock<()> = RwLock::new(());

/// Held while a child is started, until its `execve` has happened (or it
/// has ended). Children may start together.
pub(crate) fn spawning() -> RwLockReadGuard<'static, ()> {
    FORKS.read().unwrap_or_else(|e| e.into_inner())
}

/// Held by a test that drops a descriptor and needs its description gone at
/// once: no child is being started meanwhile.
pub(crate) fn closing() -> RwLockWriteGuard<'static, ()> {
    FORKS.write().unwrap_or_else(|e| e.into_inner())
}
