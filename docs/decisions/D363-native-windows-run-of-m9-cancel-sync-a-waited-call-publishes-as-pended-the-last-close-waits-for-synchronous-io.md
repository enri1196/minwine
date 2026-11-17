# D363. Native Windows run of m9_cancel_sync: a waited call publishes as pended, and the last close waits for synchronous I/O

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

The user approved the push of `feat/full_io_uring` and one native run on
2026-11-17 ("Push and run it"). Run `44173623684` of `m9-inherit-windows`
(`programs=m9_cancel_sync`) built the fixture from `816efd2` and ran it on
Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674. The result was
`m9 cancel sync: pass`, exit 0, every family ok. Evidence:
`docs/m9-evidence/task10-cancel-sync-r1-windows/`.

**What Windows did that D361 and D362 had not.** Three `observe` lines
differed from minwine:

| line | Windows | minwine before |
|---|---|---|
| `nt-other-request-iosb-status` / `-information` | `0xC0000225` (`STATUS_NOT_FOUND`) / 0 | untouched |
| `nt-read-iosb-status` / `-information` | `0xC0000120` (`STATUS_CANCELLED`) / 0 | untouched |
| `close-returns-while-read-waits` | 0 | 1 |

Every other line was the same, and so was minwine's choice for these points:

- an aborted read moves no byte;
- the cancel's own `IO_STATUS_BLOCK` is `(STATUS_SUCCESS, 0)` on success;
- `CancelIoEx` from another thread reaches a synchronous read, which fails
  with `ERROR_OPERATION_ABORTED`;
- a close does not cancel a waiting synchronous read. The read gets the
  data written after the close.

**The rules now.**

1. *`NtCancelSynchronousIoFile` writes its `IO_STATUS_BLOCK` whatever it
   returns*, once the thread handle is valid: `(STATUS_SUCCESS, 0)` or
   `(STATUS_NOT_FOUND, 0)`. A bad handle, a missing right or a bad
   `IO_STATUS_BLOCK` writes nothing, as before. Amends D362 item 4.
2. *A waited call that waited publishes with the pended rules* (D255). This
   covers a call handed to the reactor and one whose cancel came while its
   caller held it (`Requests::hand_off` marks it pended). A failure then
   writes the `IO_STATUS_BLOCK`, and the event and the APC follow it, as for
   an I/O request the I/O manager saw pend. A call that completes at its
   first try is immediate, as before. A failure found after the caller's
   1 ms wait goes to the reactor, which finds it again and publishes it as
   pended. Amends D255 (the immediate rule applies only to a call that
   never waited) and D361 (*Wait*).
3. *The last close of a synchronous file object waits for the call in
   progress on it.* This is the I/O manager's file object lock: a
   synchronous file object's calls hold it, and the last close takes it.
   minwine's lock is the object's I/O mutex (D95). `NtClose` of the last
   handle, when another thread holds that mutex, returns once the mutex is
   free, waited for outside the NT-layer lock. The handle is gone at once,
   and the close's other effects (D255, D284, D297) happen first. A waited
   pipe read is not cancelled (D361), so the close returns when data or a
   cancel ends the read. A waited listen is cancelled by the close and ends
   with `STATUS_PIPE_BROKEN`, then the close returns. A notify request holds
   no I/O mutex and ends with `STATUS_NOTIFY_CLEANUP`. A close that is not
   the last, or of an asynchronous file object, never waits. A regular-file
   transfer or a pipe write in progress now delays the last close too.
   Amends D361 (*The last close*).

**Still unobserved natively.** A close during a synchronous
`ConnectNamedPipe` or `ReadDirectoryChangesW`, which keep D284's and D297's
endings under rule 3. The `IO_STATUS_BLOCK` and the event of a waited call
that fails for another reason than a cancel.

**Rules out.** Leaving the `IO_STATUS_BLOCK` of a cancelled synchronous
read untouched; returning from the last close while a synchronous call holds
the file object; waiting for its I/O mutex under the NT-layer lock.

**Amends.** D255 (rules 2 and 3), D361 (rules 2 and 3), D362 (rule 1, and
its "Observed natively: not yet").

Evidence: `docs/m9-evidence/task10-cancel-sync-r1-windows/` (run
`44173623684`); `crates/runtime/src/io/tests.rs`
(`cancel_synchronous_io_ends_a_blocked_pipe_read_cancelled_with_its_status_block`,
`cancel_synchronous_io_checks_its_thread_handle_and_status_block`,
`the_last_close_of_the_read_end_waits_for_a_blocked_synchronous_read`);
`crates/nt-layer/src/pending/tests.rs`
(`a_cancel_while_the_caller_holds_a_waited_request_is_deferred_to_the_hand_off`);
the fixture under minwine, whose output is now identical to the native run's.
