# D869. The reactor is woken after the NT-layer lock is released (amends D257)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

When the gateway dispatches an `NtReadFile` or `NtWriteFile` that `prepare_data` hands to the executor, the job is queued under the NT-layer lock without the eventfd write, and the gateway writes the eventfd once it has released the lock. Everywhere else, the executor is still woken at submission, as D257 describes. Also, a read or write that the fast path (D312) gives back to the ordinary path no longer takes the NT-layer lock first. The user approved recording this on 2026-12-14.

**Mechanism.** `pending::Executor` gains `submit_unwoken` (queue without waking) and `wake`. By default `submit_unwoken` is `submit` and `wake` does nothing, so other executors and the test fakes are unchanged. `pending::submit_job`, inside `pending::with_deferred_wake`, calls `submit_unwoken` and keeps the executor in a thread-local. `pending::wake_deferred` takes it back and calls `wake`. `InProcessGateway::run` wraps only ReadFile and WriteFile dispatch in the deferral and calls `wake_deferred` after the guard is dropped. A refused submission owes no wake. In `crates/runtime/src/io.rs`, `push` is split into `push_unwoken` plus the signal, and the command queue's bound and refusal are the same. The other submission sites (`prepare_listen`, and `release_to_executor` behind D392's cached read, flush and waited requests) are not changed.

**Context.** On iocp-pipes, the single NT-layer lock (D69's design) is busy about 70 to 75% of each run. A frame-pointer profile shows 36% of guest samples and 31% of reactor samples contended on it. A ReadFile dispatch held the lock for about 774 ns, of which 229 ns was the eventfd `write`, a system call. The reactor needs the lock to publish the completion that this very wake leads to, so the wake under the lock lengthened the convoy. In the same profile, every fallback read and write took the lock for about 30 ns and waited about 238 ns for it, only to give up. These are 130,000 acquisitions per run.

**Measurements** (`docs/perf-evidence/deferred-reactor-wake-2026-12-14/`, raw output and a readme). `cargo xtask bench --engines minwine --samples 25`, base and change alternated, 3 runs each:

- iocp-pipes: 2,045 to 2,060 ns/op before, 1,800 to 1,827 after (0.888).
- file-read-write 0.956, iocp-read 0.990, nt-query 1.003, pipe-ping-pong 0.997, pipe-stream 0.992, file-read-4k-overlapped 1.014. Only iocp-pipes is claimed; the rest is within D324's layout band.
- file-open-close showed 1.028. Fifteen direct interleaved rounds put the change (1,355 ns/op) between base (1,346) and base plus an unused function (1,365), so the difference is layout, not a cost of the change.
- `probe_nt_lock_scaling` close mode, 12 rounds: within the base to layout-control spread at 1 to 16 threads.

**Rejected shapes**, with their numbers in the same folder:

- Deferral state in `NtLayer` fields, written on every call: close about 9% slower at 4 to 16 threads.
- A thread-local deferral around every request: 5 to 11% slower close at 1 to 8 threads.
- A deferral gated to ReadFile/WriteFile that returned the executor as an `Option<Arc>` tuple: 15% slower close at 1 thread. A layout control moved it about 2%, so the cost was the code shape in `run`.
- Batching the reactor's completion publications: 60,000 reactor passes carried 81,304 completion events (38,795 passes with one, 21,106 with two, 99 with three). The second event is usually the wake itself, so there is about one data completion per pass and nothing to batch.

**Consequences.**

- A job may sit in the reactor's queue unwoken for the rest of the dispatch and the lock release. The wake happens on the same thread before `run` returns or loops, and a host panic in between ends the process (plan §8, invariant 6), so no job is left without a wake.
- An executor that wants deferred wakes implements `submit_unwoken` and `wake`. A new submission site that runs under a deferral must go through `pending::submit_job`.
- A new test, `a_deferred_wake_reaches_the_executor_after_the_dispatch` (`crates/nt-layer/src/tests/m9_async.rs`), covers the deferral, the single wake and a refused submission.

**Rules out.** Writing the reactor's eventfd under the NT-layer lock on the ReadFile/WriteFile path, and keeping deferral state in `NtLayer`. Splitting the NT-layer lock by domain, a separate handle-table lock, and the other shortenings that were measured (one lease for the reactor's three publication copies, dropping the retired request outside the lock) are not decided here.
