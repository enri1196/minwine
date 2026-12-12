# D282. M9 Task 15 step 1: anonymous pipes and child pipe traffic

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** D283, D284, D361, D833
- **Superseded by:** —

**Decision.** An anonymous pipe is two file objects, one per end, made the way
Windows' `CreatePipe` makes them: the read end is the server end of an unnamed
pipe instance that `NtCreateNamedPipeFile` creates relative to a handle to
`\Device\NamedPipe\`, and the write end is the client end that an
`NtOpenFile` with an empty name relative to the read end opens. On the host
each instance is one Linux pipe (`pipe2(O_CLOEXEC)`), each end one of its two
open file descriptions. A pipe end is an ordinary `Object::File` with pipe
state, so duplication, waits, the Task 10 reactor, completion ports and the
Task 13 inheritance work on it as on a file. Every value this entry calls
"observed" comes from the native probe run `43416024254` (windows-2025,
Windows Server 2025 Datacenter 10.0.26100.33674, built from `41907d7`,
evidence `docs/m9-evidence/task15-s1-r1-windows/`); the rest follows
Microsoft's documentation or is a default marked as such.

Task 15 has four steps; this is the first. Named pipes (`CreateNamedPipeW`,
`ConnectNamedPipe`, `DisconnectNamedPipe`, `WaitNamedPipeW`,
`CallNamedPipeW`, `TransactNamedPipe`, message mode, duplex instances) are
step 2; cross-process byte-range locks are step 3; cross-process share modes
and delete-on-close are step 4. Until then those calls keep their current
status (not exported, `STATUS_NOT_IMPLEMENTED` or `ERROR_CALL_NOT_IMPLEMENTED`).

## Objects and the NT surface

- **`\Device\NamedPipe\`** (and `\Device\NamedPipe`) opens with
  `NtOpenFile`/`NtCreateFile` as a pipe-root object (type `File`, device
  `FILE_DEVICE_NAMED_PIPE`), stateless like `\Device\Null`; reads and writes
  on it are `STATUS_INVALID_DEVICE_REQUEST`. Any longer name under it (a named
  pipe) keeps today's result until step 2. A pipe-root handle is not
  transferable: an inheritable one fails a child creation (D276 point 1).
- **`NtCreateNamedPipeFile`** (new syscall, appended) with `RootDirectory` a
  pipe-root handle and an empty name creates an anonymous instance and returns
  its server end (`FILE_CREATED`). Accepted: `NamedPipeType` 0 (byte),
  `ReadMode` 0 (byte), `CompletionMode` 0 (queue) or 1 (complete operation,
  `PIPE_NOWAIT`), `MaximumInstances` 1 to 254 or `0xFFFFFFFF` (reported as
  given; an anonymous instance has one), `CreateDisposition` `FILE_CREATE`,
  the synchronous and write-through options; the quotas and the default
  timeout pointer (unused without named-pipe waits). Message type or message
  read mode is `STATUS_NOT_SUPPORTED` until step 2; any other disposition,
  option, type or mode value is `STATUS_INVALID_PARAMETER` (default: the
  probe's variant table did not run, see below). A non-empty name, or a
  root that is not a pipe-root handle, is `STATUS_NOT_IMPLEMENTED` (named
  pipes, step 2).
- **Direction.** A Linux pipe has one direction. The server end's access
  chooses it: without `FILE_WRITE_DATA` the server reads (the `CreatePipe`
  case); with `FILE_WRITE_DATA` and without `FILE_READ_DATA` the server
  writes; with both it is a duplex instance, `STATUS_NOT_SUPPORTED` until step
  2 (a socket pair). The client open (`NtOpenFile`/`NtCreateFile` with the
  server end as `RootDirectory` and an empty name) takes the other end; asking
  it for the data right of the server's direction is `STATUS_NOT_SUPPORTED`
  (Windows' instance is duplex; a recorded difference). A second client open
  is `STATUS_PIPE_NOT_AVAILABLE` (default). A client end that is never opened
  is dropped with the server end.
- **Access** (observed): `CreatePipe`'s read end has `0x120189`
  (`GENERIC_READ | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE`), its write end
  `0x120196` (`GENERIC_WRITE | FILE_READ_ATTRIBUTES | SYNCHRONIZE`); both
  carry `OBJ_INHERIT` with `bInheritHandle`. kernelbase passes exactly these.
- **`FileObject`** gains its pipe state: the end (server or client), the
  instance's inbound and outbound quotas and maximum instances, the direction,
  and (server only) the unopened client descriptor. Each end has its own I/O
  mutex: the per-inode mutex of `IoLocks` would join both ends (one pipefs
  inode), so a blocked read would hold up the writer.

## The Linux mapping

- **Creation.** `sys::pipe` (new, safe over the pinned `rustix` 1.1.6, whose
  `pipe` feature is enabled; no new crate): `pipe2(O_CLOEXEC)`, both ends
  blocking. `O_NONBLOCK` is not used for the reactor: io_uring arms its own
  poll for a blocking pipe descriptor (Task 10's pipe tests run on blocking
  pipes), so one open file description keeps one meaning for every holder.
- **Buffer.** `nSize` 0 is 4096 (observed: both quotas 4096). The instance's
  quotas are reported as asked (default; nonzero sizes were not observed, see
  below). The Linux buffer is set with `F_SETPIPE_SZ` to the quota rounded up
  to at least 4096 (the kernel rounds further to a power-of-two number of
  pages); a size above `/proc/sys/fs/pipe-max-size` that the kernel refuses
  keeps the default buffer. Blocking writes larger than the buffer complete as
  the reader drains, as on Windows.
- **End of file** (observed): with the writer gone, buffered bytes are read
  first, then a read (zero-length included) fails `STATUS_PIPE_BROKEN`
  (`ERROR_BROKEN_PIPE`, 109) and its `IO_STATUS_BLOCK` is not written. Linux's
  `read` of 0 becomes that status; the reactor's `STATUS_END_OF_FILE` for a
  stream read is translated the same way for a pipe end.
- **Write with no reader** (observed): `STATUS_PIPE_CLOSING` (0xC00000B1,
  `ERROR_NO_DATA`, 232), for a zero-length write too and with data still
  queued; the `IO_STATUS_BLOCK` is not written. `EPIPE` becomes that status
  (for a pipe end only; other files keep `STATUS_PIPE_BROKEN`).
- **`SIGPIPE`** stays ignored process-wide: Rust's runtime ignores it before
  `main`, and `sys::terminal::initialize`, which both entries (`minwine run`
  and `minwine-child`) call before any guest code, sets `SIG_IGN` explicitly.
  A write with no reader returns `EPIPE` and never kills the runtime; a
  `sys::pipe` test checks the disposition.
- **Byte reads.** A read returns what one host read gives (observed: 100 asked,
  5 queued, 5 read). Explicit offsets are ignored on a pipe (observed for a
  synchronous end); an asynchronous pipe end needs no `ByteOffset` (the I/O
  manager requires one only for a file that is not a pipe, default to be
  observed in r2).
- **Zero length.** A zero-length write with a reader succeeds with 0
  (observed). A zero-length read completes at once: `STATUS_PIPE_BROKEN` with
  no writer (observed), `STATUS_PIPE_EMPTY` in nonblocking mode with nothing
  queued (observed), else success with 0 (default: Windows' blocking case was
  not probed, since it could block).

## Nonblocking mode and the information classes (observed)

- `SetNamedPipeHandleState(PIPE_NOWAIT)` reaches `NtSetInformationFile`
  (`FilePipeInformation`, completion mode 1); it sets `O_NONBLOCK` on the end's
  open file description, which every duplicate and inherited copy shares, as
  they share the Windows file object. `PIPE_WAIT` clears it. Message read
  mode, a collection count or timeout (local pipe), and unknown mode bits are
  `STATUS_INVALID_PARAMETER` (87). A nonblocking read with nothing queued is
  `STATUS_PIPE_EMPTY` (0xC00000D9, 232). A nonblocking write that does not fit
  in the free quota writes nothing and succeeds with 0 (observed for a 65,536
  byte write into an empty 4,096-byte pipe; the partly free case is a default
  to be observed in r2); one that fits is written whole. A nonblocking end's
  requests run on the blocking executor, never pend: Windows completes them at
  once.
- `FilePipeInformation` (23): read mode 0, completion mode 0 or 1.
- `FilePipeLocalInformation` (24, 40 bytes, shorter `STATUS_INFO_LENGTH_MISMATCH`):
  type 0, configuration 2 (full duplex), maximum instances, current instances
  1, inbound and outbound quota, `ReadDataAvailable` (the read end's queued
  bytes, `FIONREAD`; 0 on the write end), `WriteQuotaAvailable` (the write
  end: quota minus queued bytes; the read end: its outbound quota, unused),
  state 3 (connected) or 4 (closing: the other end is gone), end 1 (server)
  or 0 (client).
- `FilePipeRemoteInformation` (25): `STATUS_INVALID_PARAMETER`.
- On a pipe end, the other classes (observed): standard (allocation size =
  inbound + outbound quota, end of file = the end's `ReadDataAvailable`
  (default for a non-empty pipe), one link, delete pending TRUE, not a
  directory), name (success, empty), position 0, mode, access, basic (zero
  times, `FILE_ATTRIBUTE_NORMAL`), internal `STATUS_INVALID_INFO_CLASS`; any
  other class `STATUS_NOT_IMPLEMENTED` (fail visibly). Classes 23 to 25 on a
  file that is not a pipe end are `STATUS_INVALID_PARAMETER` (observed for
  24). Redirected standard streams that are host pipes are not pipe objects
  until the console object (Task 40).
- Volume device information gives `FILE_DEVICE_NAMED_PIPE`, so `GetFileType`
  is `FILE_TYPE_PIPE` (observed 3).

## Peek

`PeekNamedPipe` uses `NtFsControlFile(FSCTL_PIPE_PEEK)`, as on Windows. Only
that control code is implemented here; `NtFsControlFile` (new syscall,
appended) answers every other code `STATUS_NOT_IMPLEMENTED`, and its ledger
row stays Task 17's (sparse files) with its status `partial`. The output is
`FILE_PIPE_PEEK_BUFFER` (state, `ReadDataAvailable`, number of messages 0,
message length 0, then the data); fewer than 16 bytes is
`STATUS_BUFFER_TOO_SMALL` (default, r2 observes). The data is copied without
being consumed with `tee(2)` into a scratch pipe; more data than room is
`STATUS_BUFFER_OVERFLOW` with the room filled, which `PeekNamedPipe` treats as
success (observed: 3 of 5 read, `lpBytesLeftThisMessage` is the message length
0 minus the bytes read, 4294967293). The write end is
`STATUS_ACCESS_DENIED` (observed 5); an empty pipe with no writer
`STATUS_PIPE_BROKEN` (observed 109); a file that is not a pipe
`STATUS_INVALID_DEVICE_REQUEST` (observed 1). An event or APC routine on this
call is `STATUS_NOT_IMPLEMENTED`: it completes at once. Peek never blocks, so it
runs under the NT-layer lock.

## Synchronous and asynchronous I/O (extends D257, D260)

- A synchronous pipe end's read or write runs on the blocking executor on the
  calling thread, outside the NT-layer lock (D95), serialized by that end's
  own I/O mutex, as Windows serializes synchronous I/O on a file object. A
  blocked synchronous read cannot be cancelled (D258's existing limit).
- An asynchronous pipe end (no `FILE_SYNCHRONOUS_IO_*`) uses the reactor as any
  asynchronous file object (D257's "which requests use it" now includes pipe
  ends, with no offset required): a read pends until data, completes with what
  one read returned, and a cancel has its own completion (D255, D258, D263's
  IOSB order unchanged). The NT layer translates the result for a pipe end at
  completion: `STATUS_END_OF_FILE` with no bytes is `STATUS_PIPE_BROKEN`, and a
  write's `STATUS_PIPE_BROKEN` (from `EPIPE`) is `STATUS_PIPE_CLOSING`.
- Completion-port association, `FILE_SKIP_*` and the D269 rules apply
  unchanged.

## Inheritance and custody (amends D271's record table)

- A pipe end is transferable: record kind 12 (pipe end), payload: descriptor
  index `u32`; opened access, share access, mode `u32`; flags `u32` (bit 1
  asynchronous); end `u32` (0 client, 1 server); direction `u32` (0 the server
  reads, 1 the server writes); inbound quota, outbound quota, maximum instances
  `u32`; the asynchronous end's event (slot, generation, present flag) as for
  kind 1. The descriptor crosses with `SCM_RIGHTS`, so parent and child hold
  one open file description: a write in one process is read in the other, and
  the nonblocking flag is shared. One descriptor per object (D274). An
  unopened client descriptor is not exported.
- **Custody (D273).** The parent's duplicates for the bootstrap
  (`ChildExport::fds`) are released when the export is committed after the
  child's ack, or dropped with the export on failure; every host descriptor is
  close-on-exec and the clone3 child closes the rest (`close_range`, D278).
  After `CreateProcess` returns, the parent holds only its own handles'
  descriptors, so the reader sees end of file once the child exits and the
  parent closes its own write end. Tested: a runtime test counts the
  descriptors naming the pipe in the parent before and after a launch, and the
  `m9_childpipe` fixture would hang (its case timeout) if a duplicate survived.
- `DuplicateHandle` of a pipe end shares the file object; the end closes with
  its last handle in every process (Linux closes the description with its last
  descriptor).

## Fixtures

`m9_childpipe` (Appendix E, profiles `no-display` and `native-windows`):
the child gets its exact argv and environment and an inherited pipe (standard
handles and the handle list), the two exchange bytes and end of file, the
child exits with a status above 255 and is reaped. The pipe part of
`m9_uring` (D266) is a new fixture and case, `m9_uring_pipe`, rather than
more of `m9_uring.c`: that file's native evidence (run `43274034727`) stays
the evidence of its regular-file cases. It makes its asynchronous ends with
`NtCreateNamedPipeFile`, the only way to an asynchronous anonymous pipe.

## Still to observe natively (run r2)

The probe stopped at its deliberate `CreatePipe(NULL, ...)` call, which
faulted (0xC0000005, as a NULL out pointer does on Windows); its buffer-size,
`FSCTL_PIPE_PEEK` layout and asynchronous-pipe sections did not run. The fixed
probe runs again with the fixtures; the values marked "default" above stand
until then, and a disagreement is a new entry amending this one.

**Rules out:** a host descriptor as a handle value; a runtime-held duplicate
of a pipe end after `CreateProcess` returns; blocking pipe I/O under the
NT-layer lock; a silent success for any pipe operation not implemented here;
treating message mode as byte mode.
