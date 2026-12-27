# D1415. A call without an OVERLAPPED lasts until its request is over (amends D258, D260, D1412)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`ReadFile`, `WriteFile`, `DeviceIoControl`, `ConnectNamedPipe`,
`DisconnectNamedPipe`, `WaitCommEvent`, `ReadDirectoryChangesW`, `BackupRead`
and `BackupWrite` with no `OVERLAPPED`, on a handle opened with
`FILE_FLAG_OVERLAPPED`, return only once their own request has written its
`IO_STATUS_BLOCK`. That block is on the call's stack. D260 item 4 waited once on
the file for it, but any other request of the file that ends sets the file's
event as well: the call then returned success with nothing read, and its
request wrote later to whatever had the stack by then.

- **The wait** looks at the block's `Status`, which is written last (D263), and
  between two looks waits on the file, 1 ms at first and at most 128 ms. The
  limit is for what never sets the file's event: a handle another thread closed,
  `FILE_SKIP_SET_EVENT_ON_HANDLE`. If the event stays set by another request it
  sleeps 1 ms. The wait is not alertable, and costs nothing unless the request
  pends.
- **What ends it** is what ends any request: its completion, the other end's
  close, `CancelIoEx`, `CancelIo`, the last close of the file.
  `CancelSynchronousIo` does not find it (`ERROR_NOT_FOUND`). A pipe whose other
  end never answers blocks the call, as it does a synchronous one.
- **A thread that ends takes its stack along.** Before the stack of a thread is
  freed, the requests whose `IO_STATUS_BLOCK` or buffer is on it are asked to
  cancel, and write nothing any more even if they complete; their event and
  packet still come. This amends D258 item 5 for these requests only; every other
  request still outlives its thread.

**Nothing but files and directories is opened to learn what it is.** D1412 looked
at a name by a stat first only in the host's `/dev`, so a device node somebody
made elsewhere was opened, though never used (its limit `serial-node`). Now every
name is looked at first, and what is neither a file, a directory nor a device
that may be opened is refused with `STATUS_ACCESS_DENIED`, wherever it is.

**What is documented and what is inferred.** Learn requires an `OVERLAPPED`
there, "otherwise, the function can incorrectly report that the read operation
is complete" (ReadFile), or it "fails in unpredictable ways" (DeviceIoControl).
It says nothing of memory written later. That the call waits for its own request
is minwine's choice, not observed on Windows; so is the answer of
`CancelSynchronousIo`. Runs r1 and r2 of Task 11 show that Windows cancels a
thread's pending pipe read when the thread exits (`STATUS_CANCELLED`); that it
does so for a thread another one ended is inferred.

Checked by `m11_b_p07_pended` and `m11_b_p07_wow64_pended`, whose "observe" lines
a native run may settle.

Not covered: `dbghelp`'s minidump writer has the same pattern with no wait at
all.
