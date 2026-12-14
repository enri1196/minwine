# D873. The registry watcher remembers what its locked delivery reached (amends D870)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The registry watcher's last look (`looked` in `watch_pass`, `crates/gateway/src/lib.rs`) holds the sequences the delivery under the NT-layer lock reached, not the sequences the watcher read without the lock. `NtLayer::poll_registry` returns, for each store hive, the sequence `Registry::check` delivered up to, or `None` for a hive whose sequence it could not read. `watch_pass` stores that result. A hive the delivery left behind then differs from the next unlocked look, and the next pass takes the lock again.

**The failure it closes.** Under D870, `watch_pass` stored the sequences it had read outside the lock before it ran the locked part. Under the lock, `Registry::check` skips a hive whose `Hive::sequence` fails, and that hive's `seen` stays behind. The next pass read the same sequence, found it equal to `looked`, and did not take the lock. A `RegNotifyChangeKeyValue` or `NtNotifyChangeKey` request for another process's commit to that hive then stayed undelivered until a later commit to some hive moved a sequence again. Before D870 the one-second wake retried under the lock. Now the hive that was left behind counts as `None` in `looked`. When the watcher's own read succeeds again, the next pass locks and delivers. While the hive's sequence cannot be read at all, the unlocked look gives `None` too, and no pass locks for it, as D870 rules out taking the lock when nothing moved.

**A correction to D870.** D870 says the delivery under the lock "finds every hive already fresh". That is not always so. A commit can land between the watcher's unlocked catch-up and the lock. The delivery under the lock then catches that hive up itself, as `check` always has, and waits for the cross-process lock if a checkpoint is being written at that moment. Under D870 the next pass then took the lock once more, because the sequence it read differed from the one stored before the lock. With this decision `looked` already holds the sequence the delivery reached, so the next pass locks only if a further commit landed. Correctness was not affected in either case: every commit is delivered.

**What stays.** The normal path is unchanged: one lock per pass in which a hive moved, none when nothing moved. `check` behaves as before for its callers; only its return value is new, and its other callers ignore it. The branch where `changes_since` fails is unchanged and is not decided here.

**Consequences.** `the_watcher_locks_only_when_a_hive_moved` (`crates/gateway/src/lib.rs`) now has its locked step return the sequences it reached. The new test `a_hive_the_locked_delivery_left_behind_locks_again` covers a locked step that reports a hive as left behind: the next pass locks again, although the watcher's own catch-up saw nothing new, and the pass after that does not lock.

**Rules out.** Recording a hive as looked at when the delivery under the lock did not reach it.
