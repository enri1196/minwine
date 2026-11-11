# D261. M9 Task 11: NtCancelIoFile and CancelIo cancel the calling thread's requests on a file

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

A new call, `NtCancelIoFile(FileHandle, IoStatusBlock)` (Broker, number
93, 2 arguments; `ZwCancelIoFile` its alias), asks the process's request
registry (D255) to cancel the live requests on the handle's file object
that the calling thread issued. kernelbase's `CancelIo(hFile)` calls it.

**Documented (Microsoft Learn, CancelIo, read 2026-11-11).** It cancels
"all pending input and output (I/O) operations that are issued by the
calling thread for the specified file" and "does not cancel I/O operations
that other threads issue"; success means the cancel "was successfully
requested"; it does not wait ("The thread can use the GetOverlappedResult
function to determine when the I/O operations themselves have been
completed"); cancelled operations complete with `ERROR_OPERATION_ABORTED`;
"Calling the CancelIo function with a file handle that is not opened with
FILE_FLAG_OVERLAPPED does nothing". The page does not mention
`ERROR_NOT_FOUND`. The kernel-mode page of `NtCancelIoFile` was not read.

**Decision.**

1. *What it reaches.* D258's "found" rule, restricted to the calling
   thread (the initiating TID of the request) and the handle's file object:
   prepared requests end at once, submitted reactor requests get a cancel
   ticket (D257), a request with a cancel outstanding is left as it is. A
   blocking-executor request (a synchronous file object) is not reached;
   with D257 none is left running when the calling thread calls this.
2. *The result.* `STATUS_SUCCESS` with its `IO_STATUS_BLOCK` set to
   `(STATUS_SUCCESS, 0)` for any file object, whether or not a request was
   reached (CancelIo documents no not-found case and says a synchronous
   handle is a no-op; the NT detail is unverified). The standard streams and
   the null device: the same, nothing reached. A pseudo-handle or another
   object type `STATUS_OBJECT_TYPE_MISMATCH`, an unknown handle
   `STATUS_INVALID_HANDLE`, a NULL or misaligned `IoStatusBlock`
   `STATUS_ACCESS_VIOLATION`/`STATUS_DATATYPE_MISALIGNMENT` at decode (D45).
3. *No wait.* The call returns before the cancelled operations complete,
   as `CancelIoEx` does (D258); each completes later with its own status or
   `STATUS_CANCELLED`, through its normal publication.
4. *Thread exit* stays D258's rule 5: a request survives the thread that
   issued it. The native fixture of D262 (`m9_overlapped_native`) records
   what Windows does.

**Rules out.** Cancelling another thread's requests through `CancelIo`;
waiting in `CancelIo`; a new number that reuses or renumbers a slot.

Evidence: the Task 11 execution record; D258.
