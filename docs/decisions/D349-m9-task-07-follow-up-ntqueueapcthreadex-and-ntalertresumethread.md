# D349. M9 Task 07 follow-up: NtQueueApcThreadEx and NtAlertResumeThread (amends D245, D246)

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** D1301
- **Superseded by:** —

**Decision.** The user's request of 2026-11-17 to implement every ledger row
a done task left `missing` is the confirmation D224 requires to reopen
`NtQueueApcThreadEx` and `NtAlertResumeThread` (Task 07,
`M9-reopen-wontfix`). `api/scope.txt` moves them and their `Zw` aliases to
M9 with one exact-name line placed before the `wontfix` APC rule, and
`docs/m9-scope-rules.tsv` gives the two aliases to Task 07 (rule
`apc-followup`), so the ledger owns all four. ntdll exports them as NT calls
146 (`NtQueueApcThreadEx`, `Local`, 6) and 147 (`NtAlertResumeThread`,
`Broker`, 2), with `ZwQueueApcThreadEx` and `ZwAlertResumeThread`.
`NtQueueApcThreadEx2` (newer builds) is not added.

**Evidence.** `m9_apc_ex_probe`, workflow `m9-inherit-windows`, Windows
Server 2025 24H2 build 10.0.26100.33674: r1 44077468717 (complete output;
the process did not end, so no hashes) and r2 44079918869 (the fixture's
expectations), `docs/m9-evidence/task07-apc-ex-probe-r{1,2}-windows`. Both
functions are undocumented; every status below is a native one.

**NtQueueApcThreadEx(ThreadHandle, UserApcReserveHandle, ApcRoutine,
Arg1, Arg2, Arg3).**
- The thread is checked first as `NtQueueApcThread` checks it
  (`STATUS_INVALID_HANDLE`, `STATUS_OBJECT_TYPE_MISMATCH` for an event or
  the process pseudo handle, `STATUS_ACCESS_DENIED` without
  `THREAD_SET_CONTEXT`, `STATUS_UNSUCCESSFUL` for an exited thread).
- A NULL reserve handle queues exactly as `NtQueueApcThread` (D245),
  including D250's image rule (Windows accepts a NULL routine or one
  outside every image; minwine keeps refusing them, D250).
- `QUEUE_USER_APC_FLAGS_SPECIAL_USER_APC` (1) is a special user APC:
  Windows runs it at once on the calling thread (before the call returns)
  and interrupts a running target. minwine cannot interrupt a running
  thread, so it refuses every special APC with `STATUS_NOT_SUPPORTED`,
  visibly, rather than deliver some of them at another point.
- Any other value must be a reserve object (`NtAllocateReserveObject`,
  which minwine does not have): a value that names nothing is
  `STATUS_INVALID_HANDLE`, an object of another type or a pseudo handle
  `STATUS_OBJECT_TYPE_MISMATCH` (Windows: 2, 3 and garbage invalid; an
  event, 4, -1 and -2 a type mismatch).

**NtAlertResumeThread(ThreadHandle, PreviousSuspendCount).**
- It needs `THREAD_SUSPEND_RESUME` (`THREAD_ALERT` alone is
  `STATUS_ACCESS_DENIED`). A bad count pointer is an access violation and
  leaves the thread suspended. A bad handle, an event and the process
  pseudo handle fail as `NtResumeThread` does; an exited thread succeeds
  with a count of 0.
- It resumes as `NtResumeThread` (the count before; 1 for a thread created
  suspended, 2 for one suspended twice, which stays suspended; 0 for a
  running thread or the caller).
- Its alert is not `NtAlertThread`'s: an alertable wait or delay of the
  thread ends with `STATUS_ALERTED` (a pending APC first: `STATUS_USER_APC`,
  then the alert at the next wait), but `NtTestAlert` neither reports nor
  takes it (run r2 self-test-1, self-both, self-apc-and-alert). minwine keeps
  it as a second flag beside D246's, with the same engine alert as wake.
- A thread that has not begun running loses the alert: Windows' thread
  start takes it (runs r1/r2: a created-suspended thread's first alertable
  delay or wait runs its whole timeout). The same is true of
  `NtAlertThread` on such a thread (run r1 alert-then-resume), which D246
  kept pending; minwine now drops it too.

**Amends** D245 (a second reserve-handle form of `NtQueueApcThread`) and
D246 (`NtAlertThread` on a thread that has not started; a second alert that
`NtTestAlert` does not see). Their bodies are unchanged.

**Rules out.** Special user APCs and reserve objects; `NtQueueApcThreadEx2`.
