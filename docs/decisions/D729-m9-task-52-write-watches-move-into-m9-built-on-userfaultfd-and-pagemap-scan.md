# D729. M9 Task 52: write watches move into M9, built on userfaultfd and PAGEMAP_SCAN

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** D730
- **Superseded by:** —

**Decision.** Write watches move from post-M9 (`later`) into M9 as a new
Task 52 of `docs/m9-implementation-tasks.md`: `MEM_WRITE_WATCH` on
`NtAllocateVirtualMemory`, `NtGetWriteWatch`, `NtResetWriteWatch`, their `Zw`
aliases, and kernel32/kernelbase's `GetWriteWatch` and `ResetWriteWatch` with
their API-set forwards. The user made this call on 2026-12-06, after row 29 of
`docs/m9-kernel-evaluation.md` (deferred by D727) was explained to them, and
authorised native Windows runs for the task.

The intended host mechanism is a userfaultfd registered in write-protect mode
with `UFFD_FEATURE_WP_ASYNC`, read and reset with the `PAGEMAP_SCAN` ioctl
(`PAGE_IS_WRITTEN`, `PM_SCAN_WP_MATCHING` for a read-and-reset in one call),
both in Linux 6.7 and so on every supported host (D216). The kernel resolves
the write faults itself; minwine handles no signal for them.
Source: https://docs.kernel.org/admin-guide/mm/pagemap.html and
https://docs.kernel.org/admin-guide/mm/userfaultfd.html.

**Not yet established, so not yet decided.** The mechanism is confirmed or
replaced by Task 52's first slice, before any implementation:
- *Host.* Whether a userfaultfd that an unprivileged process may open
  (`UFFD_USER_MODE_ONLY`, since `vm.unprivileged_userfaultfd` defaults to 0)
  records in async mode a write the kernel makes (`read()` into a watched
  page); whether the backing minwine gives guest private memory supports
  write-protect; the cost of a scan and a reset.
- *Windows.* What a native run shows for: a write by the kernel (`ReadFile`
  into a watched buffer), the page granularity, `WRITE_WATCH_FLAG_RESET`,
  `MEM_WRITE_WATCH` with and without `MEM_COMMIT` and on non-private memory,
  the error answers, decommit and protection changes, and the count and order
  of addresses returned. What Microsoft's documentation states is cited as
  such; what is only inferred from it is labelled inferred.
If a host answer rules the mechanism out, a new D entry chooses another
(write-protection with fault handling) with the measured reason.

**Scope.** The ledger rows of `GetWriteWatch`, `ResetWriteWatch`,
`NtGetWriteWatch`, `NtResetWriteWatch` and `ZwGetWriteWatch`,
`ZwResetWriteWatch` (and their API-set forwards) move from `later` to M9,
owned by Task 52, with exact first-match rules in `api/scope.txt`. Task 47
reconciles them like any other M9 row; Task 50's audit includes Task 52.

**Rules out:** a success stub that returns no written pages; claiming a
Windows behaviour no native run or Microsoft document shows; and treating
the feature as containment (it is a program-visible API, D89 is not touched).
