# D323. The wait and wake paths: polling waits, a lock-free shutdown check and reused wait outcomes (M9)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** The user ranked the common benchmark workloads by what matters
for games and asked for the waits first: `wait-multiple`, `event-ping-pong`,
`threadpool-work` and `virtual-alloc-free`. Profiles of the release build
(`perf record -e cycles:u`, frame-pointer build for call stacks) showed
where each spent its time. This entry records what changed, why the
semantics stay Windows', and what was measured and left out. All numbers
are `cargo xtask bench --engines minwine` medians in ns per operation on
the development machine.

**Polling waits (commit 9adcbde).** A wait with a zero timeout runs whole
under the NT-layer lock on the objects borrowed from the handle table
(`waits::poll`): no clones of its objects and no blocking operation. It is
the engine's own step with a deadline already past, so its answer is the
one the ordinary path gives, in the same order: queued user APCs of an
alertable wait, then the objects, then a pending alert, then the timeout
(D243, D247). The two outcomes that change state are final and reported as
they are: objects taken, or an alert consumed (`STATUS_ALERTED`). A
cancelled owner and every refusal take the ordinary path. Waits that may
block do not try first: an attempt before every blocking wait cost
`event-ping-pong` 5%. The same commit gave the engine's tables an integer
hasher (`idhash.rs`), kept wait ids and object references on the stack,
and mapped `MEM_RESERVE | MEM_COMMIT` with one `mmap` (the state is that of
a reserve and a whole commit). `wait-multiple` 496 → 257, `event-ping-pong`
853 → 725, `virtual-alloc-free` 2782 → 2520.

**The shutdown check of a woken waiter.** After a blocking operation the
gateway checked under the NT-layer lock that the thread is still served
(D72), so that a thread whose call finished after the process's exit never
resumes guest code or copies a late reply out. Every woken waiter took that
lock once more, against the other threads' calls. Now `NtLayer` keeps
`serves`'s two inputs (the recorded exit status and the thread of
`NtTerminateProcess(NULL)`) also in one word, `Serving`, written under the
lock with the fields and read sequentially consistent. A reply that is a
bare status, which copies nothing to the guest, is checked on that word;
any other reply keeps the lock. The order is the lock's: a check that reads
the word before the exit's write would also have taken the lock before it,
and that thread is parked by the exit's signal (D75) either way; a check
after the write refuses as before.

**Reused wait outcomes.** A blocking engine wait allocated its outcome (a
word, a condvar and a packet list) under the engine lock and freed it
after. Each thread now keeps one between waits: taken and reset before the
lock when nothing else holds it any more (the signaller that published into
it last may still), otherwise a new one is made, also before the lock.

Both together: `event-ping-pong` 734 → 626 to 633 (the outcome alone gave
685); `critical-section-contention`, `srw-contention`, `threadpool-work`,
`wait-multiple` and `iocp-read` unchanged within their spread.

**Measured and left out.**
- *A sleeping state on the alert word*, so that `NtAlertThreadByThreadId`
  wakes the futex only for a thread asleep on it: `srw-contention` 31 → 42.
  With the alerter no longer paying the wake, the lock's releaser takes it
  again before the woken thread runs, and that wake-up is wasted.
- *Polling for 2 µs before sleeping in `NtWaitForAlertByThreadId`*, as D110
  does for engine waits: `threadpool-work` 872 → 793, but `srw-contention`
  31 → 41: a polling lock waiter takes its wake-up at once and contends
  with the releaser.
- *Alerting after ntdll's address-wait bucket lock* (`RtlWakeAddress*`):
  `srw-contention` 31 → 29 but `critical-section-contention` 31.8 → 35.6, in
  interleaved runs.
- *Idle thread-pool workers polling their queue before sleeping*:
  `threadpool-work` 872 → 1440; the pollers contend with the producer for
  the queue's line and the pool lock.
`threadpool-work` therefore keeps its cost: a pool lock, a heap allocation
and a condition-variable wake per work item in ntdll's pool. Changing that
is a design of its own.

**The guest-side fast path, deferred.** Keeping event and semaphore state
in words guest ntdll changes atomically would remove the host call for a
signal nobody waits for and for a wait on a signalled object
(`wait-multiple` about 257 → 40 to 60). It does not help `event-ping-pong`
or `threadpool-work`, whose cost is waking a sleeping thread, and a
lock-free wait-any must still return Windows' lowest signalled index. On
2026-11-16 the user agreed that a new entry may amend D69 for it (only
process-local events and semaphores; the engine keeps queued waiters,
wait-all, alertable waits and family objects; guest-written garbage breaks
only its own process, since the ring gateway is gone and guest and host
share one address space) and chose this wake-path work first. D69 is
unchanged until that entry exists.

**Rules out:** spinning in `NtWaitForAlertByThreadId` and skipping its
futex wake without a measurement that covers the lock workloads; a
shutdown check without the lock for a reply that writes guest memory.
