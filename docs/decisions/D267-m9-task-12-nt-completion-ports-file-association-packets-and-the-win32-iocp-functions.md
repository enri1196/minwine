# D267. M9 Task 12: NT completion ports, file association, packets and the Win32 IOCP functions

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** D269, D1657
- **Superseded by:** —

**Scope.** Task 12 items 1 to 3: the NT `IoCompletion` object
(`NtCreateIoCompletion`, `NtOpenIoCompletion`, `NtSetIoCompletion(Ex)`,
`NtRemoveIoCompletion(Ex)`, `NtQueryIoCompletion`), the association of a file
object with a port (`NtSetInformationFile` classes 30 and 41), the one packet a
read or write request posts (D255's step 3, `Notify::post_port`), and
kernelbase's `CreateIoCompletionPort`, `GetQueuedCompletionStatus(Ex)`,
`PostQueuedCompletionStatus` and `SetFileCompletionNotificationModes`. Thread-pool
I/O is D268. D255, D257, D258 and D260 are unchanged except where this entry
fills the cells they left to Task 12.

**Documented (Microsoft Learn, read 2026-11-12: I/O Completion Ports,
CreateIoCompletionPort, GetQueuedCompletionStatus, GetQueuedCompletionStatusEx,
SetFileCompletionNotificationModes).** Packets are "queued in first-in-first-out
(FIFO) order"; "Threads that block their execution on an I/O completion port are
released in last-in-first-out (LIFO) order"; "while the packets are queued in
FIFO order they may be dequeued in a different order". A thread calling
GetQueuedCompletionStatus "becomes associated with the specified I/O completion
port until one of three things occurs: The thread exits, specifies a different
I/O completion port, or closes the I/O completion port"; "a single thread can be
associated with, at most, one I/O completion port". "When a completion packet is
queued ... If the number of threads running is less than the concurrency value
..., one of the waiting threads (the most recent one) is allowed to process the
completion packet." The concurrency value "limits the number of runnable threads
associated with the completion port"; zero means "as many concurrently running
threads as there are processors". A waiting thread may take a packet "if another
running thread associated with the same I/O completion port enters a wait state
for other reasons"; when that thread runs again "there may be a brief period when
the number of active threads exceeds the concurrency value". "A handle can be
associated with only one I/O completion port, and after the association is made,
the handle remains associated with that I/O completion port until it is closed";
the per-handle key "is included in every I/O completion packet"; duplicated
handles' "operations ... generate completion notifications"; an associated handle
"cannot be used in the ReadFileEx or WriteFileEx function". For
INVALID_HANDLE_VALUE "the ExistingCompletionPort parameter must be NULL".
GetQueuedCompletionStatus: on a timeout it "returns FALSE, and sets *lpOverlapped
to NULL"; if "the completion port handle ... is closed while the call is
outstanding, the function returns FALSE, *lpOverlapped will be NULL, and
GetLastError will return ERROR_ABANDONED_WAIT_0"; a dequeued packet "for a failed
I/O operation" returns FALSE with the count, key and `OVERLAPPED` stored; an
event whose low-order bit is set "prevents the completion of the overlapped I/O
from enqueing a completion packet". GetQueuedCompletionStatusEx returns TRUE when
at least one entry is removed, FALSE with ERROR_ABANDONED_WAIT_0 on a closed
handle, and with `fAlertable` performs an alertable wait.
SetFileCompletionNotificationModes: modes cannot be removed once set;
FILE_SKIP_COMPLETION_PORT_ON_SUCCESS (1) suppresses the packet when a port is
associated, the file is asynchronous and the request "returns success
immediately"; FILE_SKIP_SET_EVENT_ON_HANDLE (2) stops the file object's event,
while "an explicit event ... is still signaled".

**Decision.**

1. *The object.* A new NT object type, the completion port, in the engine of
   D69 (one lock with every other sync object, so no packet is lost between a
   post and a waiter). Rights: `IO_COMPLETION_QUERY_STATE` 1,
   `IO_COMPLETION_MODIFY_STATE` 2, `IO_COMPLETION_ALL_ACCESS` 0x1F0003, generic
   mapping as for events. `NtCreateIoCompletion(Handle, Access,
   ObjectAttributes, Count)`: a concurrency of 0 is the number of processors;
   it may be named in the namespace of D74/D75 (events, mutexes, semaphores and
   sections share it; `OBJ_OPENIF` opens a port of the same name, another type
   is `STATUS_OBJECT_TYPE_MISMATCH`). `NtOpenIoCompletion` opens by name.
   `NtQueryIoCompletion(IoCompletionBasicInformation = 0)` returns `Depth`, the
   number of queued packets (a `LONG`, length 4, else
   `STATUS_INFO_LENGTH_MISMATCH`), with `QUERY_STATE`.
2. *Waits on a port.* A port handle with `SYNCHRONIZE` is waitable: signalled
   while a packet is queued. A wait never removes or reserves a packet (D243's
   readiness rule). Unverified natively (the fixture records it).
3. *Association.* `NtSetInformationFile(FileCompletionInformation = 30,
   {Port, Key}, 16 bytes)` stores the port and the full 64-bit key on the file
   object, so every handle to it (duplicates included) posts to it. The port
   handle needs `MODIFY_STATE` (else `STATUS_ACCESS_DENIED`; another type
   `STATUS_OBJECT_TYPE_MISMATCH`; a bad one `STATUS_INVALID_HANDLE`). A file
   object that already has a port, the same one included, is
   `STATUS_INVALID_PARAMETER`. No access right on the file handle is needed. A
   synchronous file object can be associated (the documentation says the handle
   "has to have been opened" for overlapped I/O, without saying what fails;
   unverified, recorded by the fixture). The std streams and the null device
   are not file objects in minwine: `STATUS_INVALID_DEVICE_REQUEST`, as for the
   other classes they do not keep. The association ends only with the file
   object (the last handle and the last request).
4. *Notification modes.* `NtSetInformationFile(FileIoCompletionNotificationInformation
   = 41, ULONG)`: bits 1 (skip the port on immediate success), 2 (skip the file
   object's event) and 4 (`FILE_SKIP_SET_USER_EVENT_ON_FAST_IO`, accepted and
   without effect: minwine has no fast-I/O path) are or-ed in and never cleared;
   any other bit is `STATUS_INVALID_PARAMETER`. The query of class 41 returns
   them.
5. *Which requests post, exactly one packet each.* A read or write request
   (D255) gets its port when it is prepared: its file object has one, the call
   has no `ApcRoutine`, and its `ApcContext` is not 0 (kernelbase passes 0 for
   an event with its low bit set, D260 item 4; so does any caller without an
   `OVERLAPPED`). The packet follows D255's notification rule: a pended request
   always posts, an immediate one only after a status that is not an error,
   and not at all when the file object is asynchronous, has mode 1 and the
   status is a success (`NT_SUCCESS`). A request with an `ApcRoutine` queues its
   APC and posts nothing (D255's order: the APC, else the packet); whether
   Windows refuses `ReadFileEx` on an associated handle instead is recorded by
   the fixture. The packet is `{key, ApcContext, status, information}` with the
   full 64-bit key and pointer, the status and count the `IO_STATUS_BLOCK` got
   (`STATUS_ACCESS_VIOLATION` and 0 after a copy fault). It is posted after
   the guest copies and the event (D255, D263): the `IO_STATUS_BLOCK` is
   written at completion, not when the packet is removed. The I/O Completion
   Ports page says the status block "will not be updated until the packet is
   removed"; that cannot hold for an immediate success, whose count the caller
   reads from it, so minwine keeps D255's order and the fixture records what
   Windows does for a pended request. A packet for a closed port is dropped
   (`Report::port = Err`). Mode 2 stops the file object's event at publication
   (D260 item 3); the request's own event is still set.
6. *User packets.* `NtSetIoCompletion(Port, Key, ApcContext, Status,
   Information)` and `NtSetIoCompletionEx(Port, Reserve, ...)` queue a packet as
   given, with `MODIFY_STATE`. A non-NULL reserve handle names no object minwine
   has (no reserve objects): `STATUS_INVALID_HANDLE`. At most 1,048,576 packets
   may be queued on a port by these calls; past that,
   `STATUS_INSUFFICIENT_RESOURCES` (plan §8, invariant 5; Windows documents no
   bound). I/O packets are never refused: they are bounded by D255's 4096
   requests.
7. *Removal and the concurrency contract* (the queue object Windows
   describes, implemented as such, not as a queue plus a semaphore):
   - packets leave in FIFO order; waiting removers are a LIFO stack;
   - each port counts its *active* threads: threads associated with it that
     are not waiting. A removal by thread T first ends T's activity on its
     current port (on another port, T leaves it, which may release a waiter
     there; on this one, T stops counting), and associates T with this port;
   - a removal takes packets only while active < concurrency, then counts T
     active again; otherwise it waits at the top of the stack;
   - posting a packet gives it to the top waiter if active < concurrency;
   - an associated thread that blocks in any engine wait (`NtWaitFor*`,
     `NtSignalAndWaitForSingleObject`, an alertable delay, a removal on another
     port) stops counting, which may release a waiter; it counts again when the
     wait ends, which may exceed the concurrency value for a while
     (documented). Non-alertable `Sleep`/`NtDelayExecution` with a nonzero
     interval does the same through the engine's two calls for it. A thread
     blocked outside the engine (a synchronous host read, `SuspendThread`)
     still counts: a limitation;
   - every return from a removal (packets, timeout, alert, abandonment) leaves
     T associated and counted active, as a running thread is.
   `NtRemoveIoCompletion(Port, *Key, *ApcContext, *IoStatusBlock, Timeout)`
   writes one packet and returns `STATUS_SUCCESS` (the packet's own status is in
   the block), `STATUS_TIMEOUT` with nothing written, or
   `STATUS_ABANDONED_WAIT_0` (0x80) when the port closed during the wait.
   `NtRemoveIoCompletionEx(Port, Entries, Count, *Removed, Timeout, Alertable)`
   takes up to `Count` packets (at most 1024 per call; fewer is allowed) as
   32-byte `FILE_IO_COMPLETION_INFORMATION` entries; `Count` 0 is
   `STATUS_INVALID_PARAMETER`; a timeout or alert writes `Removed` = 0; an
   alertable call with user APCs queued returns `STATUS_USER_APC` before
   taking a packet (D247's order for waits, unverified for ports; recorded by
   the fixture). Both need `MODIFY_STATE`.
8. *Thread exit and port close.* A thread that exits leaves its port (it stops
   counting; a waiter may be released). The last handle of a port closes it:
   its waiters return `STATUS_ABANDONED_WAIT_0`, its packets are discarded, its
   threads are no longer associated, later packets for its files are dropped.
   A duplicated handle keeps it open; a file's association does not (the
   documentation counts files as references for the object's lifetime, and a
   closed handle for the waiters). Process exit cancels removals as every wait
   (D72).
9. *Win32.* `CreateIoCompletionPort`: `INVALID_HANDLE_VALUE` with a NULL port
   creates one (the key ignored); `INVALID_HANDLE_VALUE` with a port is
   `ERROR_INVALID_PARAMETER` (the documentation says it "must be NULL";
   minwine's error, recorded by the fixture); a file with a NULL port creates a
   port and associates it, closing the new port again if the association
   fails; a file with a port associates it and returns the same handle (the
   concurrency ignored). `GetQueuedCompletionStatus`: `NtRemoveIoCompletion`;
   a packet whose status is `NT_SUCCESS` returns TRUE; another returns FALSE with
   its Win32 error and the outputs written; `STATUS_TIMEOUT` gives `WAIT_TIMEOUT`
   (258) and `STATUS_ABANDONED_WAIT_0` gives `ERROR_ABANDONED_WAIT_0` (735), both
   with `*lpOverlapped` NULL. `GetQueuedCompletionStatusEx` passes the
   `OVERLAPPED_ENTRY` array itself (the same layout as
   `FILE_IO_COMPLETION_INFORMATION`): TRUE with at least one entry; a timeout
   `WAIT_TIMEOUT`, an APC `WAIT_IO_COMPLETION`, a closed port
   `ERROR_ABANDONED_WAIT_0`, all FALSE with `*ulNumEntriesRemoved` 0.
   `PostQueuedCompletionStatus` is `NtSetIoCompletion(key, OVERLAPPED,
   STATUS_SUCCESS, bytes)`. `SetFileCompletionNotificationModes` is class 41.

**Unverified natively (D244), recorded as `observe` lines by `m9_iocp`:** item
2 (a wait on the port), item 3 (a synchronous handle), item 5 (an
`ApcContext` 0 through `NtReadFile`, `ReadFileEx` on an associated handle, the
`IO_STATUS_BLOCK` of a pended request before the packet is removed), item 7
(the APC/packet order of an alertable removal, `Count` 0), item 9
(`INVALID_HANDLE_VALUE` with a port).

**Rules out.** A queue plus a semaphore; a wait on a port that takes a packet;
more than one packet per request; a packet for a request that queued an APC.

Evidence: the Task 12 execution record in `docs/m9-implementation-tasks.md`;
D69, D72, D243, D247, D255, D260, D263.
