# D74. Smaller M6 defaults (decided before M6)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Answered by the user.
- `NtDelayExecution` (`Sleep`) and `NtYieldExecution` are `Local` calls (`clock_nanosleep`, `sched_yield`), not broker calls as plan M6 listed them. They touch no broker resource, and spin-wait code that calls `Sleep(0)` would otherwise pay a ring hop each time.
- Alertable waits are accepted and never alerted: there are no APCs (plan §1), so `STATUS_USER_APC` never happens.
- Named events, mutexes and semaphores live in a per-sandbox namespace in the broker. Creating an existing name opens it with `STATUS_OBJECT_NAME_EXISTS`, which single-instance checks rely on.
- A wait takes at most 64 handles, and the same handle twice in a wait-all is an error. The exact statuses come from the oracle.
