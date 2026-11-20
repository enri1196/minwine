# D345. M9 Task 08 follow-up: NtQueryTimer, NtSetTimerEx, the timer2 family and the timer resolution

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** D391
- **Superseded by:** —

**Decision.** ntdll exports `NtQueryTimer`, `NtSetTimerEx`,
`NtCreateTimer2`, `NtSetTimer2`, `NtCancelTimer2`, `NtSetTimerResolution`
and, as a companion, `NtQueryTimerResolution`, each with its `Zw` alias, as
NT calls 139 to 145 (`docs/abi.md`). They are the Task 08 rows the ledger
still had `missing`; the user asked on 2026-11-17 for them to be
implemented. The timer2 prototypes are not on learn.microsoft.com; the
public phnt declarations gave the argument order, and native timer probe
runs established every argument, status and effect used here, so the rows
are implemented rather than left missing. Targets stay `later` until Task
47 (D224).

**Evidence.** `m9_timer_probe`, workflow `m9-inherit-windows`, Windows
Server 2025 24H2 build 10.0.26100.33674: runs r1 44077468717 (no hashes),
r2 44079918869, r3 44080807126 and r4 44082599385, the complete one
(`docs/m9-evidence/task08-timer-probe-r{1..4}-windows`). r1 to r3 stopped
at faults the probe itself caused (a timer queue deleted twice, handles that
are not queues); their lines before the fault agree with r4's.

**Rules.**
- *NtQueryTimer* takes `TimerBasicInformation` (0) only
  (`STATUS_INVALID_INFO_CLASS`), of exactly 16 bytes
  (`STATUS_INFO_LENGTH_MISMATCH`, also for a NULL buffer of length 0), a
  ULONG-aligned buffer (`STATUS_DATATYPE_MISALIGNMENT`), a writable buffer
  and return length (`STATUS_ACCESS_VIOLATION`), `TIMER_QUERY_STATE`
  (`STATUS_ACCESS_DENIED`) and a timer (`STATUS_OBJECT_TYPE_MISMATCH`, also
  for pseudo handles and an `IRTimer`). It writes `RemainingTime` and
  `TimerState` and leaves the 7 padding bytes alone; the return length is
  16. An armed timer's remaining time is its due time less now; an unarmed
  one (never set, fired once, cancelled) reports a large negative value:
  Windows' is minus its interrupt time, minwine's minus the monotonic clock.
- *NtSetTimerEx* takes `TimerSetCoalescableTimer` (0) only, of exactly 48
  bytes, ULONG-aligned and readable, and sets the timer as `NtSetTimer`
  does (APC routine and context, period, `PreviousState`). A negative
  period is `STATUS_INVALID_PARAMETER_3`. The tolerable delay is taken and
  not used (minwine does not coalesce). A `WakeContext` must be a version 0
  `COUNTED_REASON_CONTEXT` with a simple or detailed string, else
  `STATUS_INVALID_PARAMETER`; with one the set succeeds with
  `STATUS_TIMER_RESUME_IGNORED`, as `NtSetTimer`'s `ResumeTimer` does (D253).
- *NtSetTimer* refuses a negative period with `STATUS_INVALID_PARAMETER_6`
  (run r1 settimer-negative-period); Task 08's decoder answered
  `STATUS_INVALID_PARAMETER`. Corrected.
- *NtCreateTimer2(TimerHandle, Reserved1, ObjectAttributes, Attributes,
  DesiredAccess)* makes an unnamed `IRTimer` (a name is
  `STATUS_INVALID_PARAMETER_3`, a non-NULL `Reserved1`
  `STATUS_INVALID_PARAMETER_2`). `Attributes`: bit 31 makes a notification
  (manual-reset) timer, else it is a synchronization timer; bits 2 and 3
  (high resolution, no wake) are taken; bit 1 is `STATUS_INVALID_PARAMETER`,
  any other bit `STATUS_INVALID_PARAMETER_4`. Its object type is `IRTimer`.
- *NtSetTimer2(TimerHandle, DueTime, Period, Parameters)*: the due time as
  `NtSetTimer`'s and required (`STATUS_INVALID_PARAMETER_2`); the period in
  100 ns units, optional, and none when not positive; `T2_SET_PARAMETERS`
  optional and version 0, else `STATUS_INVALID_PARAMETER_3` (Windows blames
  the third argument). minwine's scheduler counts periods in milliseconds,
  so a period rounds up to whole milliseconds. *NtCancelTimer2* cancels.
  Both need an `IRTimer` (a timer or an event is
  `STATUS_OBJECT_TYPE_MISMATCH`) and `TIMER_MODIFY_STATE`. `NtSetTimer`
  takes an `IRTimer` too; `NtQueryTimer` does not.
- *CreateWaitableTimerExW* with `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` and
  no name makes an `IRTimer`, as Windows does (run r1
  t2-high-resolution-type); with a name it stays a timer (not observed).
- *NtQueryTimerResolution* reports 156,250 and 5,000 (100 ns) as the
  coarsest and finest resolutions and the process's current one; every
  output is required. *NtSetTimerResolution* keeps one request per process
  (several sets, then one release: run r1 res-release-*), releasing with no
  request is `STATUS_TIMER_RESOLUTION_NOT_SET`, the value released is not
  compared, and the output is probed before anything changes (a bad output
  leaves no request). The current resolution reported is the request
  clamped to 5,000..156,250, or 156,250 with none.

**Differences kept.** The resolution changes no timer: minwine's timers
already have the host's resolution (Task 33 makes no claim of changing the
kernel's tick); Windows' current value also reflects other processes'
requests, minwine's only this process's. The timer2 period is whole
milliseconds; the no-wake tolerance and the coalescing tolerance are not
used. The rows stay `partial`.
