# D346. M9 Task 08 follow-up: the timer queues and the ANSI waitable timers

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** D1400
- **Superseded by:** —

**Decision.** ntdll implements the timer queues (`RtlCreateTimerQueue`,
`RtlCreateTimer`, `RtlUpdateTimer`, `RtlDeleteTimer`, `RtlDeleteTimerQueue`,
`RtlDeleteTimerQueueEx`) over its thread pool's timers (D254: no new timer
thread, the pool's one timer thread serves them); kernelbase implements
`CreateTimerQueue`, `CreateTimerQueueTimer`, `ChangeTimerQueueTimer`,
`DeleteTimerQueueTimer`, `DeleteTimerQueue` and `DeleteTimerQueueEx` over
them, and kernel32 forwards to kernelbase, as on Windows (run r1: kernelbase
exports all six). `CreateWaitableTimerA`, `CreateWaitableTimerExA` and
`OpenWaitableTimerA` are kernel32's own code, the first code in our
kernel32: Windows' kernelbase does not export them (run r1), and kernel32
may import kernelbase (`xtask` `GUEST_DLLS`). The user asked on 2026-11-17
for these Task 08 rows to be implemented. Evidence: `m9_timer_probe` runs
r1 to r4 (D345's list), r4 complete.

**Rules from the runs.**
- *ANSI timers* convert the name through the ANSI code page, as
  kernelbase's `*A` named-object functions (D314), and then behave as the W
  forms: `ERROR_ALREADY_EXISTS` for an existing name, `ERROR_PATH_NOT_FOUND`
  for a backslash, `ERROR_INVALID_HANDLE` for another object type's name,
  `ERROR_INVALID_PARAMETER` for bad flags and for `OpenWaitableTimerA` with
  a NULL name.
- *A queue* is a heap block, not a kernel handle. A timer's callback is
  `WAITORTIMERCALLBACK(Parameter, TRUE)` on a pool thread; with
  `WT_EXECUTEINTIMERTHREAD` or `WT_EXECUTEINPERSISTENTTHREAD` the queue's
  timers share one persistent thread. Every flag value is accepted;
  `WT_EXECUTEONLYONCE` does not stop a period. A due time of 0 fires at
  once. A one-shot timer that fired is spent: changing it succeeds and
  does nothing. `ChangeTimerQueueTimer` and `DeleteTimerQueueTimer` use the
  timer's queue whatever queue they are given (not NULL); NULL is the
  default queue, which kernelbase makes on first use.
- *Deleting a timer* with `INVALID_HANDLE_VALUE` waits for its running
  callback; with NULL or an event, while a callback runs, it returns
  `STATUS_PENDING` (FALSE with `ERROR_IO_PENDING` in kernel32) and the event
  is signalled when the callback ends; otherwise it succeeds at once (the
  event signalled). A pending timer that is deleted never fires, and no
  callback starts after a delete returned. A callback that deletes its own
  timer with NULL gets `STATUS_PENDING`.
- *Deleting a queue* deletes its timers the same way; `DeleteTimerQueue` and
  `RtlDeleteTimerQueue` are the NULL-event form (they do not wait).
- *Bad arguments:* `RtlDeleteTimer`, `RtlUpdateTimer` and
  `RtlDeleteTimerQueue(Ex)` with a NULL queue return
  `STATUS_INVALID_PARAMETER_1`, with a NULL timer
  `STATUS_INVALID_PARAMETER_2`; kernel32 answers a NULL timer with
  `ERROR_INVALID_PARAMETER` and `DeleteTimerQueue(Ex)` of NULL with
  `ERROR_INVALID_HANDLE`. A queue that is not one (NULL to
  `RtlCreateTimer`, an event, a garbage value) is dereferenced and faults,
  as on Windows.

**Differences kept.** A callback deleting its own timer with
`INVALID_HANDLE_VALUE` gets `STATUS_PENDING` instead of waiting for itself.
`WT_TRANSFER_IMPERSONATION` transfers nothing (no impersonation exists).
Windows' private queue layout is not reproduced; a program must treat both
handles as opaque.
