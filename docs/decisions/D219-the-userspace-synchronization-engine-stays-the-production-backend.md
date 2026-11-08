# D219. The userspace synchronization engine stays the production backend

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** —
- **Amended by:** D239
- **Superseded by:** —

Recorded 2026-11-07. Reaffirms D69 for M9 on the user's direction: the
user confirmed the earlier ntsync evaluation found the userspace engine faster,
and the M9 plan does not reopen that comparison.

- `crates/nt-layer/src/sync.rs` `Engine` remains production. Its atomic
  wait-any/wait-all semantics, fast paths and existing tests are kept (Task 06).
- `/dev/ntsync` is an optional differential-test reference. Production works
  without it, and an absent device is reported accurately.
- Cross-process sharing for inherited objects extends this engine with shared
  state (Task 13). It does not switch backends or proxy NT waits through
  another process.

Rules out: replacing the engine with ntsync, and per-process engine copies
standing in for shared objects.
