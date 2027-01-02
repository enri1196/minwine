# D914. M11: ws2_32 WSARecv and WSASend, with overlapped completion by a worker thread

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1441, D1453, D1657
- **Superseded by:** —

ws2_32 exports `WSARecv` (ordinal 91), `WSASend` (96) and
`WSAGetOverlappedResult` (68), with overlapped calls. A call without a
`WSAOVERLAPPED` is `recv` or `send` over its `WSABUF` array, through the
same `MinwineSocket` RECV and SEND as D749. An overlapped call first tries
its operation without waiting, through a new minwine-private flag
`msg::DONTWAIT` (`0x8000_0000`) in the RECV and SEND headers: the host
treats that one attempt as on a non-blocking socket. Done, the call
completes at once; would it block, the call answers `WSA_IO_PENDING` and a
worker thread of ws2_32 (one `CreateThread` per pending operation) takes
it: it waits for the socket's readiness with `op::POLL` (no timeout), tries
again with `DONTWAIT`, and completes it. This amends D749, which left
overlapped I/O out and named D255's pending path as the later way.

msquic.dll, which Clair Obscur ships, imports `WSARecv` and `WSASend`
(its import table, the input of Clair Obscur's missing-import list). The
user's brief for Clair Obscur's missing imports
(2026-12-16) asked for them with Windows semantics, overlapped I/O
included.

## What a call does

- **Buffers.** The `WSABUF` array (`{ULONG len; CHAR *buf}`, 16 bytes on
  x64) is copied at the call: Learn lets it live on the caller's stack. A
  send gathers its bytes at the call. A receive reads into one staging
  buffer of the total length (at most `MAX_TRANSFER`, 1 MiB) and spreads
  the bytes over the buffers in order when it ends.
- **Flags.** `WSARecv`'s `*lpFlags` takes `MSG_PEEK`, `MSG_OOB`,
  `MSG_WAITALL` and `MSG_PUSH_IMMEDIATE` (ignored, a hint); `WSASend`'s
  `dwFlags` takes `MSG_OOB` and `MSG_DONTROUTE`. Anything else, and
  `MSG_PARTIAL` on a send (TCP and UDP are not message-oriented), is
  `WSAEOPNOTSUPP`. A completed `WSARecv` writes `*lpFlags` 0.
- **Arguments.** `dwBufferCount` 0 is `WSAEINVAL`; a NULL array, a NULL
  `lpFlags`, a buffer with a length and no address, and a NULL byte count
  on a non-overlapped call are `WSAEFAULT`. Without a `WSAOVERLAPPED` the
  completion routine is ignored (Learn).
- **Non-overlapped.** Blocking or not as the socket is: a non-blocking
  socket with nothing to do answers `WSAEWOULDBLOCK`. A non-blocking
  stream send may take part of the data, as `send` does (D749 item 3). A
  datagram longer than the buffers fills them and answers `WSAEMSGSIZE`
  with the count written.
- **Overlapped, completed in the call.** The call returns 0 and writes the
  byte count; the `WSAOVERLAPPED` gets `InternalHigh` (the bytes) and then
  `Internal` (the status, a release store, D263's order); then the
  completion routine is queued, or else `hEvent` is set. A truncated
  datagram completes too and also answers `WSAEMSGSIZE`. Any other error
  in the call completes nothing and is the call's answer (Learn).
- **Overlapped, pending.** `Internal` is `STATUS_PENDING`, `InternalHigh`
  0, and the call answers `SOCKET_ERROR` with `WSA_IO_PENDING`. Without a
  routine, `hEvent` is reset first. A stream `MSG_WAITALL` receive keeps
  going until its buffers are full or the peer ends the stream. A
  zero-length stream receive completes when data can be read, consuming
  none.
- **Completion routine.** Queued with `QueueUserAPC` to the issuing thread
  (a handle duplicated at the call), it runs at that thread's next
  alertable wait as `routine(dwError, cbTransferred, lpOverlapped, 0)`.
- **A closed socket.** `closesocket` ends a pending operation (POLL's
  CLOSED or NVAL readiness): `Internal` is `STATUS_CANCELLED` and the
  routine's error, or `WSAGetOverlappedResult`'s, is
  `WSA_OPERATION_ABORTED` (995).
- **`WSAGetOverlappedResult`.** Reads `Internal`. Still pending: with
  `fWait` FALSE it is `WSA_IO_INCOMPLETE`; with `fWait` it waits on
  `hEvent` (`WSA_INVALID_PARAMETER` without one). Then `*lpcbTransfer` is
  `InternalHigh`, `*lpdwFlags` 0, and the result TRUE, or FALSE with the
  operation's Winsock error. A Winsock error is stored in `Internal` as
  D749's `0xE057_0000 | e`, which this function maps back.

## Observed and inferred

- **Observed:** the ordinals, from Windows' own export table
  (`docs/m9-evidence/task46-winsock/exports-26100.9818.txt`, lines 72, 95
  and 100). No native run of `m11_wsa_overlapped` yet.
- **From Learn's pages:** the return values, `WSA_IO_PENDING`,
  `WSA_IO_INCOMPLETE`, the routine's arguments and that it runs in an
  alertable wait of the issuing thread, the routine ignored without an
  overlapped structure, `MSG_PARTIAL` refused for TCP/UDP sends.
- **Inferred, not observed:** `WSAEINVAL` for a zero count; `WSAEFAULT`
  for a NULL `lpFlags`; `WSAEOPNOTSUPP` for unknown flags; the event reset
  at issue; the truncated-datagram completion; the zero-length receive's
  wait; the `Internal` value after `closesocket` (`STATUS_CANCELLED`, which
  the case prints as an `observe` line); `WSA_INVALID_PARAMETER` for
  `fWait` without an event.

## Limits (fail visibly or recorded)

- **No completion ports.** Associating a socket with a port still fails
  (D749 §1, `STATUS_OBJECT_TYPE_MISMATCH`); a program that waits on a port
  for socket completions sees the association fail, not a silent hang.
- **`CancelIo`/`CancelIoEx`** do not reach a worker's operation; only
  `closesocket` ends it.
- **kernelbase's `GetOverlappedResult`** on a socket's `WSAOVERLAPPED`
  maps a Winsock error status (`0xE057_xxxx`) through
  `RtlNtStatusToDosError`, not to the Winsock code. Successes and pending
  states read right.
- **One thread per pending operation.** Fine for msquic's few sockets; a
  server with thousands of pending receives would want D255's host-side
  pending path.
- **A handle reused after `closesocket`.** A worker between its readiness
  and its next attempt could act on a new object given the same handle
  value; the window is narrow and the attempt never waits.

## What this rules out

No fake completion: an operation that cannot finish stays pending until
the socket is ready or closed. `DONTWAIT` is minwine's own bit and never
reaches the host's `send`/`recv` flags.
