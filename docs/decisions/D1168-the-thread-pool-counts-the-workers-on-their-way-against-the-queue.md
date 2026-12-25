# D1168. The thread pool counts the workers on their way against the queue

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A pool wakes or starts a worker for a callback unless a worker is on its way to the queue that no earlier callback waits for. It keeps that as one number under its lock: the workers started, woken or polling the queue, less the callbacks queued (`Pool::spare`). This replaces D324's rule for when a worker is woken or started; its one polling worker, its kept nodes and D424's sleep stay.

**Why.** The pool asked only whether any worker was idle. A worker woken for one callback still counted as idle for the next, so of two callbacks posted at once the second could be left in the queue with every worker taken. If the first waited for the second, both waited for good, and Windows' pool has no such case: it starts more workers when callbacks block (Learn, "Thread Pools"). Eight blocked work items posted at once got 2 or 3 workers.

**What changes.**

- A post takes one from the number. At 0 or more there is nothing to do. Below 0, a sleeping worker is woken and stops counting as asleep at once, or a new one is started up to the pool's maximum.
- Each worker on its way takes one callback before it sleeps, and comes off the number when it has the lock. A busy worker that comes back may take the callback first; the other then finds the queue empty, polls or sleeps.
- No lock is added, and a post wakes nobody when a worker is already on its way.
- The words a post and a worker touch are side by side in the pool's block, ahead of the stack sizes. With the number behind them, `threadpool-work` was 5% slower than before, not faster.

**Numbers.** Medians in ns per callback, 25 (first row) or 20 samples, the release DLLs before and after run in turn with one `minwine` binary, on the development machine. The first row is the `threadpool-work` program of `cargo xtask bench`; the others post a burst and wait for it, again and again.

| posted at once | before | after |
|---|---|---|
| 50,000 (`threadpool-work`), three rounds | 505, 505, 508 | 479, 478, 477 |
| 1 | 974 | 917 |
| 2 | 794 | 788 |
| 8 | 655 | 590 |
| 64 | 511 | 489 |

The pools end with as many threads as before, but for bursts of 8 (9 instead of 7).

**Checked by** `m11_b_p04_pool_checks`: 400 rounds of two to six callbacks that each wait for all the others, posted while the workers sleep, poll, are being woken or are busy, and eight blocked work items at once.

**Ruled out.** A wake for every post, which D324 removed for its cost, and a timer that looks for callbacks left behind, which would hide the miscount.
