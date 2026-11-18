# D255. M9 Task 09: pending I/O requests, one terminal publication, and the completion arguments of NtReadFile/NtWriteFile (amends D95)

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** D312, D361, D363
- **Superseded by:** —

**Scope.** Task 09: the ownership and state of a read or write request, the
order in which its outcome reaches the guest, and the `Event`, `ApcRoutine`
and `ApcContext` arguments of `NtReadFile`/`NtWriteFile`, which the decoder
refused (`STATUS_NOT_SUPPORTED`) since M3. No io_uring (Task 10), no Win32
overlapped wrapper change (Task 11), no completion port (Task 12). Every file
object minwine can open is still synchronous (`NtCreateFile` refuses an
asynchronous open until Task 11), so every request still completes before
its call returns; the state machine is written for the pending case too and
tested with an injected executor.

**Where it lives.** `crates/nt-layer/src/pending.rs`: `Requests`, one per
process in the NT layer, under the NT-layer lock. It has no I/O backend and
touches neither guest memory nor the sync engine itself: publication takes a
`CopyOut` (the gateway's guarded copies) and a `Notify` (the NT layer's
engine and thread APC queues), so tests drive it with an injected executor
and recording doubles.

**States.** `Prepared -> Submitted -> Terminal -> Published -> Retired`.

- `Prepared`: validated and recorded. The request owns the resolved file
  object (never the numeric handle), the event object (not its handle), the
  APC descriptor (routine, context), the guest addresses of the
  `IO_STATUS_BLOCK` and of a read's buffer, the offset and length, the
  initiating process and thread, an empty completion-port association
  (Task 12) and its host staging: a write's data, copied in at decode. Nothing
  has happened to the guest or the event.
- `Submitted`: the event is reset (before the operation begins) and the
  operation with its staging is lent to an executor, which owns the staging
  until it reports the one terminal completion of the original operation
  and hands the staging back with it.
- `Terminal`: the result is recorded: `(status, information)` with the IOSB
  to write, or a failure without a transfer.
- `Published`: the publication below happened exactly once (or was
  suppressed).
- `Retired`: the slot is free under a new generation, the staging budget
  released. A published request waits in `Published` while a cancel
  operation of its is outstanding; that cancel's own completion retires it.

A transition from any other state is refused (`WrongState`) and changes
nothing; a repeated terminal completion is refused. `RequestId` is a slot
index and a generation: a late completion, cancel or publication for a
retired id is refused as stale and never reaches the newer request in the
slot (generations are 32-bit and wrap; a stale id would have to survive
2^32 reuses of its slot).

**Cancellation is a competing request, not a retirement.** A prepared
request cancels at once (`STATUS_CANCELLED`, no transfer). A submitted one
gets a cancel ticket of its own identity, for the executor; the operation
may still complete normally, and its completion decides the status (as
`CancelIoEx` documents: "The operation completed normally. This can occur
even if the operation was canceled"). The cancel's completion
(`cancel_done`) records whether the executor found the operation and never
ends the request or touches its staging, so it cannot free memory the
operation still uses. A terminal request answers `TooLate`. The blocking
executor cannot cancel (`NotCancellable`): its request ends normally.

**Executors.** Today one: the blocking executor (`files::IoOp`, D95), on the
calling thread without the NT-layer lock, which allocates a read's staging
(at most `Limits::max_io_len`), runs the host `pread`/`pwrite` or stream I/O
and returns the completion. Task 10's reactor is the second: it takes a
submitted job, keeps its staging until the original completion (CQE) and
gives its cancel SQE the ticket's identity.

**Bounds.** At most 4096 live requests (the handle limit) and 256 MiB of
staging (four maximal reads) per process. Past either, `STATUS_INSUFFICIENT_RESOURCES`
before anything happens (no reset, no publication). A read's staging is
reserved against the budget at prepare and allocated by the executor;
host allocation failure itself still aborts, as every Rust allocation in
minwine does.

**Decoding and validation.** `decode` takes `Event`, `ApcRoutine` and
`ApcContext` as given (`nt_abi::IoNotify`); the other checks are unchanged
(D45). Under the NT-layer lock, in this order, before anything happens:

1. the file handle, its object type and access (`FILE_READ_DATA` for a read,
   write or append data for a write): `STATUS_INVALID_HANDLE`,
   `STATUS_OBJECT_TYPE_MISMATCH`, `STATUS_ACCESS_DENIED`, as before;
2. a non-NULL `Event`: an event handle with `EVENT_MODIFY_STATE`, else
   `STATUS_INVALID_HANDLE`, `STATUS_OBJECT_TYPE_MISMATCH` or
   `STATUS_ACCESS_DENIED` (the statuses of `NtSetEvent`);
3. `ByteOffset`: negative values other than `FILE_USE_FILE_POINTER_POSITION`
   and `FILE_WRITE_TO_END_OF_FILE` are `STATUS_INVALID_PARAMETER`; an
   asynchronous file object (neither `FILE_SYNCHRONOUS_IO_*` option) needs an
   explicit offset, since the I/O manager keeps a file position only for a
   synchronous one ("If the call to ZwCreateFile set either of the
   CreateOptions flags FILE_SYNCHRONOUS_IO_ALERT or
   FILE_SYNCHRONOUS_IO_NONALERT, the I/O Manager maintains the current file
   position", ZwReadFile/ZwWriteFile); the status, `STATUS_INVALID_PARAMETER`,
   is not documented (the ReactOS sources, read for behaviour, return it);
4. `FILE_NO_INTERMEDIATE_BUFFERING`: `Length` and the offset (the file
   pointer when none is given; not checked for `FILE_WRITE_TO_END_OF_FILE`)
   must be multiples of the 512-byte sector size (documented for
   ZwReadFile/ZwWriteFile); the status, `STATUS_INVALID_PARAMETER`, is not
   documented. Buffer alignment is not documented on those pages and the
   virtual volume reports byte alignment (`FileAlignmentInformation` 0), so
   none is checked;
5. the request bound.

The runtime checks a non-zero `ApcRoutine` before the call reaches the
gateway: it must lie in a loaded image, which is pinned (D250's rule for
`NtQueueApcThread`), else `STATUS_NOT_SUPPORTED`. Windows accepts any
address; this is the existing minwine limitation of D250.

**Publication order** (`Requests::publish`, under the NT-layer lock):

1. a read's data (the first `information` bytes of the staging) to its
   buffer, then the `IO_STATUS_BLOCK` (status, information);
2. then the event is set;
3. then the APC is queued on the initiating thread as
   `ApcRoutine(ApcContext, IoStatusBlock, 0)`, or, with a port association
   (Task 12) and no routine, the packet is posted.

Rules:

- **Which requests write the IOSB.** A completion with a transfer result
  (success, a short transfer, `STATUS_END_OF_FILE` as D45 writes it) writes
  it. A failure without a transfer (a host error, a lock conflict, a
  directory, a cancelled prepared request) writes none when the call returns
  the status itself, as before; a pended request always writes it, since the
  caller learns the outcome only there.
- **Copy faults.** Guest copies use the gateway's guarded copies. A fault
  stops the guest copies (no IOSB after a data fault, D45), is recorded
  (`CopyOutcome::Faulted`), and the caller of an immediate request gets
  `STATUS_ACCESS_VIOLATION`; for a pended request the IOSB is still tried with
  `STATUS_ACCESS_VIOLATION` and 0.
- **Notifications.** For an immediate request (the call returns the final
  status: always for a synchronous file object, and for an asynchronous one
  that completes before the call returns) the event and the APC or packet
  follow only a status that is not an error (`NT_ERROR`), so a success or a
  warning; an error status, `STATUS_END_OF_FILE` and a copy fault included,
  leaves the event as reset and queues nothing. A pended request always
  notifies, once.
- **Exactly one.** `publish` runs once per request; the state machine
  refuses a second.
- **Shutdown and parked threads.** When the process's shutdown commits
  (`NtTerminateProcess` of the process records the exit under the NT-layer
  lock and closes the registry), or the process no longer serves the
  initiating thread (D72), publication writes nothing to the guest, sets no
  event and queues nothing; the request still retires when its executor
  returns. Because publication runs under the same lock as the commit, no
  guest write follows it.

**Amends D95.** D95 had the gateway recheck under the lock whether the
thread is served and then copy a late I/O reply to the guest after
releasing it, which left a window for a shutdown to commit before the copy.
A read or write reply is now copied out under the NT-layer lock, after that
check, with the event and APC after it. The host I/O itself and the file I/O
locks stay outside the lock, as D95 says. The guest copy is a guarded memory
copy with no lock of its own in production (`DirectMemory`); the test
doubles that copy through the VA manager take its mutex after the NT-layer
lock, an order nothing reverses. Flush and the position/size classes keep
D95's path.

**Windows contract per operation.** "Documented" quotes Microsoft Learn
(ZwReadFile, ZwWriteFile, ReadFile, ReadFileEx, OVERLAPPED,
SetFileCompletionNotificationModes, CancelIoEx, as read on 2026-11-11);
"undocumented" marks minwine's choice where those pages are silent. No row is
observed natively yet (D244: a native run decides).

| Operation and outcome | Return | IOSB | Event | APC | IOCP packet |
| --- | --- | --- | --- | --- | --- |
| Read/write, refused before it begins (handle, access, event, offset, alignment, bound) | the error | not written | untouched | none | none |
| Read/write, synchronous file, success or short transfer | `STATUS_SUCCESS` | (status, bytes) | reset at start (documented, OVERLAPPED.hEvent), set after the IOSB (documented: "set to the signaled state after the read operation completes") | queued on the caller (undocumented for a synchronous file: ReadFileEx requires an overlapped handle) | never: no port is associated before Task 12, which settles whether a synchronous file can have one |
| Read, synchronous file, at or past the end | `STATUS_END_OF_FILE` | (EOF, 0), D45 | reset, not set (undocumented) | none (undocumented) | never |
| Read/write, synchronous file, failure while running | the error | not written | reset, not set (undocumented) | none (undocumented) | never |
| Read, copy fault at publication | `STATUS_ACCESS_VIOLATION` | not written after a data fault (D45) | reset, not set (undocumented) | none (undocumented) | never |
| Read/write, asynchronous file, immediate success (Task 11 opens these) | `STATUS_SUCCESS` | written | set (documented: FILE_SKIP_SET_EVENT_ON_HANDLE, "If an explicit event is provided for the request, it is still signaled") | queued (documented, ReadFileEx: "the system queues the completion routine call") | posted unless FILE_SKIP_COMPLETION_PORT_ON_SUCCESS (documented; Task 12) |
| Read/write, asynchronous file, immediate error | the error | not written (undocumented) | not set (undocumented) | none (undocumented; ReadFileEx says only that it returns 0) | none (undocumented) |
| Read/write, asynchronous file, pended (Task 10) | `STATUS_PENDING` | written at completion (documented, OVERLAPPED.Internal/InternalHigh) | set at completion (documented) | queued at completion (documented, ReadFileEx) | posted at completion (Task 12) |
| Cancel of a pending request (Task 10) | — | the operation's own status, or `STATUS_CANCELLED` (documented, CancelIoEx: completed normally or ERROR_OPERATION_ABORTED) | as for its completion | as for its completion | as for its completion |

**Explicit outcomes and cleanup.**

- *Handle close or reuse.* A request holds its file and event objects, not
  handles: closing either handle, or reusing its number, never retargets it.
  Closing a file object's last handle asks its live requests to cancel
  (`cancel_file`), a competing request (minwine's rule; Windows file
  systems are told at cleanup, which the pages read do not describe); the
  blocking executor cannot cancel, so they end normally. Byte-range locks
  still go with the last handle (D58, D95).
- *VM unmap or protect.* A write's data was copied in at decode and a read
  goes to host staging, so the operation never touches guest memory; an
  output unmapped or protected meanwhile faults at publication, as above.
- *Allocation failure.* Past the request or staging bound:
  `STATUS_INSUFFICIENT_RESOURCES` before anything happens.
- *Invalid completion addresses.* A NULL or misaligned IOSB is refused at
  decode (D45); one that faults at publication is recorded as a copy fault.
- *Process exit.* The registry closes with the commit: no new request
  (`STATUS_PROCESS_IS_TERMINATING`), no guest write, no event, no APC; late
  completions return their staging and retire. Threads in a blocking host
  operation are still not joined (D95).
- *Thread exit.* `cancel_thread` asks the thread's requests to cancel; it is
  not called yet, since a blocking request ends with its call. Whether
  Windows cancels a pending request when its thread exits is not on the
  pages read; Task 10 decides it with the reactor, with native evidence.
- *APC target gone.* The APC is lost and recorded
  (`Report::apc = Err(STATUS_INVALID_CID)`); the IOSB and event are
  unaffected.

**Guest wrappers' stack objects.** No request keeps a pointer into host
memory of a wrapper, and none outlives its call while it names an object on
the caller's stack: the offset and key are copied in at decode, a write's
data too, a read's data goes through host staging, and a request of a
synchronous file object is published before its call returns (so
kernelbase's stack `IO_STATUS_BLOCK` in `ReadFile`/`WriteFile` is alive when
it is written). A request that can pend exists only for an asynchronous file
object, which Task 11 opens; Task 11 must pass `OVERLAPPED.Internal` as its
IOSB (documented: "the system sets this member to STATUS_PENDING" when the
request is issued) and `OVERLAPPED.hEvent` as its event, never a stack copy.

**Not changed.** `NtCancelIoFileEx` still finds nothing to cancel
(`STATUS_NOT_FOUND`, D117): no request is cancellable before Task 10. The
other calls with `Event`/`ApcRoutine` arguments (`NtQueryDirectoryFile`,
`NtLockFile`, `NtFlushBuffersFileEx`, device and FS controls) keep their
current handling. A file handle as a wait object stays always signalled.
`ReadFileEx`/`WriteFileEx` stay `stub` (D189; Task 11).

**Evidence.** Unit tests with an injected executor
(`crates/nt-layer/src/pending/tests.rs`, 16 tests), NT-layer tests through
the decoder (`crates/nt-layer/src/tests/m9_io.rs`, 9), gateway tests with
guarded copies (`crates/gateway/src/tests/requests.rs`, 2), a runtime test
of the routine check and the APC's delivery
(`dispatch::tests::apc::a_write_apc_routine_is_checked_pinned_and_run_by_its_thread`).
No native Windows run; every "undocumented" cell is unverified.
