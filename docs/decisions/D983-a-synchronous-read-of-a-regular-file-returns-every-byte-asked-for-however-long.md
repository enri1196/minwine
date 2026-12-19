# D983. A synchronous read of a regular file returns every byte asked for, however long the read (amends D312, D979)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D985
- **Superseded by:** —

An `NtReadFile` that the gateway runs as a synchronous transfer (D312: a
synchronous file object, no event, no APC routine, no `Key`) reads the
whole length the caller asked for, up to the end of the file. It no
longer stops at `Limits::max_io_len` (64 MiB). The read runs in rounds of
at most 64 MiB:
- each round goes straight into the guest's buffer as far as the page
  cache holds the data (D827);
- the rest of the round goes through the thread's staging;
- a round that filled its part goes on from the file position it left;
- a staged round that is not the last is copied to the guest before the
  next round begins.

A fault in that copy is the read's `STATUS_ACCESS_VIOLATION`, with no
`IO_STATUS_BLOCK` written, as for the last round's copy. The end of the
file after earlier rounds is `STATUS_SUCCESS` with what they read. A
write is still refused past 64 MiB; staging still holds at most 64 MiB
per round.

## Why

This is the cause of The Witcher 3's black main menu (D979, "Open"). The
game reads its base-game menu movie, `mainmenu.usm` (85,257,536 bytes in
`movies.bundle`), in two `ReadFile` calls: about 7.9 MB first, then the
rest in one call. minwine returned the first 64 MiB of that second read as
a success. The game got a short movie and never drew a frame of it.

What was observed:
- **Under minwine**, the movie's page-cache residency stopped at exactly
  18,328 pages, every time. That is 1,944 pages (the first read) plus
  16,384 pages (64 MiB). In two runs it was 24 + 16,384.
- **Under Wine** as the oracle (D1), the whole file was read and the movie
  played.
- **Thread churn.** The wait trace (D820) showed the game creating two
  threads every 35 ms while the menu was black: about 1,800 threads in 70
  s, against 75 in a run that played another movie.
- **With this change** (runs `fx9` and `fx10`, package `minwine-0.0.0-d983-dirty`
  built from 1ff6b497 with the change):
  - the game read all 20,815 pages of `mainmenu.usm`;
  - the menu shows its picture (frame mean 0.086, the oracle's 0.086);
  - the trace counts 76 threads.

Windows' behaviour:
- **Inferred, not observed natively.** `ReadFile`'s documentation for a
  synchronous read of a file: it returns when the requested number of
  bytes is read or an error occurs, and a short count means the end of
  the file. Nothing in `NtReadFile` limits the length below `ULONG`.
- **Observed under Wine.** Wine reads the whole length: run 11.23 of the
  case `m11_bigread`, whose golden is Wine's.

The case `m11_bigread`:
- **What it does:** writes an 80 MiB + 123 byte file in 1 MiB writes, then
  reads it whole in one call, reads 100 MiB that stop at the end, and reads
  72 MiB at an `OVERLAPPED` offset on the synchronous handle.
- **Under minwine package build 18:** count 67,108,864 for all three
  (`target/w3-work/bigread-build18.txt`).
- **With this change:** 83,886,203, 83,886,203 and 75,497,472, all
  matching byte for byte.

## Consequences

- `nt_abi::Transfer` keeps a read's whole length and carries the round
  size (`round`, `Limits::max_io_len`).
- `fast_io` admits a read by one round's staging.
- `FastIo::run` reads in rounds.
- The gateway test `a_read_longer_than_a_round_returns_every_byte` runs
  with 8-byte rounds.

## Open

The other paths still shorten a read to 64 MiB:
- reads with an event, an APC routine or a `Key`;
- reads of asynchronous file objects (overlapped, through the
  io_uring executor);
- reads through the ordinary decode.

They stage the whole request, and serving them whole needs the same
rounds in the executor. A write longer than 64 MiB is refused, where
Windows writes it. Neither is needed by a target program yet. Both differ
from Windows and stay listed here until they are done.

## Rules out

- Looping on short reads in kernelbase or ntdll. A short read is the
  answer for pipes, consoles and sockets, and `NtReadFile` callers that
  bypass kernelbase would keep the bug.
- Raising the staging bound instead. A 4 GiB read would stage 4 GiB.
