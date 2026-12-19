# D985. Every read and write of a regular file moves the caller's whole length, in rounds of 64 MiB (amends D312, D392, D983)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

An `NtReadFile` or `NtWriteFile` of a regular file moves the whole length
the caller asked for, whatever path runs it: with an event, an APC
routine, a `Key` or a completion port, on a synchronous or an asynchronous
(overlapped) file object, through the gateway's synchronous transfer
(D312), the blocking executor on the calling thread, or the io_uring
reactor (D257). `Limits::max_io_len` (64 MiB) is only the size of one
round, never a limit a program sees. D983 did this for the synchronous
read alone; this entry closes the rest of its "Open" list.

The rounds:
- **One round staged per request.** A request reserves one round of
  staging (`RequestLimits::round`, set by the gateway to `max_io_len`),
  never its whole length. A write's decode copies in its first round only;
  each later round is read from the guest buffer when it starts.
- **Reads.** Each round that is not the last is copied into the guest
  buffer at its offset before the next round starts. The last round comes
  back as the completion's staging and is published at
  `buffer + Information - its length`, with the status block, event, APC,
  completion packet and file-object signal, once (D255, D263).
- **Writes.** Each round is written from the file position (or the offset)
  the round before left; an append-only handle appends its first round and
  continues from where it ended.
- **Calling-thread paths** (D312's transfer, `Work::Direct`, the blocking
  executor) copy each round with the guest memory the call came with.
  **Reactor rounds** copy through the gateway (`transfer_round`) under the
  NT layer's lock, and only while the request is still submitted, its
  registry open and its thread served; otherwise the request ends with
  `STATUS_THREAD_IS_TERMINATING`, as a gone gateway does.
- **End of file** after earlier rounds is `STATUS_SUCCESS` with what they
  read (D983).
- **A guest buffer that faults in a later round** ends the call with
  `STATUS_ACCESS_VIOLATION`. A synchronous call writes no status block (as
  D983); a pended request publishes `STATUS_ACCESS_VIOLATION` with
  Information 0 and notifies once. The rounds already done stay done: a
  write's bytes stay in the file, a read's bytes stay in the buffer.
- **Cancellation between rounds** (`CancelIoEx`, `NtCancelIoFile`, a round
  the kernel ends with `ECANCELED`) completes the request
  `STATUS_CANCELLED` with Information = the bytes moved by the rounds
  before it. This is the reactor's existing rule for a cancelled request
  that moved data. A transfer on the calling thread (the synchronous
  transfer, the blocking executor) is not cancellable between its rounds,
  as it was not cancellable within its one round before.

What stays as it was:
- **Pipes, sockets, consoles, devices, HID collections, the TPM and
  directories** keep their own semantics. Only a regular file runs in
  rounds: a `File` object that is not a pipe end, HID collection, TPM or
  directory, and whose host descriptor is a regular file (a host pipe or
  device is a stream to the reactor). Their reads are still shortened to
  one round (a short read is their normal answer), and a write longer than
  one round is still `STATUS_INVALID_PARAMETER` at preparation. The null
  device (`\Device\Null`) is not a file object and keeps its own rule.
- **D392's cached read** is tried only for a read of at most one round; a
  longer asynchronous read goes to the reactor.
- **D312's synchronous transfer** now takes writes of any length too:
  `decode_transfer` no longer refuses a write longer than one round.

## Why

The user asked on 2026-12-19, after D983, whether asynchronous reads and
writes, and synchronous writes, had the same 64 MiB limit, and asked for
it to be fixed: a limit Windows does not have is a future failure for any
game that streams a large asset in one overlapped read or saves one large
file in one write. D983's "Open" list named exactly these paths.

Windows' behaviour:
- **Inferred from the documentation, not observed natively.** `ReadFile`
  and `WriteFile` complete when the requested number of bytes is moved or
  an error occurs; nothing in `NtReadFile`/`NtWriteFile` limits the length
  below `ULONG`. A short read of a file means its end.
- **Observed under Wine 11.23** (the oracle, D1): the case `m11_bigwrite`,
  whose golden is Wine's, moves every byte: an 80 MiB + 123 byte
  synchronous `WriteFile`, overlapped reads of it with an event, with
  `ReadFileEx` (one routine call) and through a completion port (one
  packet), and a 70 MiB overlapped `WriteFile`.
- **Inferred, not observed:** what Windows reports for a request cancelled
  or faulting between rounds. Windows has no rounds: a file system driver
  locks the whole user buffer (an MDL) before the transfer, so a bad
  buffer fails before any byte moves, and cancellation of a cached file
  read is rarely possible. minwine's answers (`STATUS_CANCELLED` with the
  bytes moved; `STATUS_ACCESS_VIOLATION` with the earlier rounds done) are
  its own and are not in any golden.

## Consequences

- `NtRequest::WriteFile` carries the guest `buffer` and the whole
  `length`; `data` is the first round. `decode_write_file` returns
  `STATUS_ACCESS_VIOLATION` for a buffer that is null with a length, or
  wraps, instead of `STATUS_INVALID_PARAMETER` for a long write.
  `decode_read_file` keeps the whole length.
- `pending::Operation::Write` carries `length`; `pending::Job` carries
  `round` and `buffer`; a request records whether its staging is the tail
  of the read.
- `Target::read_write` runs the rounds for the blocking executor and
  `Work::Direct`; `FastIo::write` for the gateway's transfer.
- The reactor's `Entry` keeps `base`, `round` and `buffer`; a round that
  fills its buffer moves it to or from the guest (`Sink::round_out`,
  `round_in`) and issues the next.
- Byte-range locks (D288) are checked per round on the calling-thread
  paths (as D983) and over the whole range at preparation for the
  reactor. A lock taken by another handle between two rounds stops the
  calling-thread transfer at that round with `STATUS_FILE_LOCK_CONFLICT`
  after the earlier rounds; Windows checks the whole range once. Inferred
  to be rare enough to leave.
- Tests: `crates/runtime/src/io/tests/rounds.rs` (8-byte rounds on a real
  ring: event, APC, completion port, cancel, fault, the blocking executor,
  a pipe), the gateway's `a_write_longer_than_a_round_writes_every_byte`,
  the NT layer's
  `a_transfer_longer_than_a_round_reaches_the_executor_whole_and_publishes_its_last_round`,
  and the conformance case `m11_bigwrite`.

## Cost

A transfer of at most one round runs as before: the round checks are one
comparison, and the regular-file test (a host `fstat`) runs only for a
transfer longer than one round. Measured with `cargo xtask bench --engines
minwine --samples 10`, three interleaved runs of 07ec3ebc and of this
change, mean ns per operation (before / after):
`file-read-write` 815.6 / 805.0, `file-read-4k` 222.2 / 220.2,
`file-read-4k-overlapped` 493.7 / 492.1, `file-read-1m` 14,228 / 14,262.
All within each run's spread. Runs under `target/bench/07ec3ebc37a2/` and
`target/bench/07ec3ebc37a2-dirty/` on cachyos-pc (not published).

## Rules out

- Staging the whole transfer, or raising the bound: a 4 GiB overlapped
  read would stage 4 GiB.
- Looping on short counts in kernelbase or ntdll, for the reasons D983
  gives.
- Rounds for pipes, sockets and consoles, where a short read is the
  answer and a long write has its own quota rules.
