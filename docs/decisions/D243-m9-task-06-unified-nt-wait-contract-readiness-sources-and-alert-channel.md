# D243. M9 Task 06: the unified NT wait contract, readiness sources and the alert channel

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** D247
- **Superseded by:** —

The userspace `Engine` in `crates/nt-layer/src/sync.rs` stays the only
production wait backend (D69, D219, D239), and every NT wait is one engine
wait over a list of engine objects: the NT objects the handles resolve to, in
argument order, followed by any runtime readiness sources the owning task
appends. The engine gains three things and changes one: readiness sources, a
one-shot alert channel per owner, an atomic signal-and-wait, and cancellation
that dequeues waiters at once. Nothing else in the object model changes.

**The wait contract.**

- *Result.* Wait-any returns the lowest index whose object can be taken when
  the wait starts; a queued waiter is satisfied by the first object change that
  makes one of its objects takeable for it (the others are not takeable then,
  so this is still the lowest index). Wait-all takes every object in one step
  under the engine lock, only when every one is takeable, and returns index 0.
  An abandoned mutex taken by the wait gives `STATUS_ABANDONED_WAIT_0 + i`.
  These are Microsoft's documented
  [WaitForMultipleObjects](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitformultipleobjects)
  rules and are unchanged from M6.
- *Order at the start of a wait*, under the engine lock: a cancelled owner
  ends at once (`Cancelled`, the thread parks, D72); then the signal of a
  signal-and-wait is applied and its wake run; then the objects are tried;
  then, for an alertable wait, a pending alert ends it (`Alerted`); then a
  timeout already past ends it (`STATUS_TIMEOUT`); otherwise it queues. An
  object that satisfies the wait therefore wins over a pending alert, and a
  zero timeout still reports a pending alert. This is the NT kernel's order as
  the kernel literature describes it; it has not been captured on native
  Windows from this project, and Task 07's native fixture must confirm it.
- *While queued*, three things end a wait, each under the engine lock, each by
  dequeuing the waiter and publishing its outcome in the waiter's word (D110):
  a signaller that satisfies it, an alert (if alertable), and a cancellation.
  Whichever takes the lock first wins; the others find the waiter gone. So an
  alert or a cancellation never sees a half-acquired wait-all (wait-all takes
  nothing until it takes everything), and a signaller never hands an object
  to a cancelled or alerted waiter. A timeout is noticed by the waiter itself,
  which dequeues itself under the lock.
- *Fairness.* Established only as the engine's order: on each object change,
  the wait-all waiters queued on that object are tried first, then its
  wait-any waiters in FIFO order (ntsync's order). Windows does not promise
  FIFO: its
  [mutex documentation](https://learn.microsoft.com/en-us/windows/win32/sync/mutex-objects)
  says kernel-mode APCs can change the order. No program may rely on more
  than the documented guarantees, and no test asserts more than the engine's
  order.

**Readiness sources (`ReadySource`).** A runtime notification (a thread's
message queue, a completion port's packets, a process or thread exit, a timer)
is an engine object of its own kind with a generation, a notification sequence
`seq`, a `consumed` mark and a `closed` flag. It is signaled while
`seq != consumed` or once closed. The producer calls `notify()` (returns the
new `seq`); the consumer calls `observe()`, drains what that sequence covers
and calls `consume(seq)`, so a notification that races with the drain keeps
the source ready: no lost wake. A wait never consumes a source, and
`Engine::observe` reports the lowest takeable index of any list without taking
anything, so observing readiness cannot use up a semaphore count or an
auto-reset event. `close()` makes a source ready for good when its producer
goes. Generations are unique per engine and never reused, so a recreated
source is told from a retired one (D234). A source is not an NT object: no
handle resolves to one, and `WaitFor*` keeps Windows' object-type checks
(plan §4 "Waits and asynchronous I/O"). `WaitOp::add_ready` appends a source
after the NT objects and returns its index, within the 64-object limit; the
owning tasks (07, 08, 12, 14, 23) decide which sources a given API appends and
which Windows status an index maps to.

**The alert channel** is separate from cancellation and from object state.
`Engine::alert(owner)` ends that owner's queued alertable waits with
`Alerted`; if there is none, the alert stays pending (one per owner) for the
owner's next alertable wait, and `take_alert(owner)` consumes it. A
non-alertable wait never sees it. `WaitOp::run` maps `Alerted` to
`STATUS_ALERTED`. Task 07 decodes the guest's `Alertable` argument (still
dropped by `nt-abi`, D74), queues APCs, alerts the thread and turns an alerted
wait into APC delivery and `STATUS_USER_APC`. `NtAlertThreadByThreadId` and
`NtWaitForAlertByThreadId` stay on the runtime's per-thread futex word: they
are the WaitOnAddress, SRW lock and critical-section fast path, not this
channel.

**Signal-and-wait.** `NtSignalAndWaitForSingleObject` checks both handles and
the access under the NT-layer lock as before, but no longer signals there.
The engine applies the signal (set the event, release the semaphore once,
release the mutex as the waiting thread) and queues the wait in one step under
its lock. Before, the signal and the wait were two engine operations: a thread
woken by the signal could pulse an event before the signaller was queued on
it, and the pulse was lost. The signal's own errors (`STATUS_MUTANT_NOT_OWNED`,
`STATUS_SEMAPHORE_LIMIT_EXCEEDED`) are returned before any wait, as before.

**Cancellation** now dequeues every queued wait of a cancelled owner under the
lock. Before, a cancelled waiter stayed queued until it next ran; a thread still
served after `NtTerminateProcess(NULL)` could release a mutex into that queue
and hand it to a thread that then parked, after `end_others` had already
abandoned that thread's mutexes. The mutex was then owned for good by a thread
that no longer exists.

**Kept.** The engine lock and its separation from the NT-layer lock (no wait
holds the NT-layer lock); the poll-before-sleep hand-over (D110); the existing
semantics of events, `PulseEvent`, semaphore overflow, recursive mutexes,
abandonment, timeouts, duplicate checks and the 64-object limit; the
`SyncBackend` trait with the engine as its one implementation; the futex fast
paths. No `futex_waitv` and no per-fd or per-word polling stands in for NT
acquisition (D69); a `futex_waitv` notification path is Task 44's, only on a
demonstrated need.

**Rules out.** Waking a waiter without dequeuing it under the engine lock;
readiness that consumes an object to observe it; exposing a `ReadySource` as a
guest-waitable handle without its owning task giving it a Windows type; and
an alert that persists past the wait it ended.

Evidence (tests, seeds, benchmark numbers and commands) is in the Task 06
execution record in `docs/m9-implementation-tasks.md`.
