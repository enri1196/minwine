# D289. M9 Task 15 step 3: cross-process byte-range locks through private OFD descriptions (amends D97, D95, D257)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** D290, D293
- **Superseded by:** —

**Decision.** Byte-range locks (D288's rules) hold across every minwine process
that opens the same file, independent roots in one prefix included. Each process
keeps its own exact table of its locks in the NT layer, as before. In addition,
every file object that takes a lock gets a *lock description*: a private open
file description of the same file, which never leaves the process. On it, the
process holds Linux open-file-description locks (`F_OFD_SETLK`) that cover the
union of that file object's locks: a write lock where one of its exclusive locks
lies, a read lock where only shared ones do. Another process sees them through
the kernel, keyed by the file's inode, whatever path, drive or link opened it.
The kernel drops them when the last descriptor of the description closes, at
exit, crash or `SIGKILL`, so nothing is left behind and nothing is stored on
disk. A read or write checks the process's table, then asks the kernel
(`F_OFD_GETLK`) whether another process holds a conflicting lock, unless a
shared hint word says no process of the prefix has a lock on a file of that
hash bucket.

## Why this shape

- **The owner is (file object, process)** (D288 rules 9, 10). A handle a
  child inherits shares the parent's open file description, so locks on the
  data description itself would be one owner for both; a lock description
  made per (process, file object) is exactly Windows' owner. Duplicates in one
  process share the file object, hence the description.
- **OFD locks merge ranges on one description** and Windows locks never
  merge (D288 rule 3), so the table stays authoritative for the process's own
  locks (exact entries, counted duplicates, zero length, the same owner's
  rules), and the description only mirrors their union for other processes.
- **Windows locks are mandatory, Linux locks advisory.** minwine checks every
  read and write itself (D288 rule 7) and uses the kernel only to learn other
  processes' locks.

## The lock description

- Made at the file object's first lock, by reopening the data descriptor
  through `/proc/self/fd/N` (as D272's liveness description), close-on-exec:
  read-write if the host allows it, else read-only, else write-only. It is
  never sent to a child: the bootstrap transfers only the descriptors it lists
  (D271), and close-on-exec closes it in a fork's exec.
- It holds, for every byte, the strongest kind among the file object's nonzero
  locks: `F_WRLCK` under an exclusive lock, `F_RDLCK` under shared ones only,
  nothing elsewhere. A read-only description cannot hold a write lock: an
  exclusive lock is then a read lock across processes (other processes may
  still read the range and take shared locks; nobody can write a file the user
  cannot open for writing). A write-only description holds write locks for
  shared locks too (other processes' shared locks over it are refused). Both
  are recorded differences of files the user cannot open read-write.
- **Offsets.** Linux lock offsets end at 2^63 − 1 and Windows offsets at
  2^64 (D288 rule 5). A range is mirrored as itself below 2^63; a range that
  reaches past 2^63 − 1 is mirrored to the end of the Linux space, and a range
  that starts at or past it as the last Linux byte. Distinct ranges above
  2^63 − 1 of two processes therefore conflict across processes (a recorded
  difference; within a process the table keeps them apart).
- **Zero-length locks are not mirrored** (a Linux lock has no zero-length
  form, and a byte would wrongly stop reads and adjacent ranges): their rules
  (D288 rule 6) hold within a process only, a recorded difference.

## Taking, waiting, releasing

- **Lock.** `NtLockFile` resolves the handle and checks the access, the
  object type and the range under the NT-layer lock, then returns a blocking
  operation; the attempt runs after that lock is released (D95). Under a
  per-process *lock-operation mutex* (never the range-state mutex, never the
  NT-layer lock) it applies D288's rules against the table; then it asks the
  kernel for the upgrades only (the bytes where the file object's mirrored
  kind rises), with `F_OFD_SETLK`, which never waits; if one is refused, the
  upgrades already made are undone and the request conflicts with another
  process. Granted, the lock enters the table. The two steps run under the
  lock-operation mutex, which is held across those non-blocking calls only.
- **Waiting.** A conflict without `FailImmediately` waits on the process's
  lock event (set by every release in the process) for at most 5 ms, then
  tries again; a release by another process is noticed within 5 ms (Windows
  wakes the waiter at once: a recorded difference of latency only). The wait
  is the existing one (D58): cancelled by thread and process exit (D72).
- **Unlock and last close** remove the entry, then lower the mirror on the
  affected bytes (`F_UNLCK`, or a write lock lowered to a read lock), which
  cannot fail, then set the lock event. The last close (D95: counted by live
  handles) releases every lock of the file object and marks it so that an
  attempt that resolved the handle earlier and runs later fails with
  `STATUS_CANCELLED` instead of leaving a lock nobody can unlock; it runs the
  non-blocking unlock under the NT-layer lock (a release, not an
  acquisition).
- **Crash cleanup.** Exit, crash and `SIGKILL` close the process's
  descriptors; the kernel releases every OFD lock with its description. No
  heartbeat, no pid check, no file to clean.

## Reads and writes

- After the table check (unchanged, D288 rule 7), a read or write of a
  regular file asks `F_OFD_GETLK` for its byte range (`F_RDLCK` for a read,
  `F_WRLCK` for a write) from the file object's lock description if it has
  one, so its own locks are not reported, otherwise from the data description,
  which never holds a lock. Any lock reported is `STATUS_FILE_LOCK_CONFLICT`.
  Locks of the process's other file objects are reported too, which agrees
  with the table. An error of the query (a file system without OFD locks) is
  no conflict.
- **The fast path.** The prefix holds a 64 KiB file, `byte-range-locks`
  (next to `named-pipes/`, D284), mapped shared by every process of the
  prefix: 16,384 32-bit hint words, one per hash bucket of (device, inode).
  A process raises a bucket's word by one while it mirrors any lock of a file
  in that bucket, before its first mirrored lock and after the last one goes,
  and holds a read lock on byte `bucket` of that file (on its own private
  description of it) for as long. A read or write whose bucket word is 0 skips
  the query: no process of the prefix holds a lock on that file (a lock taken
  after the load is ordered after the read, as with the query itself). The
  word of a process that died holding locks stays raised; a reader that finds
  a raised word, queries and finds nothing, checks the bucket's byte: when no
  process holds it, it puts the word back to 0 with a compare-and-swap from
  the value it read, which fails if any process raised it meanwhile. The file
  object caches its (device, inode) at its first check. Without the hint file
  (it could not be made) every check queries.
- **Measured cost** (before any code, host micro-benchmark,
  `target/m9/task-15/step3/getlk-microbench.txt`): one `F_OFD_GETLK` 63 ns on
  this host, a 64-byte `pread` 68 ns; the new common workload `file-read-write`
  (a 64-byte write and read per operation) measured 995.226 ns/op (IQR 6.231)
  before the change; the after number is in the step's execution record.
- **The asynchronous executor** (D257) keeps its rule that it takes no request
  of a process holding a byte-range lock; when it takes one, the same check
  runs at submission under the NT-layer lock (a query, which never waits) and
  a conflict fails the call at once (D288 records the read's timing
  difference).
- **Check then act.** The check and the transfer are two steps; another
  process's lock granted between them does not stop the transfer. Windows
  checks inside the file system; the window here is the time of one host
  read or write.

## Files, aliases and roots

- The key is the inode of the opened file: C:, Z:, symbolic links, hard links
  and `\\?\` paths of one file meet in one lock state (D288 rule 11); a deleted
  file keeps its locks for its open handles and a new file under the name is
  another inode; a file replaced by a rename is another inode.
- **Independent roots.** Two `minwine run` launches in one prefix (D223, D273:
  byte-range state is wider than a family) coordinate through the kernel and
  the prefix's hint file; so do a parent and its children. Processes of
  another prefix and native Linux programs that take POSIX or OFD locks on the
  same file are seen by the query, but not by the fast path of a bucket whose
  word is 0, and their reads and writes are not checked (Linux locks are
  advisory): coordination is promised per prefix only.
- **Tests that prove it:** `crates/nt-layer/tests/locks_prefix.rs` (separate
  host processes, each with its own NT layer on one prefix: contested ranges
  and reads, C:, Z: and a symbolic link, `SIGKILL` of a holder with no lock
  left, 1,000 rounds between two processes); `crates/runtime` real-process
  tests where they apply; the fixture `m9_locks` (parent and child processes,
  native and under minwine).

## What this changes

- **D97** (amended by header): its open limitation "neither sharing nor the
  existing byte-range locks coordinate independent invocations or native Linux
  opens" now holds for sharing only. Byte-range locks coordinate across
  processes and independent invocations in one prefix, with the differences
  above; native Linux opens stay unchecked. Sharing is Task 15 step 4.
- **D95** (amended by header): the range-state mutex is still never held
  across a host call; a per-process lock-operation mutex is, across
  non-blocking `fcntl` calls only; lock acquisition and waiting run outside
  the NT-layer lock.
- **D257** (amended by header): the reactor's condition gains the query at
  submission.

## Proposed for step 4 (not decided here)

The share-mode catalog keyed by (device, inode) in the prefix could carry the
bucket hint per file instead of per bucket; its interface would add
`might_be_locked(dev, ino)` beside open, close and the delete disposition.
That is step 4's decision.

**Rules out.** Locks on the data description (an inherited handle would share
the owner); a lock broker or a process answering for another; a heartbeat or a
pid file for crash cleanup; a waiting `F_OFD_SETLKW` (it cannot be cancelled
and cannot see the process's own conflicts); trusting Linux locks to stop a
Windows read or write.

Rests on D288, D97, D95, D223, D257, D271, D272, D273, D284.
