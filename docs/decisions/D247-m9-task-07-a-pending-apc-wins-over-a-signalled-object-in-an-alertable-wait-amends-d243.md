# D247. M9 Task 07: a pending APC wins over a signalled object in an alertable wait (amends D243)

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

In an alertable wait, a user APC that is pending for the calling thread when
the wait starts is delivered before any object is tried. The wait returns
`STATUS_USER_APC` (`WAIT_IO_COMPLETION`) and takes nothing: an auto-reset event
stays set, a semaphore keeps its count, a mutex is not taken. A later wait,
alertable or not, takes the object as usual. This replaces D243's "the objects
are tried, then a pending alert" for user APCs, and the precedence paragraph of
D245 and the last sentence of D246's "Alertable waits" paragraph. The user
decided on 2026-11-10 to follow Windows here.

**The reason: a native Windows run.** The `m9_apc` fixture, built from
`8740fee`, ran on Windows 10 Enterprise Evaluation 26H2, build 10.0.26300.9457,
on 2026-11-10 (`docs/m9-evidence/task07-windows/`, the Task 07 record in
`docs/m9-implementation-tasks.md`). With a manual-reset event set and one APC
queued by `QueueUserAPC`, `WaitForSingleObjectEx(event, INFINITE, TRUE)` ran
the APC (the fixture's counter went from 5 to 6) instead of returning
`WAIT_OBJECT_0`: the check `outcomes object first` failed. D243 had taken the
opposite order from the kernel literature and said the native fixture must
confirm it. A native observation wins over our own contract (D244: Wine is
never evidence). Microsoft's documentation states neither order.

**The order at the start of a wait**, under the engine lock, is now: a
cancelled owner ends at once; the signal of a signal-and-wait is applied and
its wake run; for an alertable wait, pending user APCs end it (`Alerted`, which
the runtime turns into delivery and `STATUS_USER_APC`); the objects are tried;
for an alertable wait, a pending alert ends it; a timeout already past ends
it; otherwise it queues. While queued, nothing changes from D243: a signaller,
an APC's wake, an alert or a cancellation ends the wait, whichever takes the
engine lock first.

**The engine.** It keeps a per-owner mark "user APCs queued" beside its
pending-alert bit. The NT layer sets the mark when it queues an APC (in the
same engine step as the wake), and clears it when the thread takes its last
APC or exits, under the thread's state lock as D245 requires. A wait the mark
ends consumes the pending-alert bit as before; the mark itself goes only with
the queue. `Engine::alert` (the `NtAlertThread` alert) does not set it.

**Waits covered.** Every alertable wait the APC queue serves:
`NtWaitForSingleObject` (`WaitForSingleObjectEx`), `NtWaitForMultipleObjects`
wait-any and wait-all (`WaitForMultipleObjectsEx`),
`NtSignalAndWaitForSingleObject` (`SignalObjectAndWait`) and the alertable
`NtDelayExecution` (`SleepEx`). Only `WaitForSingleObjectEx` on a set
manual-reset event is observed natively. The others follow the same rule as a
choice: one kernel path serves every alertable wait, and nothing documented
makes them differ. For `SleepEx` the rule changes nothing, since it waits for
no object. That the object is not consumed is also a choice for the
auto-reset event, the semaphore and the mutex: a manual-reset event is the
only object observed, and a manual-reset event is never consumed. The
fixture's next native run checks the event with a zero-timeout wait.

**`SignalObjectAndWait` keeps its signal.** It signals first, then waits. When
a pending APC ends the wait, the signal stays done: the event stays set, the
semaphore stays released, the mutex stays released, and the call returns
`WAIT_IO_COMPLETION`. Microsoft documents that the function signals and then
waits ([SignalObjectAndWait](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-signalobjectandwait));
it does not describe the APC case. This is a choice, not an observation.

**Kept from D243 and D246.** The `NtAlertThread` alert still loses to an
object that satisfies the wait when it starts (D243's ready-object-beats-alert
rule): no native run has observed it, and it concerns alerts, not APCs. When
both an alert and user APCs are pending, the APCs end the wait before the
objects are tried, and the runtime then applies D246: the alert is taken and
the call returns `STATUS_ALERTED` with the APCs still queued and the object not
taken. This combination is a choice where Windows has not been observed. The
`NtTestAlert` return values stay as D246 records them until a native run that
prints whether the APC ran (the fixture now does).

**Rules out.** An alertable wait that takes a signalled object while a user APC
is pending for its thread; consuming an object in a wait that a pending APC
ended; undoing the signal of a signal-and-wait whose wait an APC ended.

Evidence: the Task 07 record (follow-up "APC before object") in
`docs/m9-implementation-tasks.md`.
