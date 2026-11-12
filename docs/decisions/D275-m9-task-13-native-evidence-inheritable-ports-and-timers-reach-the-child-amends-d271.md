# D275. M9 Task 13: native evidence: inheritable completion ports and waitable timers reach the child (amends D271)

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** D276
- **Superseded by:** —

**Observed.** Native run `43295623096` of `m9_inherit_native` (built from
`5fca252`, Windows Server 2025 Datacenter 10.0.26100.33674; evidence
`docs/m9-evidence/task13-r1-windows/`) passes every documented check (same
handle values; one file position; shared mapping pages; event, semaphore and
mutex effects across the processes; a mutex abandoned by the child's exit),
and answers the cells D271 left open:

- An inheritable completion port handle (made inheritable with
  `DuplicateHandle`) is inherited: in the child its value carries
  `HANDLE_FLAG_INHERIT` and `GetQueuedCompletionStatus` with a zero timeout
  fails with `WAIT_TIMEOUT` (258), as on a valid, empty port.
  `CreateProcessW` succeeds with it.
- An inheritable waitable timer is inherited: `HANDLE_FLAG_INHERIT`,
  `CancelWaitableTimer` succeeds, a zero wait times out.
- The value of a handle that was not inheritable is invalid in the child
  (`ERROR_INVALID_HANDLE`).

**Decision.** D271's per-type rule for ports and timers ("creation error
`STATUS_NOT_SUPPORTED`") is now a known divergence from Windows, not a
reading of it: Windows creates the child and the handle works there. Until
the user decides, minwine keeps the explicit error rather than giving the
child a handle that would not refer to the same object (D271's rule against
dropping or faking an inheritable object stands). **Confirm (user)**, one of:

1. keep the refusal (a program that leaves a port or timer inheritable cannot
   start children under minwine);
2. make ports and timers family objects: a packet queue and active-thread
   accounting in the arena for ports, and a family timer due time driven by
   the member that set it, with a recovery rule when that member dies;
3. transfer the handle so that the child holds a valid object of the right type
   that the parent's operations do not reach, as a documented divergence.

**Unverified:** whether a packet posted to the port in one process can be
removed in the other (the fixture does not post across processes), and the
child-side behaviour of a timer the parent set before the child started.
Windows' "I/O Completion Ports" page says a port "is associated with the
process that created it and is not sharable between processes"; the
observation shows the handle is nonetheless inherited and valid.
