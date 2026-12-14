# D870. The registry watcher catches up outside the NT-layer lock (amends D306)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D873
- **Superseded by:** —

When the registry watcher thread (D306) wakes, it catches the store's three hives up before it takes the NT-layer lock. It then takes the lock only if a hive's sequence moved since the last look that took it. Under the lock it delivers and publishes as before, and finds every hive already fresh. A wake that changed nothing, such as the one-second timeout of an idle wait, no longer takes the lock. The user approved this on 2026-12-14.

**Mechanism.** `watch_pass` in `crates/gateway/src/lib.rs` calls `Hive::sequence` on each hive with no NT-layer lock held. It compares the three results with those of the last look that took the lock, and if they differ it runs the locked part: `poll_registry` and `publish_registry`, unchanged. The watcher reads the store's change counter before its first look, and every first look takes the lock. A commit made before the watcher thread started is therefore delivered at once, and a commit made after the counter was read wakes the wait. A commit publishes its sequence before it raises the counter (D304), so a wake always finds the new sequence.

**Context.** Before this, the watcher held the NT-layer lock while it caught up. Catching up takes a hive's shared lock across processes. While another process writes a checkpoint (D304: new checkpoint, rename, directory fsync, under the exclusive lock), the catch-up waits for it and then reloads the hive. All broker calls of the process waited with it. Measured with two stores on one btrfs prefix (a throwaway test, not kept):

- an ordinary foreign commit: about 2.3 µs held (median 2.2 to 2.6 µs, p99 6 to 10 µs);
- the commit after the other process's checkpoint: about 3 ms held (3.1 and 3.2 ms in two runs), once per checkpoint, about every MiB of journal;
- after this change, 4,000 foreign commits: the catch-up outside the lock has a median of 1.55 µs. The check under the lock, with the hives fresh, has a median of 70 ns and a maximum of 150 ns.

The idle wake once a second took the lock for a cheap check. It only ran after a notification had been armed, so it cost little, but D306 rules out polling on a timer, and it no longer touches the lock.

**Consequences.**

- The watcher holds a hive's in-process slot mutex while it catches up. A registry call of this process that needs the same hive waits for it, as it would have waited for the cross-process lock anyway.
- A registry call of this process that finds a hive stale still catches up under the NT-layer lock, and can still wait for another process's checkpoint there. This decision covers only the watcher.
- A new test, `the_watcher_locks_only_when_a_hive_moved` (`crates/gateway/src/lib.rs`), covers the first look, a look with nothing moved, a foreign commit caught up before the lock, and a gone NT layer. `m9_registry` (its cross-process notification included) passes 5 of 5 runs.

**Rules out.** Catching the hives up in the watcher under the NT-layer lock, and taking the lock on a watcher wake when no hive moved. Moving the catch-up of ordinary registry calls out of the lock is not decided here.
