# D270. M9 Task 12: the remaining limitations are closed as bounded or not needed; SuspendThread's effect on the active count is observed natively

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

Task 12 closed on 2026-11-12 with its three completion items ticked (D267,
D268, D269). Its execution record listed four limitations. The user accepted
the following dispositions on 2026-11-12.

1. **A thread blocked outside the engine counts as active on its port.** The
   delay case is already handled (D267 item 7: a non-alertable delay stops
   counting). The synchronous host read is not yet observable: blocking pipe
   reads come with Task 15, so that case stays open until then. The case
   that needs no pipe is `SuspendThread`: whether a thread that was released
   with a packet, and is suspended while it is still runnable, keeps its slot.
   The docs do not settle it. The native fixture `m9_iocp_suspend`
   (`tests/guest-progs/m9_iocp_suspend.c`, case `m9_iocp_suspend`, native
   Windows only) observes it: a holder thread holds the only slot of a
   concurrency-1 port, is suspended, a second waiter asks for the next packet
   with a short timeout, and a third waiter asks after the holder is resumed
   and stopped. The checks settle only that packet 2 is delivered exactly once
   and with its key; whether the suspended holder blocks the second waiter is
   an `observe` line.
   Under minwine, `SuspendThread` on a running thread fails with
   `ERROR_INVALID_FUNCTION`: minwine suspends only a thread that has not run
   guest code yet (the plan's §1 rule, `crates/nt-layer/src/threads.rs`
   `suspend_resume`). That is a separate limitation of thread suspension, not
   a completion-port behaviour, so the fixture is native-only and no minwine
   claim is made for it.
2. **`NtSetIoCompletionEx` takes no reserve object.** Accepted as bounded.
   The ledger row is `partial` with disposition `M9-bounded`, and reserve
   objects (`NtAllocateReserveObject`) are owned by POST, after M9. Building
   them here would move post-M9 work into Task 12.
3. **The thread-pool port and its I/O thread live for the whole process.**
   Accepted as recorded. Process exit releases them, and no guest-visible
   effect has been found. Teardown is added only if a test shows one.
4. **The `iocp-packet-bridge` row is `missing`.** The row stays as it is.
   The private rows of `docs/m9-ledger.awk` are generated as `missing` by
   design, and that includes `io-reactor-bridge`, owned by Task 10, which is
   done. Changing only this row would break the convention, so its status is
   a convention question for the user, not a Task 12 change. No private call
   was added, so Task 12 adds nothing to the row.

**What is not claimed.** Any native behaviour of `SuspendThread` on the
completion-port count until the native run of `m9_iocp_suspend` passes and its
evidence is named by `windows-evidence`. Any minwine suspension of a running
thread.

Evidence: `tests/guest-progs/m9_iocp_suspend.c`,
`tests/conformance/m9_iocp_suspend/case.txt`, the Task 12 execution record in
`docs/m9-implementation-tasks.md`, the ledger rows `NtSetIoCompletionEx`
(`partial`, `M9-bounded`), `NtAllocateReserveObject` (POST) and
`iocp-packet-bridge` (`missing`); D267, D268, D269.
