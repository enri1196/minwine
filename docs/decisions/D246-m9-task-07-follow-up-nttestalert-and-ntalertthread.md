# D246. M9 Task 07 follow-up: NtTestAlert and NtAlertThread

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** D247, D248, D349, D828
- **Superseded by:** —

Recorded 2026-11-10 before implementation. ntdll exports `NtAlertThread` and
`NtTestAlert` (not their `Zw` forms, which are post-M9 rows of the ledger). A
thread's alert is a flag on its NT-layer `ThreadObject`, next to its user APC
queue (D245), and it uses the Task 06 engine alert channel (D243) as its wake:
no second alert mechanism exists. `NtAlertThread` sets the flag and ends the
thread's alertable wait, or leaves the alert pending. The thread takes it, one
shot, at its next alertable wait or `NtTestAlert`, which then return
`STATUS_ALERTED`. The `NtAlertThreadByThreadId` futex word is not touched.

**Sources.** Microsoft publishes no reference page for `NtAlertThread`,
`NtTestAlert` or `NtAlertResumeThread` (a search of learn.microsoft.com on
2026-11-10 found none). What Microsoft does document:

- [ZwWaitForSingleObject](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-zwwaitforsingleobject),
  return values: "STATUS_ALERTED: The wait was aborted to deliver an alert to
  the current thread" and "STATUS_USER_APC: The wait was aborted to deliver a
  user APC to the current thread"; remarks: "In the first of these two cases,
  the thread's wait is satisfied with a completion status of STATUS_ALERTED.
  In the second case, it is satisfied with a completion status of
  STATUS_USER_APC."
- [Waits and APCs](https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/waits-and-apcs):
  "Alerts, a seldom-used mechanism that are internal to the operating system,
  can also interrupt alertable wait states. An alert can interrupt a wait when
  *Alertable* = TRUE, regardless of the value of the *WaitMode* parameter. The
  waiting routine returns a value of STATUS_ALERTED."
- `THREAD_ALERT` (`0x0004`) is the Windows SDK's `winnt.h` access right.

The prototypes and two further statements come from the NtDoc reference (the
phnt headers, not Microsoft):
[NtAlertThread](https://ntdoc.m417z.com/ntalertthread): "Alerts and wakes the
specified thread that previously entered an alertable wait, causing it to
return `STATUS_ALERTED`", "Requires THREAD_ALERT (0x4)", and "this function is
unrelated to `NtAlertThreadByThreadId`";
[NtTestAlert](https://ntdoc.m417z.com/nttestalert): "indicates whether the
current thread has an alert pending and executes asynchronous procedure calls
(APCs) queued to the current thread" and "returns STATUS_ALERTED (0x101) when
KeTestAlertThread reports an alert, otherwise STATUS_SUCCESS". No Wine code or
behaviour was used.

**`NtAlertThread(ThreadHandle)`** is appended as `Broker` call 85 (argc 1). The
handle needs `THREAD_ALERT`; `-2` is the caller. A bad or stale handle gives
`STATUS_INVALID_HANDLE`, another object type (`-1` included) gives
`STATUS_OBJECT_TYPE_MISMATCH`, missing access `STATUS_ACCESS_DENIED`, as
`NtQueueApcThread` checks them; `-2` from a thread that has no NT thread
object gives `STATUS_THREAD_IS_TERMINATING`, as there. If the thread is in an
alertable wait, that wait returns `STATUS_ALERTED` and the alert is consumed;
otherwise the alert stays pending. A second alert before the first is taken
changes nothing (one per thread, D243). *Choice where the documentation is
silent:* an exited or exiting thread gives `STATUS_SUCCESS` and keeps no
alert, since nothing could ever take it; a thread killed before it ran is
treated the same way.

**`NtTestAlert()`** is appended as `Local` call 86 (argc 0): delivering APCs
runs guest code on the calling thread, which the runtime does (D245). In this
order:

1. The thread's alert is set: it is taken and the call returns
   `STATUS_ALERTED`. Queued APCs are not run by this call; they stay queued
   and the next alertable wait or `NtTestAlert` delivers them.
2. Otherwise, user APCs are queued: they run on this thread through the D245
   delivery path (one at a time, oldest first, including those queued
   meanwhile, nested if one waits alertably), and the call returns
   `STATUS_USER_APC`.
3. Otherwise `STATUS_SUCCESS`.

A thread that has no NT thread object has neither an alert nor APCs:
`STATUS_SUCCESS`.

*Choices where the documentation is silent.* Microsoft documents neither the
status of `NtTestAlert` after it delivered APCs nor which wins when an alert and
APCs are both pending.

- For APCs, `STATUS_USER_APC` follows the existing channel: the runtime
  already maps a delivery to `STATUS_USER_APC` (D245) and Microsoft's wait
  documentation gives that status to a delivery. The NtDoc statement above
  says `STATUS_SUCCESS` instead. This is unverified on native Windows and is
  added to the deferred native runs (D244); if Windows returns
  `STATUS_SUCCESS`, a later entry changes it. Programs that call
  `NtTestAlert` to flush APCs rarely read the status.
- For both pending, the alert wins: the NtDoc statement reports
  `STATUS_ALERTED` whenever an alert is pending, and a one-shot alert (D243)
  that is reported must be consumed by the call that reports it. Keeping the
  APCs queued, instead of running them in a call that then reports
  `STATUS_ALERTED`, leaves no APC run without a `STATUS_USER_APC` for it.

**Alertable waits.** The same rule applies when an alertable wait or an
alertable `NtDelayExecution` is ended by the engine alert: the thread's alert,
if set, is taken and the call returns `STATUS_ALERTED` with the APCs still
queued; otherwise the APCs run and the call returns `STATUS_USER_APC` as
before (D245). An object that satisfies the wait when it starts still wins
over both (D243). Before this entry no producer set an alert without an APC,
so no existing outcome changes.

**The engine bit.** The engine's per-thread alert bit is pending while the
thread's alert is set or its APC queue is non-empty, until an alertable wait
ends for it. Setting the alert, queueing, taking the alert and taking an APC
all hold the thread's state lock and update the bit in the same step (D245's
lock order). Taking the last APC no longer clears the bit while the alert is
set, and taking the alert re-arms it while APCs remain, so neither loses the
other. A thread's exit clears its alert with its APCs.

**Not in this entry.** `ZwAlertThread` and `ZwTestAlert` (post-M9 ledger
rows), `NtAlertResumeThread`, `NtQueueApcThreadEx` and special user APCs. The
ledger targets of `NtAlertThread` and `NtTestAlert` stay `wontfix`
(`M9-reopen-wontfix`) until the user confirms reopening them; only their
status changes. This entry amends D245, which listed both functions as
unexported.

**Rules out.** A second alert mechanism beside the engine channel; waking an
`NtAlertThread` wait through the alert-by-thread-id futex or the reverse; an
alert that persists past the wait or test that reported it; running an APC in
a call that returns `STATUS_ALERTED`.

Evidence is in the Task 07 execution record (follow-up) in
`docs/m9-implementation-tasks.md`.
