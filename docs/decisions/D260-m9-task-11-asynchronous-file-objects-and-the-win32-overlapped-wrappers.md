# D260. M9 Task 11: asynchronous file objects and the Win32 overlapped wrappers

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** D264, D362, D1415
- **Superseded by:** —

**Scope.** Task 11: `NtCreateFile` opens asynchronous file objects; the
file object's own event; kernelbase's `ReadFile`, `WriteFile`,
`GetOverlappedResult`, `GetOverlappedResultEx`, `ReadFileEx`, `WriteFileEx`
and `CancelIoEx` over D255, D257 and D258. `CancelIo` and `NtCancelIoFile`
are D261; the conformance support is D262. No completion port (Task 12): the
low-bit rule below only decides the `ApcContext` Task 12 will read. D255,
D257 and D258 are unchanged.

**Documented (Microsoft Learn, read 2026-11-11: ReadFile, ReadFileEx,
GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED, CancelIo, Testing
for the End of a File).** `OVERLAPPED.Internal`: "When the request is
issued, the system sets this member to STATUS_PENDING", then the status of
the completed request; `InternalHigh`: "The number of bytes transferred ...
The system sets this member if the request is completed without errors".
`hEvent` is "either zero or a valid event handle", "set to a signaled state
by the system when the operation has completed"; ReadFile and WriteFile
"set this handle to the nonsignaled state before they begin an I/O
operation". ReadFile: "ERROR_IO_PENDING is not a failure"; with an
`OVERLAPPED` on a synchronous handle "the read operation starts at the
offset that is specified in the OVERLAPPED structure"; on an asynchronous
handle the offset "is not automatically updated". The end of the file for an
asynchronous read is GetOverlappedResult returning FALSE with
`ERROR_HANDLE_EOF`, and it can also be met "during the initiating call to
ReadFile". GetOverlappedResult: `bWait` FALSE on a pending operation gives
`ERROR_IO_INCOMPLETE`; with `hEvent` NULL "the system uses the state of the
hFile handle" (discouraged). GetOverlappedResultEx: `dwMilliseconds` 0 gives
`ERROR_IO_INCOMPLETE` at once, an elapsed timeout `WAIT_TIMEOUT`, an
alertable wait ended by an APC `WAIT_IO_COMPLETION`. ReadFileEx "ignores the
OVERLAPPED structure's hEvent member" but uses `Internal`/`InternalHigh`;
the routine runs "when reading is completed or canceled and the calling
thread is in an alertable wait state"; "With no warnings, GetLastError will
return ERROR_SUCCESS"; at or past the end of the file the read "fails with
the error ERROR_HANDLE_EOF". OVERLAPPED: reusing one "before the previous
asynchronous operation has been completed" is "a common mistake"; no
diagnostic is documented.

**Decision.**

1. *Asynchronous file objects.* `NtCreateFile` without either
   `FILE_SYNCHRONOUS_IO_*` option opens an asynchronous file object (it
   refused with `STATUS_NOT_SUPPORTED` since M3). Its reads and writes are
   D255 requests with an explicit offset; the reactor (D257) runs them, or
   the blocking executor where D257 says so. `FileModeInformation` reports
   the options it was opened with, so neither synchronous bit.
2. *Zero length.* A zero-length read or write of an asynchronous file
   object completes before its call returns (the blocking executor:
   `STATUS_SUCCESS`, 0 bytes, the event set, the APC queued), so
   `ReadFile`/`WriteFile` return TRUE rather than `ERROR_IO_PENDING`.
   Windows allows either; which one NTFS gives is not documented
   (unverified; the native fixture records it).
3. *The file object's event.* An asynchronous file object has its own
   notification event, not signalled when it is created (minwine's choice;
   ReactOS initialises it so, read for behaviour only; unverified). A wait on
   its handle waits for that event. Each read or write of the object resets
   it at submission, with the request's event, and sets it at publication
   exactly when D255 sets the request's event (a pended request always; an
   immediate one after a status that is not an error), also when the request
   has its own event: `FILE_SKIP_SET_EVENT_ON_HANDLE` (documented, "If an
   explicit event is provided for the request, it is still signaled") implies
   the file object's event is set besides the explicit one; that mode is
   Task 12's. A synchronous file object stays always signalled (D255).
4. *`ReadFile`/`WriteFile` with an `OVERLAPPED`.* kernelbase writes
   `Internal = STATUS_PENDING` and calls `NtReadFile`/`NtWriteFile` with the
   `OVERLAPPED` itself as the `IO_STATUS_BLOCK` (`Internal`, `InternalHigh`
   at offsets 0 and 8), `&Offset` (offset 16) as `ByteOffset`, `hEvent` as
   the event exactly as given (the handle table ignores the two low tag bits,
   as Windows's does, so an event with the low bit set is still set), no APC
   routine, and `ApcContext` = the `OVERLAPPED` unless the low bit of
   `hEvent` is set, then NULL (the completion-port context; no port exists
   before Task 12, which owns the packet suppression). Nothing of the
   wrapper's frame is passed. `STATUS_PENDING` returns FALSE with
   `ERROR_IO_PENDING` and writes no byte count; an error status returns
   FALSE with its Win32 error (`STATUS_END_OF_FILE` is `ERROR_HANDLE_EOF`)
   and a byte count of 0; any other status returns TRUE with the byte count
   from `InternalHigh`. Without an `OVERLAPPED` the call keeps its stack
   `IO_STATUS_BLOCK` and the file pointer: a synchronous file object
   publishes before the call returns (D255); an asynchronous one needs an
   explicit offset, so it fails with `STATUS_INVALID_PARAMETER` before
   anything begins (D255); should it ever return `STATUS_PENDING`, the
   wrapper waits on the file handle before reading its stack block, so
   nothing writes the frame after it returns.
5. *`GetOverlappedResultEx`.* If `Internal` is not `STATUS_PENDING` the
   result is read at once. Otherwise `dwMilliseconds` 0 gives FALSE with
   `ERROR_IO_INCOMPLETE`; else it waits (alertable as asked) on `hEvent`, or
   on the file handle when `hEvent` is NULL: a timeout gives FALSE with
   `WAIT_TIMEOUT`, an APC FALSE with `WAIT_IO_COMPLETION`, a failed wait FALSE
   with its error; a wait that returns while `Internal` is still
   `STATUS_PENDING` (the event was set by someone else) gives FALSE with
   `ERROR_IO_INCOMPLETE` (minwine's choice, undocumented). The result: the
   byte count from `InternalHigh`, written whenever the operation is
   complete (undocumented when it fails), then TRUE if `Internal` is a
   success status, else FALSE with its Win32 error (a warning counts as a
   failure: undocumented, ReactOS's `NT_SUCCESS` test, read for behaviour).
   `GetOverlappedResult` is `GetOverlappedResultEx` with `INFINITE` or 0,
   not alertable. The event is not reset (the documentation tells the caller
   to use a manual-reset event).
6. *`ReadFileEx`/`WriteFileEx`.* kernelbase writes `Internal =
   STATUS_PENDING` and calls `NtReadFile`/`NtWriteFile` with no event (the
   `hEvent` member is the application's), kernelbase's own completion bridge
   as the APC routine (it lies in kernelbase's image, D250), the completion
   routine as `ApcContext`, the `OVERLAPPED` as the `IO_STATUS_BLOCK` and
   `&Offset`. An error status returns FALSE with its Win32 error; otherwise
   TRUE, with the last error `ERROR_SUCCESS` (pending or success) or the
   warning's error. The bridge runs on the initiating thread at an alertable
   wait (Task 07, D245) and calls `routine(dwErrorCode, dwNumberOfBytes,
   lpOverlapped)` with the Win32 error of `Internal`, `InternalHigh` and the
   `OVERLAPPED`. A NULL routine fails with `ERROR_INVALID_PARAMETER` before
   anything begins (minwine's choice: Windows does not say). On a
   synchronous handle the call reaches NT as given (D255: completes before
   it returns, the APC queued; the documentation requires an overlapped
   handle; unverified).
7. *`CancelIoEx`* stays `NtCancelIoFileEx` (D258), with the `OVERLAPPED` as
   `IoRequestToCancel`: it matches the request whose `IO_STATUS_BLOCK` is
   that `OVERLAPPED`. A successful cancel is a request; the operation
   completes later, and the buffer belongs to it until then.
8. *A reused `OVERLAPPED`.* No diagnostic: Windows documents none. Issuing a
   second request on an `OVERLAPPED` whose first is still pending makes both
   publish to the same `Internal`/`InternalHigh` in completion order, and
   `CancelIoEx` with it reaches both. Reuse after completion is valid: each
   call sets `Internal` again.
9. *Not changed.* `HasOverlappedIoCompleted` is a macro (no export);
   `CancelSynchronousIo` stays `wontfix-kept`; the offset in a synchronous
   handle's `OVERLAPPED` is not written back (the ReadFile page says "The
   system updates the OVERLAPPED offset and the file pointer before ReadFile
   returns"; whether `Offset` itself changes is unverified, recorded by the
   native fixture).

**Unverified natively (D244), recorded by the fixtures of D262:** items 2,
3 (initial state, events after an immediate error), the byte count and
warning rule of 5, the NULL routine of 6, the synchronous handle of 6, and
the `Offset` of 9.

**Rules out.** Any write by a request to a kernelbase frame after the
wrapper returned; a pseudo-synchronous wrapper that waits for an
overlapped request; `ERROR_IO_PENDING` for a request that already completed.

Evidence: the Task 11 execution record in `docs/m9-implementation-tasks.md`;
D255, D257, D258.
