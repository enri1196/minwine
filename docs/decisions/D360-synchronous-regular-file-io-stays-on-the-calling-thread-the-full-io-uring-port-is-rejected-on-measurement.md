# D360. Synchronous regular-file I/O stays on the calling thread: the full io_uring port is rejected on measurement

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

A read or write of a synchronous regular file stays where D312 put it: on
the calling thread, outside the NT-layer lock, with no request recorded.
The plan to run every data transfer through the io_uring reactor (one
executor, D257's ring) is cancelled. The user made that call on
2026-11-17, after phase 1 of that plan failed its gate. io_uring is used
instead where a thread would otherwise wait without bound (D361).

**The gate.** The plan allowed the reactor path to be at most 2× slower
than the direct path on 1 MiB read in 4 KiB calls, and at most 15 %
slower on every other workload. A host micro-benchmark measured the
reactor's bare round trip, without any minwine cost on top (no request
table, no publication under the NT-layer lock), so a minwine prototype
could only be slower. Release build, kernel 7.3.4, 16 CPUs, btrfs on
NVMe and tmpfs, 9 runs per row, median ns per operation:

| workload (btrfs) | direct | reactor | reactor, caller spins | per-thread ring | `RWF_NOWAIT` first |
|---|---|---|---|---|---|
| 1 MiB in 4 KiB reads | 131 | 2,476 | 1,928 | 208 | 138 |
| 1 MiB in 64 KiB reads | 840 | 2,910 | 2,391 | 935 | 865 |
| random 4 KiB reads | 130 | 3,300 | 2,125 | 230 | 142 |
| 64-byte write and read | 687 | 7,995 | 6,123 | 3,288 | 5,456 |
| 8 threads, 4 KiB reads | 82 | 573 | 374 | 78 | 83 |

On tmpfs the direct path costs the same and every other column is worse:
the per-thread ring takes 2,374 to 4,896 ns, and every `RWF_NOWAIT` try
falls back. The raw results, both filesystems, and the source are in
`docs/m9-evidence/task10-sync-io-gate-host-microbench/`.

- **The shared reactor** misses by 3.5× to 25×. The cost is the
  cross-thread hop: a queue push, the eventfd, the reactor's wake and its
  `io_uring_enter`, and the caller's wake.
- **The cheap mitigations** do not close it. The caller spinning before it
  sleeps saves 20 to 35 %. `IORING_SETUP_SINGLE_ISSUER | DEFER_TASKRUN` on
  the reactor's ring (D257 leaves them to Task 44) changes nothing measurable.
- **A per-thread ring**, where the caller submits and reaps its own entry,
  passes for btrfs reads only. A buffered btrfs write and any tmpfs I/O
  cannot be done without blocking, so the kernel hands it to its own worker
  thread (io-wq), and the hop comes back.
- **A nonblocking try first** (`preadv2`/`pwritev2` with `RWF_NOWAIT`, then
  the reactor) is free for btrfs reads, but every btrfs write and every
  tmpfs operation fell back.

**Consequences.**

- D312's direct transfer, D95's per-file serialization and the blocking
  executor stay for regular files. A synchronous regular-file read or
  write is still not cancellable. Such an operation is short; Windows
  documents `CancelSynchronousIo` for operations that wait, and D361 makes
  those cancellable.
- A host without io_uring still runs synchronous file I/O (D257's disabled
  ring affects asynchronous file objects only). The plan's "no io_uring, no
  guest" requirement is not adopted.
- The full port's ledger change does not happen here: D361 and D362 take
  the cancellation work.

**Rules out.** Every synchronous transfer on the shared reactor; a
per-thread ring for synchronous regular-file I/O (it also needs D218's
"one reactor per process" amended); an `RWF_NOWAIT` try then the reactor
for regular files. Each would need a new measurement on a host and
filesystem where the kernel completes buffered I/O without io-wq.

Rests on D95, D218, D255, D257, D312.
