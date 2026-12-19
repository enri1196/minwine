# D312. Synchronous transfers skip the request table, and guest copies take fewer leases (amends D95, D255, D92, D106, D302)

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D827, D868, D871, D983, D985
- **Superseded by:** —

**Decision.** A read or write of a synchronous file object that sets no
event, queues no APC and posts no packet is a **direct transfer**: it is
checked as before (D255's order), but no request is recorded in the
pending table. It runs on the calling thread outside the NT-layer lock, in
the inode's I/O mutex (D95), and its outcome is published under the
NT-layer lock in D255's order: a read's data, then the `IO_STATUS_BLOCK`'s
Information, then its Status (D263). Nothing is written once the process no
longer serves the thread or its shutdown has committed (D72). The gateway
runs the common case without decoding a request at all. Guarded guest
copies batch their parts under one ownership lease, remember the owned run
they found, and copy *from* the guest without a lease when the ownership
version shows nothing changed. Directory listings read the sparse flag
with `getxattrat`, and `%f` gets its digits from exact integer arithmetic
when the value allows it.

## What changes for a program

- **The request budget.** A direct transfer is checked against D255's bounds
  (4096 live requests, 256 MiB of staging; `STATUS_INSUFFICIENT_RESOURCES`
  past either, `STATUS_PROCESS_IS_TERMINATING` after shutdown) but does not
  count against them while it runs. Each thread has at most one, bounded by
  `Limits::max_io_len`, so the host memory it holds is bounded per thread.
- **Nothing else.** The blocking executor could never cancel
  (`NotCancellable`), and `NtCancelIoFile(Ex)` and `CancelSynchronousIo`
  counted such a request as not found. So a request no other thread could
  reach needs no table entry. Statuses, the `IO_STATUS_BLOCK`, the file
  position, the byte-range lock checks (D288, D289) and the share catalog
  (D293, D295) are unchanged. A read or write with an event, an APC, a port,
  an asynchronous file object, a pipe or a directory takes the request path
  of D255 and D257 as before.

## The gateway's path

`nt_abi::decode_transfer` checks a plain `NtReadFile`/`NtWriteFile` without
touching guest memory. The gateway then copies the offset and a write's data
in one batch, into a per-thread staging buffer. Under the NT-layer lock,
`NtLayer::fast_io` takes the handle, its access, the file object's mode and
the request bound. The host I/O runs with the process's lock table, which
the gateway holds, and a read stages into a per-thread buffer. Publication
goes through `NtLayer::complete_transfer` under the lock. Anything unusual
sends the call down the ordinary path before anything has happened: an event
or APC routine, a `Key` pointer, a pseudo or stale handle, an object other
than a regular synchronous file, `FILE_NO_INTERMEDIATE_BUFFERING`, a bad
offset, a copy fault or the exit. That path checks and reports everything
itself (`tests/transfer.rs` in the gateway runs one scenario both ways). A
synchronous file object has no completion port (D269), so there is no packet
to post.

## Guarded copies (amends D92)

- **Batches.** `GuestAccess::write_parts` and `read_parts` take one ownership
  lease for several parts, in order, and stop at the first fault, as
  separate copies would. Publication writes data, Information and Status
  as one batch.
- **Remembered runs.** Every change of the ownership map raises a version
  under the map's write lock. A thread remembers the last two owned runs it
  found, with the version; while the version holds, a copy inside one skips
  the map lookup.
- **Reads without a lease.** A read inside a remembered run of the current
  version copies first, then reads the version again after a full fence.
  An ownership change raises the version (a locked RMW) before it unmaps
  anything. So an unchanged version means every byte came from guest
  storage. Otherwise the copy is redone under the lease. A fault on the way
  is recovered as for any guest copy. Writes always take the lease: a write
  must never land in memory that stopped being the guest's.
- **The call record.** The runtime copies a `RawCall`'s first 120 bytes,
  and the last 16 only for a call with more than 14 arguments. On this host
  a 136-byte copy costs 9 ns and a 120-byte one 2 ns. A record whose last 16
  bytes cannot be read no longer fails such a call; ntdll always passes a
  whole record.

## Smaller parts

- `Locks::check` (D289) reads how many locks the process holds without the
  table's mutex, and skips the table when there are none.
- **Directory listings (amends D302).** Each file's sparse flag is still one
  extended-attribute read, now `getxattrat` relative to the directory (Linux
  6.13). Before, it was `getxattr` on a `/proc/self/fd/N/name` path, which
  walks procfs each time. Without the syscall, the procfs read stays.
- **`%f` (amends D106).** With round-to-nearest-even, up to 19 fraction
  digits and `x · 10^prec` below 2^64, the digits come from
  `m · 10^prec / 2^k` in integer arithmetic, rounded on its exact remainder.
  The text is identical (`the_integer_fast_path_matches_core` compares 20,000
  values at every precision up to 20). Other values still go through
  `core::fmt`.

## Measured

`cargo xtask bench --engines minwine,wine --samples 10` on the project's
btrfs filesystem, 2026-11-15, ns per operation (median), minwine against
Wine 11.21:

| workload | before | after | Wine |
|---|---|---|---|
| `file-read-write` | 1,082 | 750 | 757 |
| `directory-list` | 3,247,611 | 2,509,562 | 2,949,644 |
| `printf` | 202 | 75.6 | 176.8 |

"Before" is the run of `target/bench/77695a50299b/cachyos-pc/
1794746863982104879-379584`. "After" is
`target/bench/e2fe324accd8-dirty/cachyos-pc/1794751144321643834-541472` (all
three workloads, 10 samples). Raw `pwrite` and `pread` of 64 bytes on that
filesystem cost about 435 ns together, so the file workload is mostly the
host's own I/O. Direct runs that alternate minwine and Wine gave 738 against
755 ns with the lease-free reads, which came after that bench run. Each part's
share, found by turning it off or by direct timing: the request table and
dispatch about 90 ns, the gateway's path about 100, the
per-thread buffers 25, the shorter call record and the gateway's own lock
table handle about 30, the remembered runs about 50, and the lease-free reads
about 15 per write-and-read pair. The directory listing gained by
dropping the procfs walk: about 1.7 ms of 2,000 files' 2.4 ms of syscalls.
`%f` lost its 100 ns of `core::fmt` exact formatting per conversion.

## Rules out

- Publishing a transfer without the NT-layer lock behind a gate of
  atomics: it was tried and measured no faster than the uncontended lock.
- Writing guest memory without the ownership lease.
- Reading or writing guest buffers from the host I/O syscall directly
  (`pread` into the guest): the data would reach the guest before
  publication, and a bad buffer would fail part-way, not before the I/O.
- Dropping the inode's I/O mutex for explicit-offset transfers: it orders
  the file position and appends (D95), and Windows serializes a synchronous
  file object's requests too.
