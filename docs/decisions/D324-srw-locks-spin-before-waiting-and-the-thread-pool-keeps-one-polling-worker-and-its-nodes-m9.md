# D324. SRW locks spin before waiting, and the thread pool keeps one polling worker and its nodes (M9)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D424, D1278
- **Superseded by:** —

**Context.** After D323, `threadpool-work` (one work object submitted
50,000 times, the callback counts) still took 886 to 893 ns per callback.
A profile (`perf record -e cycles:u`, ntdll's addresses mapped to its
symbols) put about 45% in sleeping and waking: ntdll's
`RtlWaitOnAddress` and `wake`, and the host's alert calls. Two causes:
workers drained the queue faster than one producer filled it, so a worker
slept after almost every callback and the next submission had to wake it;
and the pool's lock, an SRW lock taken by the producer and every worker
once per callback, never spins: a thread that finds it held announces a
wait at once, and the release then wakes every waiter through the host.
Numbers are `cargo xtask bench --engines minwine` medians, ns per
operation, on the development machine.

**SRW locks spin before announcing a wait.** `RtlAcquireSRWLockExclusive`
and `RtlAcquireSRWLockShared` on a held lock, on a multiprocessor
(`PEB.NumberOfProcessors` above 1), poll the lock word up to 256 times
(reading only, so the holder keeps its line) before they set the waiting
bit, once per acquisition: a lock freed meanwhile is taken without a
sleep, and its holder's release wakes nobody. 256 is the critical
sections' default spin (D108). Windows' SRW locks spin too; the count is a
timing choice, bounded to a few microseconds, and absent on one
processor. The lock word's states, the try functions, conversions and
fairness (readers wait behind a waiting writer) are unchanged.

**The pool.**
- *One polling worker.* A worker that finds its pool's queue empty polls
  the queue's head for up to 256 rounds without the lock before it sleeps
  on the pool's condition variable, but only if no other worker of the pool
  is polling (`LINGERING`, under the pool lock); the others sleep at once.
  Work posted meanwhile is taken without a wake. A submission wakes a
  sleeping worker only when none polls, and a polling worker counts as
  idle, so no new worker starts for work it will take. The first attempt,
  every idle worker polling and then taking the lock again, was slower
  (`threadpool-work` 872 → 1440): the pollers crowded the producer.
- *Nodes are kept.* A spent callback node goes to its pool's free list
  (at most 256, under the pool lock; the rest are freed) and a submission
  takes one from it, so a callback allocates nothing from the process heap.
  The pool frees the list with itself.
- *No wake for busy workers.* A submission signals the condition variable
  only when a worker sleeps on it: busy workers come back to the queue by
  themselves.
Callbacks, their order of start, cancellation of queued callbacks
(`TpWaitFor*` with cancel), pending counts, references, the pool's thread
limits and closing are unchanged.

**Results** (interleaved with 8130610's build): `threadpool-work` 886 to
893 → 517 to 520; `srw-contention` 30.9 to 31.0 → 28 to 29; the SRW spin
alone is worth about 115 of the pool's 370 (pool changes without it: 634).
Polling for 1024 rounds instead of 256 gave the same (515).

**A layout effect, recorded.** `critical-section-contention` read 34 to
36.6 against 31.2 to 31.7 with these changes, although critical sections
use neither the pool nor SRW locks: any change to ntdll moves where its
critical-section code lands (`enter_held` at a different offset in its
64-byte line), and this benchmark moves with it. With every guest function
aligned to 64 bytes (`-C llvm-args=-align-all-functions=6`, tried and not
kept) the two builds measured alike (33.1 and 36.2 against 35.1 and 33.1).
Comparisons of that workload across ntdll changes need interleaved runs
and a tolerance of about ±10%.

**Rules out:** every idle pool worker polling; polling while counted as a
waiter (D323 measured both for alert waits).
