# D268. M9 Task 12: thread-pool I/O, one process port, start and cancel accounting

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** D691
- **Superseded by:** —

**Scope.** Task 12 item 4: ntdll's `TpAllocIoCompletion`,
`TpStartAsyncIoOperation`, `TpCancelAsyncIoOperation`, `TpWaitForIoCompletion`,
`TpReleaseIoCompletion`, and kernelbase/kernel32's `CreateThreadpoolIo`,
`StartThreadpoolIo`, `CancelThreadpoolIo`, `WaitForThreadpoolIoCallbacks`,
`CloseThreadpoolIo`, over D75's guest thread pool and D267's ports. D75's
sentence "Thread-pool I/O needs completion ports and is later" is the work this
entry does.

**Documented (Microsoft Learn, read 2026-11-12: CreateThreadpoolIo,
StartThreadpoolIo, CancelThreadpoolIo, WaitForThreadpoolIoCallbacks,
CloseThreadpoolIo, I/O Completion Ports).** "You must call [StartThreadpoolIo]
before initiating each asynchronous I/O operation ... Failure to do so will cause
the thread pool to ignore an I/O operation when it completes"; CancelThreadpoolIo
must be called when the I/O call fails with an error other than ERROR_IO_PENDING,
or returns success at once with FILE_SKIP_COMPLETION_PORT_ON_SUCCESS, whose
callback "will not be called". WaitForThreadpoolIoCallbacks "Waits for
outstanding I/O completion callbacks to complete"; with fCancelPendingCallbacks
TRUE "only queued callbacks are canceled. Pending I/O requests are not canceled.
Therefore, the caller should call GetOverlappedResult ... before freeing the
structure. As an alternative, set fCancelPendingCallbacks to FALSE and have the
associated I/O completion callback free the OVERLAPPED structure."
CloseThreadpoolIo: the object "is freed asynchronously after the outstanding
callbacks complete"; no more overlapped I/O may be caused after it. The Win32
callback is `IoCompletionCallback(Instance, Context, Overlapped, IoResult,
NumberOfBytesTransferred, Io)` with `IoResult` a system error code (NO_ERROR on
success). The thread pool "uses IOCP internally".

**Decision.**

1. *One port per process.* ntdll creates one completion port for thread-pool
   I/O at the first `TpAllocIoCompletion` and one guest I/O thread
   (`RtlCreateUserThread`, as D75's timer and wait threads) that removes its
   packets forever. Each packet's key is the `TP_IO` object; the I/O thread
   queues the object's callback on the object's pool, whose guest worker
   threads run it (they are registered guest threads, so no host-to-guest
   bridge of Task 03 is involved). Neither the port nor the thread is ever
   released.
2. *`TpAllocIoCompletion(&Io, File, Callback, Context, Environ)`* associates
   `File` with that port (D267 item 3); an association failure (a file that
   already has a port, a handle that is not a file) fails the call with that
   status and frees the object. The object joins the environment's cleanup
   group like any other.
3. *Accounting.* `TpStartAsyncIoOperation` adds one expected completion, which
   holds a reference on the object and counts as an outstanding callback.
   `TpCancelAsyncIoOperation` removes one (none: no effect). A packet for the
   object takes one expected completion and queues the callback with its
   reference and count; a packet with none expected is ignored (documented). The
   kernel I/O is never cancelled by any of these: cancelling the accounting is
   not `CancelIoEx`.
4. *Waiting.* `TpWaitForIoCompletion(Io, FALSE)` waits until no callback is
   queued or running and no started operation is expected, so a callback that
   frees its `OVERLAPPED` has run (documented alternative). With TRUE it drops
   the queued callbacks, marks every expected completion as discarded (its
   packet, when it comes, runs no callback and releases its reference), and
   waits only for the running callbacks; it does not wait for the I/O itself
   (documented: "Pending I/O requests are not canceled"). A cleanup group's
   release with cancellation does the same.
5. *Release.* `TpReleaseIoCompletion` drops the creator's reference; the object
   goes when no callback and no expected completion holds it (documented:
   freed asynchronously). The file stays associated with the port (D267 item 3:
   an association ends with the file object).
6. *The callback.* ntdll calls the native `PTP_IO_CALLBACK` as
   `Callback(Instance, Context, ApcContext, &IoStatusBlock, Io)`, the block on
   the worker's stack. kernelbase's `CreateThreadpoolIo` passes its own
   callback and stores the application's in a word ntdll reserves in every
   `TP_IO` object for it (offset `guest_common::pool::TP_IO_WIN32_CALLBACK`, a
   private layout shared by minwine's own two DLLs only; ntdll never reads it).
   kernelbase's callback calls `pfnio(Instance, Context, ApcContext,
   RtlNtStatusToDosError(Status), Information, Io)`. `StartThreadpoolIo`,
   `CancelThreadpoolIo`, `WaitForThreadpoolIoCallbacks` and `CloseThreadpoolIo`
   are forwarders to the `Tp*` functions, as D75's are.

**Unverified natively (D244), recorded by `m9_tpio`:** whether
`WaitForThreadpoolIoCallbacks(FALSE)` waits for a started operation that has not
completed (the fixture starts one without I/O and sees whether a waiter returns
before `CancelThreadpoolIo`), and what happens to a packet for an object with no
started operation beyond "ignored".

**Rules out.** Cancelling kernel I/O from the thread-pool accounting; running a
callback for an unstarted or discarded completion; a host thread per I/O object.

Evidence: the Task 12 execution record; D75, D267.
