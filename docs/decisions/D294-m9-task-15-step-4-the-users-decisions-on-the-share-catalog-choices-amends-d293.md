# D294. M9 Task 15 step 4: the user's decisions on the share catalog's four choices (amends D293)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** D296
- **Superseded by:** —

**Decision.** The user decided on 2026-11-14 the four points D293 left marked
**Confirm (user)**: the capacities stand as proposed; the catalog lock is taken
under the NT-layer lock; a full catalog table fails the open with
`STATUS_INSUFFICIENT_RESOURCES`; and a catalog that cannot be made or mapped
fails the open too, instead of falling back to in-process rules. Points 3 and
4 reverse what D293 proposed.

1. **Capacities per prefix** (decided as proposed): 1,024 processes, 16,384
   files open at once, 65,536 open file objects, 1,024 pending deletes, and a
   host path of at most 1,023 bytes for a delete another process carries out.
2. **The catalog lock under the NT-layer lock** (accepted): it is taken during
   open, close and rename, so a check and its insert are atomic. A member
   stopped inside that section (a debugger, `SIGSTOP`) stalls the other
   processes' opens in the same prefix until it runs again.
3. **A full table fails the open** (decided: fail): when the records, the
   file entries or the names are full, the open fails with
   `STATUS_INSUFFICIENT_RESOURCES` (`0xC000009A`, Win32
   `ERROR_NO_SYSTEM_RESOURCES` 1450), instead of D293's "succeed unrecorded
   and log once". `NtStatus::INSUFFICIENT_RESOURCES` already exists in
   `crates/nt-types`.
4. **A catalog that cannot be made or mapped fails the open** (decided: option
   (b)). The user rejected (a), keeping today's in-process rules (D293's
   proposal), and (c), a catalog in shared memory outside the prefix, because
   (c) undermines the point of the prefix: the prefix is what the processes
   that coordinate have in common. When `<prefix>/share-catalog` cannot be
   created, sized or mapped (a read-only prefix, no write permission, a full
   disk), or holds a catalog of another layout, every open of a regular file
   or directory through the drives fails; named pipes, the null device and
   the pipe root are not files of the prefix and are not affected.

## The status of point 4

The open fails with `STATUS_DEVICE_NOT_READY` (`0xC00000A3`, Win32
`ERROR_NOT_READY` 21, "The device is not ready"). This is the status Windows
returns for an open on a volume that is there but cannot be used now (a drive
that is not ready): the prefix is minwine's volume, and the catalog is part of
what makes it usable. The others considered: `STATUS_UNRECOGNIZED_VOLUME`
(the volume holds no file system it knows: wrong, the files are there),
`STATUS_VOLUME_DISMOUNTED` (a handle opened before a dismount),
`STATUS_MEDIA_WRITE_PROTECTED` (a write to read-only media: but reads fail
too here), `STATUS_ACCESS_DENIED` (a file's own permission: misleading, and
indistinguishable from the real ones). Microsoft's NTSTATUS and system error
pages define these codes but do not say which one an open on an unusable
volume returns, so this is minwine's choice, for the user to confirm.
`NtStatus::DEVICE_NOT_READY` and its Win32 mapping are added with the code.

## What this changes

D293 (amended by header): its "Without the catalog, and full tables" section
is replaced by points 3 and 4; its "Confirm (user)" marks on the capacities
and on the lock are settled by points 1 and 2; its "Rules out" no longer
rules out failing an open because the catalog is full: that is now the rule.

Rests on D293, D292, D272, D276.
