# D286. M9 Task 15 fix: the message sender word and the flow block layout (amends D285)

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Between processes that share a message pipe end, one writer at
a time sends a message's records, for every message, through a word in the
flow block (compare-and-swap of 0 to the writer's host process id), not
through an open-file-description lock byte taken only for messages longer
than 65,536 bytes as D285 said. The rest of D285 stands, with the layout and
the three details below.

**Why.** Writing the code showed D285's lock rule leaves a hole: a
one-record message (`M`) from a second process, which took no lock, could be
sent between two records of a long message, and the reader would then end
the long message early (D285's "a record other than `C` or `A` while a
message is incomplete ends it"). Every message write must therefore take
the same exclusion. An OFD lock costs two `fcntl` calls per message, on the
fast path of every message (D285's fast path is atomics and the `send`); a
shared word costs one compare-and-swap and one store.

**The sender word.** Each direction of a flow block has a `sender` word: 0,
or the host process id of the writer sending a message's records. A message
write takes it before it takes its place in `sent` and releases it when its
last record is in the socket (or it stops: a cancel, a failure). Within one
process the order stays D285's (a synchronous end's I/O mutex, the
reactor's order of an asynchronous end's writes), so the word only excludes
other processes. A writer that finds the word taken retries every 1 ms; once
it has waited 1 s it checks that the holder still exists (`/proc/<pid>`) and
takes over the word of a process that died while sending. Byte pipes take
no word (a stream's writes are not records).

**The flow block layout** (replaces D285's 64-byte block and 32 KiB file):
128 bytes per slot at offset 16,384 + 128 × slot of the pipe's `lock` file,
which is extended to 49,152 bytes under the creation mutex: the generation
(`u32`) at 0; then per direction (0 at 8, 1 at 56), 48 bytes: `sent` and
`consumed` (`u64`), `seq`, `waiters`, the fragment serial, the cut serial
and `sender` (`u32`). A reset (the server's listen) zeroes them all, bumps
`seq` and wakes its waiters, then writes the generation.

**Three details the code settles.**

1. Every read of a named end, not only a message pipe's, completes on
   readiness through the NT layer (D284's `POLL_ADD` path), so the bytes it
   delivers are counted in `consumed`; a ring read would bypass the count.
   A read that finds data queued completes before its call returns (the
   readiness check D284 made for zero-length and message reads), as Windows
   does; this ends D284's "a nonzero overlapped read of a pipe with data
   queued still goes through the ring" for named ends (anonymous ends keep
   it).
2. An overlapped write that pended and whose reader goes before the reactor
   took it ends `STATUS_PIPE_BROKEN`, as one already sending does (D283's
   rule for a request that had begun); only the check before the call
   returns gives `STATUS_PIPE_CLOSING`.
3. The bytes of an overlapped write become visible to the reader when the
   reactor takes the request, a few microseconds after `WriteFile` returned
   pending, not before it returns as on Windows (a recorded difference; the
   `m9_pipes` fixture peeks after a 100 ms wait).

It amends D284 too, by header, for detail 1. Rests on D285, D284, D283, D272 (shared memory), D257 (the reactor).
