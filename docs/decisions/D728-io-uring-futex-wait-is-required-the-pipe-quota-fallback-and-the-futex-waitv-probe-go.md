# D728. io_uring's FUTEX_WAIT is required; the pipe-quota fallback and the futex_waitv probe go (amends D218, D285)

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `IORING_OP_FUTEX_WAIT` (Linux 6.7) joins the io_uring opcodes
minwine requires. A host whose ring lacks it fails the `io_uring` check of
the host profile like any other required opcode, and the reactor no longer
asks whether the ring has it. The asynchronous pipe writer's other arm, a
recheck timer of 1 ms doubling to 16 ms, is removed: an asynchronous write
waiting for quota always waits with an io_uring `FUTEX_WAIT` on the shared
word plus D285's 50 ms recheck. The optional `futex_waitv` presence probe
and its `doctor` line are removed. Rows 17 and 23 of
`docs/m9-kernel-evaluation.md`; the user made both calls on 2026-12-06
(D727).

**Why.** Every supported host runs Linux 7.3 or newer (D216), so the
fallback arm never runs on a supported host and is untested code. Task 44's
completion items rule out legacy-host fallbacks. Nothing uses `futex_waitv`
(row 17), so its probe reports a facility minwine does not need.

**Amends.** D218: `futex_waitv` is no longer an optional feature flag, and
the required opcodes include `FUTEX_WAIT`. D285 (the asynchronous end's
wait): "when the kernel has the opcode … else a recheck timer" becomes the
`FUTEX_WAIT` wait alone.

**Rules out:** a backoff-timer path for kernels older than 6.7, and a host
profile that passes without `IORING_OP_FUTEX_WAIT`.
