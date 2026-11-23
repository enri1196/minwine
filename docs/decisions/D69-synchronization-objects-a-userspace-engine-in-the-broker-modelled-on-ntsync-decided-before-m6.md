# D69. Synchronization objects: a userspace engine in the broker, modelled on ntsync (decided before M6)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D239, D421
- **Superseded by:** —

Answered by the user, after weighing ntsync. Windows needs events (manual and auto reset, `PulseEvent`), semaphores, mutexes (owner, recursion, abandonment), waitable threads and processes, and `NtWaitForMultipleObjects` with wait-any and an **atomic** wait-all over up to 64 objects, with relative or absolute timeouts.

**Why not ntsync or `futex_waitv`.** Wine's pain had two causes. Waits went through a single-threaded wineserver for every process. esync and fsync moved object state out of the server to avoid that, and with no lock spanning several objects, wait-all could not be atomic: `futex_waitv` can sleep on N words but cannot acquire N things at once. ntsync (Linux 6.14) fixes both by putting all objects under one kernel lock. minwine has neither problem: every object already lives in the broker for one guest process, served by one worker per guest thread, so one lock gives atomic wait-all by construction. And every object operation is a broker call anyway (the security boundary), so the ring hop (about 2.2 µs, D68) dominates whatever waits inside the broker. The options were:
- **ntsync in the broker:** exact semantics, no speed gain. It needs Linux 6.14 with `/dev/ntsync`, which excludes hosts in the 5.11 minimum and probably CI's runners, and a fallback would still be needed.
- **ntsync in the guest (Wine's model):** fast, but it needs fd passing (the ring cannot carry fds), makes handles host fds behind the runtime (plan §8 invariant 4), adds a young driver's ioctls to M9's guest allowlist (seccomp cannot tell fd types apart; the D62 reasoning about io_uring), and splits object state between the guest's kernel objects and the broker.
- **Shared state with `futex_waitv`:** no atomic wait-all, and the broker would trust guest-written state.

So D62's open question is closed: no shared object state and no `futex_waitv`.

**Decision.**
- The broker gets a sync engine whose object model copies ntsync's uapi one for one: semaphore create/release/read; mutex create/unlock/kill/read with an owner id; event set/reset/pulse/read; wait-any and wait-all over at most 64 objects, with a timeout and an alert. Thread and process objects live in the same engine, signaled at exit.
- **Its own lock.** The engine state is behind its own mutex, not the broker's. Handles hold `Arc`s of objects, resolved under the broker lock, which is released before a worker blocks: a wait never holds the broker lock.
- **Waiters** are FIFO entries, each with its own condvar, re-evaluated on every state change. A wait-all waiter acquires all its objects in one step under the lock, only when all are signaled.
- **Mutex owner** is the synthetic thread id the slot carries (D65). When a thread exits, its mutexes are killed: the next waiter gets `STATUS_ABANDONED_WAIT_0 + i`.
- **Cancellation** is a token per worker, the counterpart of ntsync's alert, set at process exit and when the child dies.
- **Timeouts:** relative ones run on the monotonic clock; absolute ones are system time, waited for on `CLOCK_REALTIME`.
- The engine sits behind a small backend trait, so ntsync can be added later if a real program ever measures as sync-bound.

**ntsync as the test oracle.** A differential test runs random operation sequences (creates, sets, releases, pulses, mutex kills, waits with timeouts, several threads) against the engine and against `/dev/ntsync`, and requires identical results. It runs where the device is usable (the development machine) and skips cleanly elsewhere. The oracle goldens and the documented Windows behaviour remain the references for statuses (D49).
