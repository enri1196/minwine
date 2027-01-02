# D258. M9 Task 10: NtCancelIoFileEx finds pending requests; a request survives its thread; the last close cancels

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** D361, D362, D1415, D1657
- **Superseded by:** —

`NtCancelIoFileEx(FileHandle, IoRequestToCancel, IoStatusBlock)` now asks
the process's request registry (D255) to cancel the live requests on the
handle's file object, issued by any thread of the process, or only the
one whose `IO_STATUS_BLOCK` address is `IoRequestToCancel` when that is
not NULL. It returns `STATUS_NOT_FOUND` when no request could be asked to
cancel, as before (D117) when nothing is pending, and `STATUS_SUCCESS`,
with its own `IO_STATUS_BLOCK` set to `(STATUS_SUCCESS, 0)`, when at least
one was. A request does not end when the thread that issued it exits. The
last close of a file object keeps D255's rule: its requests are asked to
cancel. The Win32 `CancelIo`/`CancelIoEx` stay Task 11's.

**Documented (Microsoft Learn, CancelIoEx, CancelIo, Canceling Pending I/O
Operations, CloseHandle, Synchronous and Asynchronous I/O; read
2026-11-11).** `CancelIoEx` "only cancels I/O operations in the current
process, regardless of which thread created the I/O operation"; with
`lpOverlapped` NULL "all I/O requests for the hFile parameter are
canceled", otherwise "only those specific I/O requests that were issued
for the file with the specified lpOverlapped"; when it "cannot find a
request to cancel, the return value is 0 (zero), and GetLastError returns
ERROR_NOT_FOUND"; success means the cancel was "successfully requested"
and "does not wait"; "Calling the CancelIoEx function does not guarantee
that an I/O operation will be canceled": the operation completes normally,
cancelled (`ERROR_OPERATION_ABORTED`, `STATUS_CANCELLED`) or with another
error. `CancelIo` is "issued by the calling thread" only. The kernel-mode
`NtCancelIoFileEx` page could not be read (HTTP 404); `OVERLAPPED.Internal`
is the `IO_STATUS_BLOCK` (D255), so `IoRequestToCancel` is compared with
the request's `IO_STATUS_BLOCK` address.

**Decision.**

1. *What counts as found.* A request the cancel reaches before it is
   terminal: a prepared one (cancelled at once), a submitted one of the
   reactor (a ticket for the reactor, D257), or one whose cancel is already
   outstanding. A request already terminal, or one of the blocking
   executor (a synchronous file object, whose call is running on another
   thread: `NotCancellable`, D255), is not found. Windows can cancel some
   synchronous operations ("an I/O completion packet is not queued to the
   port if a synchronous operation is successfully canceled"); minwine's
   blocking executor cannot, a limitation.
2. *The outcome.* As D255 and D257: the operation may still win and
   complete normally; otherwise it completes with `STATUS_CANCELLED` and
   the bytes already moved. The cancel's own completion never ends the
   request or frees its staging, and the request retires only when both
   completions are in. The call returns before either.
3. *The handle.* A pseudo-handle or a handle of another object type is
   `STATUS_OBJECT_TYPE_MISMATCH`, an unknown one `STATUS_INVALID_HANDLE`,
   as before. The standard streams and the null device have no
   cancellable request: `STATUS_NOT_FOUND`.
4. *The `IO_STATUS_BLOCK`.* Checked at decode (non-NULL, aligned, D45);
   written `(STATUS_SUCCESS, 0)` on success only. Undocumented (the
   kernel-mode page was not readable); a native run decides.
5. *Thread exit.* A request outlives the thread that issued it: its
   `IO_STATUS_BLOCK`, event and port packet are still published; its APC,
   which only that thread could run, is lost and recorded (D255).
   `Requests::cancel_thread` stays for Task 11's `CancelIo` (the calling
   thread's requests on one file). The pages read do not say what Windows
   does with a pending request at thread exit. Cancelling would change the
   bytes a program sees written, and requests on a file associated with a
   completion port must survive their thread for thread-pool I/O (Task
   12); minwine takes the rule that never loses an operation. A native
   fixture in Task 11 (a thread that issues an overlapped pipe read and
   exits) decides it.
6. *Last close.* D255's rule stands: when the last handle of a file object
   closes, its live requests are asked to cancel, competing as above. The
   pages read leave the pending operations to the object's own
   documentation and do not describe it for files; minwine's choice,
   unverified.

**Not changed.** The decoder; the call number; the blocking executor.
D117's `STATUS_NOT_FOUND` stays the answer whenever nothing cancellable
is pending, which is every call until Task 11 opens an asynchronous file.

**Rules out.** Reporting success when no request was reached; retiring a
request or freeing its staging at a cancel; cancelling a request because
its thread exited.

Evidence: the Task 10 execution record; D117, D255, D257.
