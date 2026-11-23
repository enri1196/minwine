# D423. Thread alerts on arena words; the lock-free pool queue and batched wake-ups left out (M9)

- **Status:** active
- **Recorded:** 2026-11-23
- **Milestone:** M9
- **Amended by:** D425
- **Superseded by:** —

Each guest thread has an alert word in the fast-sync arena (D421), so
ntdll's address waits (`RtlWaitOnAddress`, `RtlWakeAddress*`, and the SRW
locks, condition variables, critical sections and thread pool built on
them) alert a thread that is not asleep, and take an alert already pending,
without a gateway call. A lock-free queue for the thread pool was built,
measured and left out. Both are items 4 and 5 of the follow-up the user
asked for on 2026-11-23; the user chose on the same day to keep item 4 and
drop item 5.

**The alert word** (`docs/abi.md`, "M9 guest-side fast path"). 4096 words
of 64 bytes after the slots, indexed by `(thread id / 4) % 4096`: bits 0..31
the owning thread id, bit 32 `ALERTED`, bit 33 `SLEEPING`.
- The runtime claims a thread's word when it registers the thread (a CAS
  from 0), and frees it when the thread leaves the table. A thread whose
  index a live thread holds keeps its alerts in the host, as before; so does
  every thread with `MINWINE_FAST_SYNC=0`.
- ntdll's alert (`nt_types::fastsync::alert`): a CAS that sets `ALERTED` on
  a word that is the target's and not `SLEEPING`; otherwise
  `NtAlertThreadByThreadId`. Always a CAS, so the alerter's earlier writes
  reach the thread that takes the alert, as the host alert orders them.
- ntdll's wait takes a pending `ALERTED` (`take_alert`) before it calls
  `NtWaitForAlertByThreadId`.
- The runtime's wait sets `SLEEPING` with a CAS before it waits on the
  futex of the word's high half, and the runtime's alert wakes the futex only
  when `SLEEPING` was set. An alert and a sleeper cannot miss each other:
  both change the same word, and the alerter that finds `SLEEPING` calls the
  host.
- The `Nt*` exports stay plain gate calls (D421).

**Measurements** (`docs/m9-evidence/thread-alert-words/`; the same noisy VM;
medians of 25 interleaved rounds against PR #11's build, ns per operation):
`threadpool-work` 870 → 779, `srw-contention` 127 → 129,
`critical-section-contention` 274 → 293, `event-ping-pong` 828 → 793: all
within their spread. No gain is shown here. It is kept on the user's
direction: it removes the host call and the futex wake from alerts to
threads that are not asleep, and it does not regress the lock workloads,
which D323's host-only version of a sleeping state on the alert word did
(`srw-contention` 31 → 42 there). To be measured on the reference PC.

**Measured and left out: a lock-free thread-pool queue** (item 5).
Posting pushed onto an intrusive multi-producer queue (Vyukov's) with nodes
from a lock-free free list (`cmpxchg16b`) and woke one sleeping worker
through an event count; workers took nodes under a lock only they and
cancellation shared. `threadpool-work` 870 → 820 within an IQR of 470 to
780; and without the pool's lock, posts found no idle worker more often and
started one each, up to 192 threads in one run. With the workers capped at
the processor count (an experiment) it was no faster: the cost of
`threadpool-work` is putting to sleep and waking the workers that drain the
queue faster than one thread fills it, which neither item removes. A queue
without a lock is worth trying again only together with a change to how
idle workers wait or are woken, and to how the pool starts threads (the
latter a decision of its own: a cap needs a stall watchdog, or callbacks
that wait for other callbacks can deadlock).

**Measured and left out: batched wake-ups** (asked for by the user on
2026-11-23). A post that found a sleeping worker left it asleep while the
queued nodes were no more than the busy workers, one of them had finished a
callback within 20 µs, and a sentinel was armed: one idle worker sleeping
for at most 500 µs, so that a skipped wake-up could never strand a node
(`m9_pool_races`' `chain` family, callbacks that each wait for the next,
covers that). `threadpool-work` 711 → 1899 ns: one or two busy workers
drained the burst, and every node became a hand-off of the pool's lock
between them and the poster. On the lock-free queue above it was 1161
against the eager pool's 649 (15 rounds). The eager wake-up stays.

**Validation.** The alert protocol's tests (`nt_types::fastsync`), the
runtime's tests of waits and alerts on the word and a 20,000-round alert
ping-pong that mixes the guest and host paths, and 20 runs each of the
pool, timer, lock and wait conformance cases. `m9_pool_races`, a new
self-checking race program for the thread pool, passes with this change and
on the pool before it.

**Rules out:** alerts without the host for a sleeping thread (only the host
can wake its futex), and spinning on the alert word before sleeping (D323).
