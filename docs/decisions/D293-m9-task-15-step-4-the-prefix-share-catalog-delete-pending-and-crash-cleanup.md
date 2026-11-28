# D293. M9 Task 15 step 4: the prefix share catalog, delete pending and crash cleanup (amends D97, D289)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** D294, D295, D445
- **Superseded by:** —

**Decision.** Every process of a prefix records each open of a regular file or
directory in one shared *catalog*, a file of the prefix mapped by all of them:
an entry per file (device, inode) and a record per open file object (its
needs, its share, its delete-on-close flag, its process). The share check of an
open (D292 rules 1 to 4), the delete-pending state (rules 5 to 9) and the
replace check of a rename (rule 12) read and change the catalog under its one
lock, so they hold across processes and independent roots exactly as within a
process. A process's records die with it: liveness is an open-file-description
lock as in D272, and any process that meets a dead process's records sweeps
them, applying a delete it left pending. This is the catalog D289 proposed for
step 4; D289's per-bucket lock hint stays where it is (its own file), and is
not merged into the catalog.

## The catalog (version 1)

`<prefix>/share-catalog` (next to `named-pipes/` and `byte-range-locks`),
mapped shared, little-endian:

- **Header**: magic `MWSHARE1`, version 1, the capacities, and a
  process-shared robust mutex (D272's: `EOWNERDEAD` marks it consistent after
  the sweep). The first process that finds no magic initializes the header
  under an OFD lock on byte 0 of the file, writing the magic last; the others
  wait for the magic (bounded, 1 s, then the catalog is unavailable to them:
  see "Without the catalog").
- **Processes**: 1,024 slots: state, generation, host pid. A member holds an
  OFD write lock on byte 2^40 + slot through a private description of the
  file (reopened through `/proc/self/fd`, close-on-exec, never sent), taken
  when it attaches; a slot whose byte is not locked is dead.
- **Files**: 16,384 entries in an open-addressed hash table keyed by (device,
  inode): generation, the head of its record list, and the delete state: the
  classic disposition (set, by which record), *pending* (D292 rule 5) and the
  name to unlink (an index into the name pool, below).
- **Records**: 65,536: state, process slot, file entry, next record of the
  entry, the open's needs (read, write, delete) and share bits, whether it is
  attribute-only, its delete-on-close flag, and its POSIX-delete flag.
- **Names**: 1,024 slots of 1,024 bytes: the host path (absolute, UTF-8) a
  pending delete removes, written when a delete becomes pending.

**Confirm (user):** 1,024 processes, 16,384 files open at once, 65,536 open
file objects and 1,024 pending deletes per prefix; a host path of at most
1,023 bytes for a delete another process carries out.

## Operations (all under the catalog lock, all short)

- **Open** (`NtCreateFile` of a file or directory, `NtDeleteFile`, a rename's
  opens): after the host open and its `fstat`, find or make the entry; if it
  is pending, fail `STATUS_DELETE_PENDING` (rule 5) before anything changes; run
  rule 1 over the entry's live records (a dead process's records met here are
  swept first); then add the record. A `CREATE_NEW` that meets an existing
  name stats it and answers `STATUS_DELETE_PENDING` when its entry is pending.
  A file truncated by the open is truncated only after the check (D97).
- **Import** of an inherited or duplicated file object in a child (D271) adds
  the child's own record without a share check (rule 3: the open was checked
  once).
- **Close** of a file object's last handle in the process (D95's counting):
  remove its record. A delete-on-close record makes the delete pending first
  (rule 6), with its name; a POSIX-delete record unlinks its name now (rule
  8). When the entry loses its last record and a delete is pending, the closer
  unlinks the recorded name if it still names the same inode, then frees the
  entry and the name.
- **Disposition**: classic set or reset by a record with `DELETE` access marks
  the entry (rule 7); POSIX marks the entry pending and the record for unlink
  at its close (rule 8).
- **Rename** with replace: a target whose entry has any live record is
  `STATUS_ACCESS_DENIED` (rule 12); a POSIX rename skips that check (rule 13).
  After a rename the entry is unchanged (same inode), the recorded name of a
  pending delete follows the file object that set it.

## Crash cleanup and liveness

- The kernel drops a dead member's liveness lock (exit, crash, `SIGKILL`).
- **Sweep**: under the lock, a dead slot's records are removed exactly as a
  close would remove them (so a delete it left pending happens when its last
  record goes, rule 9), then the slot is freed. A sweep runs when the robust
  lock reports `EOWNERDEAD`, when an open meets a dead record (the conflict is
  rechecked after it), when a process attaches (a full sweep), and when a
  child is reaped (Task 14).
- **Recorded difference:** a process that dies with a delete pending and no
  other process holding the file is deleted by the next sweep of any process
  of the prefix (its next attach, or an open of that file), not at its
  termination as on Windows (`crash-alone-exists-after 0`). A file left
  behind this way is still marked pending: opens fail
  `STATUS_DELETE_PENDING` and sweep it.

## Locking and cost

- The catalog lock is taken under the NT-layer lock, as part of the open, the
  close and the rename (the share check must be atomic with the handle's
  insertion); its critical sections are bounded in-memory work, plus
  `F_OFD_GETLK` liveness queries in a sweep. No other lock is taken under it
  and nothing waits under it. **Confirm (user):** a member stopped (debugger,
  `SIGSTOP`) inside the critical section stalls other processes' opens of the
  prefix until it runs again; D272's arena has the same property.
- Every open and last close of a file in a prefix process pays one catalog
  lock round trip and a hash lookup; the step measures `file-open-read-close`
  before and after.

## Without the catalog, and full tables

- If the catalog cannot be made or mapped (a read-only prefix), the process
  keeps today's in-process rules and logs it once.
- **Confirm (user):** a full table (records, entries, names) does not fail the
  open: that open is not recorded (it takes part in no cross-process check, and
  others' checks do not see it), and the process logs it once. Windows has no
  such bound; failing opens would break programs that open many files.

## Not done in step 4 (recorded differences)

- **Rule 14** (a directory with a file open inside cannot be renamed): the
  catalog is keyed by inode, not by path ancestry; a directory rename
  succeeds and the open handles keep working.
- **An inherited delete-on-close handle**: each process's file object is its
  own record, so the delete becomes pending when the first of them closes,
  not when the last process holding that one Windows file object closes.
- Processes of other prefixes and native Linux programs are not in the
  catalog.

## What this changes

- **D97** (amended by header): its remaining limitation, sharing per process,
  is lifted for processes of one prefix, independent roots included; within a
  process the delete-pending rules of D292 replace delete-on-close by file
  object.
- **D289** (amended by header): its "Proposed for step 4" paragraph is
  decided this way: the catalog is a separate file, and the lock hint stays
  per bucket in `byte-range-locks`.

**Tests that prove it:** `crates/nt-layer/tests/share_prefix.rs` (independent
processes with their own NT layers on one prefix: the D292 matrix, aliases,
`SIGKILL` of a holder and of a process with a delete pending, a 1,000-round
stress of opens and closes in two processes with no record left), `VecMemory`
units for every changed handler, and the fixture `m9_share` natively and under
minwine.

**Rules out:** a broker or a process answering for others; descriptor numbers
or pids as liveness; failing an open because the catalog is full.

Rests on D292, D97, D223, D272, D273, D284, D289, D95.
