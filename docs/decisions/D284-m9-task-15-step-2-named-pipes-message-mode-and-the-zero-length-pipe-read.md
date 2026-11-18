# D284. M9 Task 15 step 2: named pipes, message mode and the zero-length pipe read

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** D285, D286, D361
- **Superseded by:** —

**Decision.** A named pipe instance is a listening `AF_UNIX` socket bound
inside the prefix, one per instance, and a connected instance is the socket
pair `accept` makes: `SOCK_STREAM` for a byte-type pipe, `SOCK_SEQPACKET`
for a message-type pipe, so the kernel keeps every message boundary. The
names live in `<prefix>/named-pipes/`, so every process that runs in one
prefix, independent roots included, sees the same pipe names, and nothing
outside the prefix does. A zero-length read of a pipe end now behaves as on
Windows: it waits until data is queued (or the writer goes, or it is
cancelled) and completes with no bytes, leaving the data queued. Every value
this entry calls "observed" comes from the native probe run r1
(`43435019002`, windows-2025, Windows Server 2025 Datacenter 24H2 build
10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`, built from
`6d32120`, `m9_npipe_probe.exe` sha256 `25aeadb2…a641d1`; evidence
`docs/m9-evidence/task15-s2-r1-windows/`). The rest follows Microsoft's
documentation (CreateNamedPipeW, ConnectNamedPipe, DisconnectNamedPipe,
WaitNamedPipeW, CallNamedPipeW, TransactNamedPipe, PeekNamedPipe,
GetNamedPipeInfo, GetNamedPipeHandleStateW, SetNamedPipeHandleState, Named
Pipe Type, Read, and Wait Modes; read 2026-11-13) or is a default marked
"default". The user decided on 2026-11-13 that the zero-length read
difference D283 recorded is fixed in this step.

This amends D264 (its zero-length rule, for pipe ends), D257 (which requests
the reactor completes without a ring read), D282 and D283 (named pipes,
message mode, duplex instances, and the zero-length read they left as
recorded differences), and D223 and D273 (the namespace reach, for named
pipes only).

## The zero-length read (amends D264 for pipes, D283)

Observed (r1), for an asynchronous anonymous pipe and a named byte pipe
alike:

- a zero-length overlapped read of an empty pipe pends: still pending at
  200 ms, 1 s, 5 s and 15 s (anonymous; 200 ms and 1 s for the named pipe);
- a write of 5 bytes completes it with success and 0 bytes, and the 5 bytes
  stay queued (PeekNamedPipe: 5 available);
- with data already queued it completes before the call returns (ReadFile
  TRUE, 0 bytes), the data still queued;
- a zero-length write does not complete it, nor a pending 10-byte read;
- CancelIoEx completes it with `ERROR_OPERATION_ABORTED`
  (`STATUS_CANCELLED`), 0 bytes;
- the writer's close completes it with `ERROR_BROKEN_PIPE`
  (`STATUS_PIPE_BROKEN`); after the close it fails at once with the same;
- a blocking zero-length read of an empty synchronous pipe (CreatePipe)
  blocks (still blocked at 500 ms) until data arrives, then returns TRUE
  with 0 and the data queued.

In message mode (a client in message read mode):

- the zero-length read of an empty pipe pends; a 5-byte message completes
  it with `ERROR_MORE_DATA` (`STATUS_BUFFER_OVERFLOW`) and 0 bytes, the
  message left whole;
- with a message queued it fails at once with `ERROR_MORE_DATA`, 0 bytes;
- a zero-length message completes it with success and 0 (the empty message
  consumed), and completes a pending 10-byte read the same way.

**Rule.** A zero-length read of a pipe end (anonymous or named) is ready
when data is queued, a message is queued, or the other end is gone; until
then it waits: an asynchronous end's request pends on the reactor, which
arms a readiness poll for the descriptor instead of a ring read (no bytes
move), and a synchronous end's request waits on the blocking executor
outside the NT-layer lock (D95). When ready it completes: with no writer
and nothing queued, `STATUS_PIPE_BROKEN` (or `STATUS_PIPE_DISCONNECTED`,
below); in byte read mode, success with 0 bytes, nothing consumed; in
message read mode, success with 0 consuming an empty message, else
`STATUS_BUFFER_OVERFLOW` with 0, nothing consumed. A nonblocking
(`PIPE_NOWAIT`) end keeps D282's at-once answers. A cancel completes it
`STATUS_CANCELLED` (D258). D264 still holds for files; a zero-length write
still completes before its call returns.

## Transport

- **Directory.** `<prefix>/named-pipes/`, where `<prefix>` is the parent of
  the prefix's `drive_c` (D97), made on first use. A pipe name is the part
  after `\Device\NamedPipe\` (or `\??\pipe\`, the Win32 `\\.\pipe\`); each
  name gets a directory named by the 128-bit FNV-1a hash, in hexadecimal, of
  its UTF-16 units upcased with `rtl::case::upcase` (names are not case
  sensitive, observed). The directory holds a `lock` file and one socket per
  listening instance, `s<slot>`. A socket is bound and connected through
  `/proc/self/fd/<directory descriptor>/s<slot>`, so the 108-byte
  `sun_path` limit never meets a long prefix path. Directories stay after
  the last instance closes (small, reused).
- **The `lock` file.** Byte-range open-file-description locks
  (`F_OFD_SETLK`, D272's wrappers): one lock byte per slot (255 slots, the
  `PIPE_UNLIMITED_INSTANCES` count), held by the instance's own description
  of the file for its lifetime, so a crash releases it; one byte for a
  creation mutex, held only while an instance is created. The file's first
  bytes hold the pipe's settings, written by the first instance: magic,
  version, type (byte or message), configuration (inbound, outbound, full
  duplex), maximum instances, default timeout; then one 16-byte record per
  slot: state (free, listening, connected, disconnected), the generation of
  its current listening period and the generation it last disconnected.
- **An instance exists** while its slot byte is locked. Clients connect only
  to a slot whose lock is held: `ECONNREFUSED` or a missing socket there is
  a busy instance (connected or disconnected), `EAGAIN` a listening instance
  that already has a client queued (the listen backlog is 0, which Linux
  takes as one pending connection), and an unlocked slot's socket is a
  stale file of a dead process, ignored, unlinked by the next creator of
  that slot.
- **Server end.** The file object's descriptor is a fixed number whose
  description changes with the state (`dup3` in `sys`): the listener while
  listening, the accepted socket while connected, an unconnected socket of
  the same type while disconnected. Accepting shuts the listener's receive
  side down first (new clients are refused, then counted busy), accepts the
  one queued client, unlinks the socket, and installs the connection. A
  client that arrives before `ConnectNamedPipe` is accepted at the server's
  next operation (Windows lets the server read and write then, observed).
  A transferred server end is refused (`STATUS_NOT_SUPPORTED`, D276 point 1;
  default, a recorded difference); a client end transfers (record kind 12,
  below).
- **Message mode.** `SOCK_SEQPACKET` keeps boundaries; every message socket
  sets `SO_PASSCRED`, so each record carries credentials and a zero-length
  message (a record with no bytes) is told apart from the end of the
  connection (no record). A message read takes the whole record (its length
  from `MSG_PEEK | MSG_TRUNC`); what does not fit the caller's buffer stays
  with the reading file object as the rest of that message, read first by
  the next read (observed: the rest of a message stays readable, and a byte
  read that took part of a message leaves its rest as a message). A rest is
  held by the file object, so a reading end transferred to another process
  does not carry it (a recorded difference). A message is at most the
  sender's socket buffer (`SO_SNDBUF` is set to the largest the host allows,
  `net.core.wmem_max`); a larger write fails with
  `STATUS_INVALID_PARAMETER` (default, a recorded difference: Windows takes
  any size). Byte mode stays a plain stream (`SOCK_STREAM`), never
  `SOCK_SEQPACKET`.
- **Quotas** are reported as asked (observed 0 to 1,000,000); the sockets'
  buffers are not shrunk to them (a recorded difference: a write larger than
  the quota pends on Windows until read, observed for a 10,000-byte
  message, and completes into the socket buffer here when it fits).
- **Reads of a message pipe and zero-length reads** never use a ring read
  (a short read would cut a record): the reactor arms a `POLL_ADD` and then
  calls the NT layer's nonblocking read of the file object on its thread,
  without the NT-layer lock; `EAGAIN` re-arms the poll (amends D257's "which
  requests use it"). A connect request (`FSCTL_PIPE_LISTEN`) is a third
  request kind with no data, which the same poll path completes.

## Namespace reach (amends D223 and D273, for named pipes only)

A named pipe is machine-wide on Windows. In minwine its reach is the prefix:
every process running in one prefix (a family or independent roots) finds
the same names, through the files above, without any process answering
lookups for another (D273's rule holds). Two prefixes never share a name.
Tested by two independent NT layers on one prefix and by a name absent from
another prefix; claimed for nothing wider. Events, mutexes, semaphores and
the other named objects keep D273's reach.

## Names and instances (CreateNamedPipeW, NtCreateNamedPipeFile)

- `CreateNamedPipeW` takes `\\.\pipe\<name>` (prefix case-insensitive,
  observed `\\.\PIPE\`); forward slashes are separators and `\\?\pipe\`
  works (observed); a backslash inside the name is part of the name
  (observed). Empty name: `ERROR_INVALID_NAME` 123
  (`STATUS_OBJECT_NAME_INVALID`); `\\.\pipex` 2; another device
  (`\\.\foo\x`) 3; a relative name 123 (observed). A whole string of 256 or
  257 characters works, 260 and longer is `ERROR_PATH_NOT_FOUND` 3
  (observed; 258 and 259 are accepted, default). Remote names
  (`\\server\pipe\`) are `ERROR_BAD_NETPATH` 53 (default; not supported).
- `nMaxInstances` 1 to 255 (255 is unlimited) and reported as given; 0 or
  above 255 is 87; open mode with neither direction, unknown bits, and a
  byte type with message read mode are 87 (observed).
- The first instance fixes the pipe's type, configuration and maximum; a
  later instance whose access asks a different configuration is
  `ERROR_ACCESS_DENIED` 5, one with another type, maximum or sizes is
  accepted (observed; it takes the pipe's type and maximum, default);
  `FILE_FLAG_FIRST_PIPE_INSTANCE` with an instance alive is 5 (observed,
  `STATUS_ACCESS_DENIED`); one instance too many is `ERROR_PIPE_BUSY` 231
  (`STATUS_INSTANCE_NOT_AVAILABLE`, observed). A later instance succeeds
  with `ERROR_ALREADY_EXISTS` 183 as last error (observed): the NT call
  reports `FILE_OPENED`, the first `FILE_CREATED`.
- The server's access is `GENERIC_READ` for inbound, `GENERIC_WRITE` for
  outbound, both for duplex, plus `SYNCHRONIZE` and the `WRITE_DAC`,
  `WRITE_OWNER` and `ACCESS_SYSTEM_SECURITY` bits of the open mode
  (documented); so an outbound server cannot query the pipe information
  classes (observed `STATUS_ACCESS_DENIED`) and an inbound server cannot
  write (observed 5).
- `FilePipeLocalInformation`: type, configuration (0 inbound, 1 outbound, 2
  duplex, observed), maximum and current instances (the locked slots),
  quotas, `ReadDataAvailable`, `WriteQuotaAvailable`, state (2 listening, 3
  connected, 1 disconnected, 4 closing, observed) and end.

## Client opens

`CreateFileW` on the name (any disposition that opens: `OPEN_EXISTING`,
`OPEN_ALWAYS` with 183, `CREATE_ALWAYS`, observed) connects to a listening
instance at once, without `ConnectNamedPipe` (observed). No instance:
`ERROR_FILE_NOT_FOUND` 2 (`STATUS_OBJECT_NAME_NOT_FOUND`); every instance
busy: `ERROR_PIPE_BUSY` 231 (`STATUS_PIPE_NOT_AVAILABLE`); a client asking
to read an inbound pipe or to write an outbound one: 5 (observed). Two
clients racing for the last instance: exactly one wins and the other gets
231 (observed 50 of 50). `\Device\NamedPipe\<name>` opens the same way
(observed). A client starts in byte read mode (observed).

## Connect, disconnect, close (FSCTL_PIPE_LISTEN, FSCTL_PIPE_DISCONNECT)

All observed unless marked:

- `ConnectNamedPipe` on a listening instance waits for a client: overlapped
  it pends (a second call while one pends pends too) and completes with
  success, 0; blocking it returns TRUE when a client arrives. A client
  already connected: `ERROR_PIPE_CONNECTED` 535; a client that came and
  closed: `ERROR_NO_DATA` 232 (`STATUS_PIPE_CLOSING`), its written bytes
  still readable, then 109. `PIPE_NOWAIT`: `ERROR_PIPE_LISTENING` 536 with no
  client. A client handle: `ERROR_INVALID_FUNCTION` 1 (`STATUS_ILLEGAL_FUNCTION`),
  also for `DisconnectNamedPipe`.
- Cancel (`CancelIoEx`, `CancelIo`) of a pending connect: 995; the instance
  stays listening and a client can connect. The server handle's close: the
  pending connect ends `STATUS_PIPE_BROKEN`.
- A listening instance: read and write `ERROR_PIPE_LISTENING` 536, peek
  `ERROR_BAD_PIPE` 230 (`STATUS_INVALID_PIPE_STATE`); `DisconnectNamedPipe`
  succeeds and leaves it disconnected (state 1): clients then get 231 and
  `WaitNamedPipeW` times out, until `ConnectNamedPipe` listens again.
- `DisconnectNamedPipe` of a connected instance discards queued data; a
  pending read on either end ends `ERROR_PIPE_NOT_CONNECTED` 233
  (`STATUS_PIPE_DISCONNECTED`), and every later read, write and peek of the
  client, and of the server until it listens again, is 233; a second
  disconnect is 233; the client's local information query fails
  `STATUS_PIPE_DISCONNECTED`. minwine tells a disconnect from a close by the
  slot record (the generation the server disconnected), read by the client
  when its socket reaches its end.
- The client closes: server read and peek 109, write 232, state 4,
  `ConnectNamedPipe` 232. The server closes a connected instance: the
  client's reads give 109 after the queued data and writes 232 (default,
  as D282's anonymous ends; r1 did not observe it).

## Message mode (observed)

Each read returns one message; a message longer than the buffer returns
`ERROR_MORE_DATA` 234 (`STATUS_BUFFER_OVERFLOW`) with the buffer filled, the
rest left as the rest of that message (an overlapped ReadFile returns FALSE
234 with `lpNumberOfBytesRead` 0 and `InternalHigh` the count); a zero-length
message is read as success 0. PeekNamedPipe gives the total of the queued
message bytes as available and the bytes left of the first message after
those peeked. Byte read mode on a message pipe reads across messages (two
messages of 3 and 5 bytes read as 8), and switching back reads the rest of a
partly read message as a message. Message read mode on a byte pipe is 87 at
both ends. A collection count or timeout on a local pipe is 87, and so is
`GetNamedPipeHandleStateW` asked for them; the user name is answered on the
server end (`ERROR_INVALID_FUNCTION` 1 on a client).

## The client calls (kernelbase)

- `WaitNamedPipeW` sends `FSCTL_PIPE_WAIT` to `\Device\NamedPipe\` and waits
  outside the NT-layer lock, polling the slot records every 2 ms (default):
  no such pipe 2 at once; a listening instance TRUE at once; busy, 121
  (`STATUS_IO_TIMEOUT`) after the timeout (observed 297 ms for 300, 47 ms for
  `NMPWAIT_USE_DEFAULT_WAIT` with the default timeout 0, documented as
  50 ms, 390 ms for a default of 400; `NMPWAIT_NOWAIT` is 1 ms). A name that
  is not `\\.\pipe\...`: `ERROR_BAD_PATHNAME` 161
  (`STATUS_OBJECT_PATH_SYNTAX_BAD`).
- `TransactNamedPipe` is a write and a read on the handle, after checks:
  a byte pipe or byte read mode `ERROR_BAD_PIPE` 230
  (`STATUS_INVALID_PIPE_STATE`), unread data `ERROR_PIPE_BUSY` 231
  (`STATUS_PIPE_BUSY`); the reply as a ReadFile (234 with the count for a
  short buffer; overlapped, pending until the reply). `FSCTL_PIPE_TRANSCEIVE`
  itself stays `STATUS_NOT_IMPLEMENTED` (default).
- `CallNamedPipeW` opens (a busy pipe: `WaitNamedPipeW` with the timeout,
  then one more open, whose error it returns: 231 after the timeout,
  observed), sets message read mode (a byte pipe: 87), transacts, closes.
- `GetNamedPipeInfo`, `GetNamedPipeHandleStateW` (now exported; its ledger
  row stays POST for promotion), `SetNamedPipeHandleState` (read mode on a
  message pipe, `PIPE_NOWAIT`) work on named ends as on anonymous ones.

## Transfer (amends D282's record kind 12)

A named client end transfers as kind 12 with flags bit 2 (a socket end), bit
3 (message type) and bit 4 (message read mode); the descriptor crosses with
`SCM_RIGHTS` as before. In the child it keeps its type and mode; a
disconnect then reads as a close (109; a recorded difference). A named
server end, and a named pipe end with a pending message rest, end the export
with `STATUS_NOT_SUPPORTED` (D276 point 1).

## Not decided here, and limits

`FSCTL_PIPE_TRANSCEIVE`, `FSCTL_PIPE_IMPERSONATE` and the other control
codes (Task 17 owns `NtFsControlFile`'s other codes);
`GetNamedPipeClientProcessId` and the session-id calls (not exported);
remote pipes; security descriptors on pipes; the creation mutex is a
nonblocking lock retried for at most 1 s under the NT-layer lock (it is
held for a few system calls only).

**Rules out:** a pipe socket outside the prefix; a name lookup answered by
another process; message mode over a byte stream; a zero-length pipe read
that completes before data, a message or the end; blocking a pipe connect
or read under the NT-layer lock.
