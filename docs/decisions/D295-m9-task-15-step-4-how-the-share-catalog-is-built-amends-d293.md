# D295. M9 Task 15 step 4: how the share catalog is built (amends D293)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The prefix share catalog of D293, with the user's choices of
D294, is built as below. Where this differs from D293's text (the open that
finds a dead process's pending delete, the sweep on a child's reap, process
exit) it replaces it; the rest fills in what D293 left open. The status of
D294 point 4 stays `STATUS_DEVICE_NOT_READY`, as D294 chose it, still to be
confirmed by the user.

## The file and when a process joins

- `<prefix>/share-catalog`, 2,641,920 bytes, little-endian: a 4 KiB header
  (magic `MWSHARE1`, version 1, the five capacities of D294 point 1 and the
  robust mutex at offset 64), then 1,024 process slots of 16 bytes, 16,384
  file entries of 32 bytes (an open-addressed table keyed by device and
  inode, linear probing, removal by backward shift), 65,536 records of 16
  bytes and 1,024 name slots of 1,024 bytes (a NUL-terminated absolute host
  path of at most 1,023 bytes). A file whose magic is there but whose
  version, capacities or length differ is "a catalog of another layout"
  (D294 point 4).
- A process joins at its first open of a file or directory through the
  drives, not at start: a process that opens none never touches the catalog.
  Joining sweeps every dead slot (D293) and takes a free one; a full process
  table fails that open with `STATUS_INSUFFICIENT_RESOURCES` (D294 point 3).
  Any other failure to open, size, initialise or map the file fails it with
  `STATUS_DEVICE_NOT_READY` and the next open tries again.
- Several NT layers in one host process (the tests) each join with their own
  liveness description, so each is a member of its own, as separate
  processes are.

## Names of pending deletes

- A name slot is taken when a delete can first become pending: at an open
  with `FILE_DELETE_ON_CLOSE` and at a delete disposition (classic or POSIX).
  It holds the file's current absolute host path (its directory's
  `/proc/self/fd` link plus its name). No free slot, or a path over 1,023
  bytes, fails that open or that call with `STATUS_INSUFFICIENT_RESOURCES`.
  One slot per file entry, freed with the entry.
- A rename of a file whose entry has a name slot rewrites the path: the name
  a pending delete removes is the file's current name.
- The process that removes the last record of a file with a classic or
  delete-on-close delete pending stats the recorded path and, if it is still
  the same device and inode, unlinks it (or removes the directory), under
  the catalog lock, as D293's "Close" says. A POSIX delete unlinks the
  recorded name when its setter's record goes, and the file stays open for
  the others (D292 rule 8).

## A pending entry met by a lookup

- An open, an `NtDeleteFile` or a path query (`NtQueryAttributesFile`,
  `NtQueryFullAttributesFile`) that finds a file's entry pending first sweeps
  the dead processes among the entry's records. If no record is left, the
  delete is carried out then and the call goes on as if the name were gone
  (an open is retried once against the host): the name is gone, as it is on
  Windows after the holder's termination (`crash-alone-exists-after 0`).
  This replaces D293's "opens fail `STATUS_DELETE_PENDING` and sweep it" for
  that case; with a live holder left the open fails `STATUS_DELETE_PENDING`
  (rule 5).
- A path query of a file whose delete is pending fails
  `STATUS_DELETE_PENDING`: `GetFileAttributesW` fails for such a file on
  Windows (`disp-exists-pending 0`, `crash-held-exists-after-kill 0`).
- `FileStandardInformation.DeletePending` reports the entry's pending state.

## Liveness, sweeps and repair

- A record's process is asked about (one `F_OFD_GETLK`) only when the record
  would refuse an open or a replacing rename, and for the records left on a
  pending entry at a close. A dead process found this way is swept whole:
  all its records go as closes would, then its slot is freed.
- The robust lock's `EOWNERDEAD` rebuilds the file table and every record
  list from the live records (a member that died between two writes leaves
  no broken chain), frees names no entry holds, then sweeps every dead slot.
  Records are written field by field with their live flag last, and unlinked
  before their flag is cleared, so the rebuild sees every record in one
  state or the other.
- D293's sweep "when a child is reaped" is not done: a dead child's records
  are met by the lookups above, and every join sweeps.

## Process exit, inheritance and the rest

- `NtTerminateProcess` of the own process removes all of the process's
  records as the last closes of its handles would (Windows closes every
  handle at exit), then frees its slot; an NT layer dropped without it does
  the same. A delete-on-close file of an exiting process is deleted at the
  exit, not at the next sweep.
- An inherited file object (D271) gets the child's own record without a
  check (D293 "Import"). A full table or no catalog fails the child's start
  with that status, as D294 fails an open.
- `HandleTable::check_sharing`, the in-process check of D97, is removed:
  one catalog check applies within a process and across processes, as D292
  observed them to be the same. File objects that are not files of the
  drives (pipe ends, host streams the runtime inserts, the null device) have
  no record.
- A replacing rename whose target has a live record is
  `STATUS_ACCESS_DENIED` (rule 12), unless the target is the renamed file
  itself; `FILE_RENAME_FLAG_POSIX_SEMANTICS` skips the check (rule 13).
- **Recorded difference:** an open that creates a file and then finds a full
  table fails, but the file it created stays (the check needs the new
  inode). Windows has no such bound.

Rests on D292, D293, D294, D97, D271, D272, D289, D95.
