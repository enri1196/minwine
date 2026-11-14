# D288. M9 Task 15 step 3: byte-range lock rules from native run r1

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** D291
- **Superseded by:** —

**Decision.** `NtLockFile`, `NtUnlockFile` and the lock checks of
`NtReadFile`/`NtWriteFile` follow the rules below, within a process and across
processes. The owner of a lock is the pair (file object, process): handles
duplicated within a process share it, and an inherited handle in another
process does not. Where the native probe run r1 observed a rule it is marked
"observed"; the rest is marked "default" and is checked by the step's second
native run (r2) where the brief allows. D289 says how minwine keeps this state
across processes.

Native evidence: run `43567497681` (r1) of the manual workflow
`m9-inherit-windows`, built from `ae72af8`, on `windows-2025` (Windows Server
2025 Datacenter 24H2, build 10.0.26100.33674, runner image
`win25-vs2026 20261103.298.1`); `m9_lock_probe.exe` sha256
`b2a165a3…b0c7da5d`; exit 0; evidence `docs/m9-evidence/task15-s3-r1-windows/`
(the probe is `tests/guest-progs/m9_lock_probe.c`; line names below are its
`observe` names). Microsoft's LockFile, LockFileEx, UnlockFile and UnlockFileEx
pages (read 2026-11-13) give the general contract; they do not settle the
same-handle, zero-length, range-limit and directory cases.

## Granting a lock

1. An exclusive request conflicts with every overlapping lock of any owner,
   its own owner's included (observed: `ex-h2-15-5`, `ex-h1-15-1-same-handle`,
   `ex-h1-42-2-over-own-shared`, `ex-h2-52-2-over-own-shared-only`).
2. A shared request conflicts with the overlapping exclusive locks of other
   owners only: a shared lock over the owner's own exclusive lock is granted
   (observed: `sh-h1-15-1-over-own-exclusive 0`; minwine refused it before this
   step), and shared locks overlap freely (`sh-h2-45-10`,
   `sh-h1-42-2-over-own-shared`).
3. Locks never merge or split. Each granted request is its own entry, also for
   the same range twice through one handle (observed: `sh-h1-60-5-*`: two
   unlocks needed, the third fails); unlocking one of two overlapping locks of
   one handle leaves the other (`ex-h3-42-1-in-second 33`).
4. A conflict with `FailImmediately` fails with `STATUS_LOCK_NOT_GRANTED`
   (Win32 33, observed for `LockFile` and `LockFileEx`); without it the call
   waits until it is granted (observed for a synchronous handle:
   `sync-wait-*`, granted after the holder unlocks or closes its handle).
5. Ranges beyond the end of the file are ordinary ranges (observed:
   `ex-h1-1000-10-beyond-eof`). Offsets are unsigned 64-bit: ranges at and
   above 2^63 are distinct ranges (`ex-h2-8000-1-plus-1 0`), and a range that
   ends exactly at 2^64 is granted (`ex-h1-fff0-16-to-2^64 0`; minwine returned
   `STATUS_INVALID_LOCK_RANGE` before). A range whose end is past 2^64 is
   `STATUS_INVALID_LOCK_RANGE` (default; r1 did not reach it, r2 checks it).
6. **Zero length.** A zero-length lock at offset `o` overlaps a range
   `[s, e)` only when `s < o < e`; two zero-length locks never overlap. With
   that, rules 1 and 2 apply unchanged: a zero-length lock inside another
   owner's exclusive range is refused, shared or exclusive (observed:
   `ex-h2-15-0-zero-inside-exclusive 33`, `sh-h2-15-0-* 33`), and also inside
   the owner's own exclusive range (`ex-h1-ffff-0-zero-at-top 33`); at the start
   or end of a range it is granted (`ex-h2-10-0-zero-at-start 0`,
   `ex-h2-20-0-zero-at-end 0`); any number of zero-length locks at one offset
   are granted, through one handle too, and each needs its own unlock
   (observed). An exclusive request that covers zero-length locks is refused
   (observed: `ex-h2-65-10-over-zero 33`, with zero-length locks of both
   handles at 70; whose lock refuses it is the default of this rule, checked by
   r2). Zero-length locks never stop a read or a write (observed:
   `write-h2-70-1-over-own-and-zero 0`).

## Reads and writes

7. A read conflicts with an overlapping exclusive lock of another owner; a
   write conflicts with an overlapping exclusive lock of another owner and
   with every overlapping shared lock, the writer's own included. The failure
   is `STATUS_FILE_LOCK_CONFLICT` (Win32 33) and transfers nothing: a read that
   only partly overlaps a locked range returns 0 bytes, not the bytes before
   it (observed: `read-h3-8-4-*`, `read-h3-19-4-*`, `read-h1-5-10-*`). The
   owner reads and writes its exclusive range (observed). A read of a locked
   range past the end of the file fails with the conflict, not with the end
   of the file (observed: `read-h2-1000-4-beyond-eof-locked 33`). A
   zero-length read or write never conflicts (observed). This was minwine's
   rule already; it now holds across processes (D289).

## Unlocking and release

8. An unlock names exactly the offset, length and key of one lock of the
   calling owner; anything else (a part, a range inside, a wider range,
   another handle's lock, a lock already released, a range never locked) is
   `STATUS_RANGE_NOT_LOCKED` (Win32 158, observed).
9. The locks of an owner go when that process closes its last handle to the
   file object (observed: `ex-h2-10-10-after-close-dup-open 33`, then 0 after
   both closed), when the process exits or is terminated (observed:
   `child-hold-*`, `child-kill-*`), and also when it closes its last handle
   while another process still holds the file object through an inherited
   handle (observed: `child-close-parent-ex-hp-50-5-after-parent-close 0`).
10. A child that inherited the handle is another owner: it cannot read, write,
    unlock or lock over the parent's range through the same file object, nor
    the parent over the child's (observed: `child-*-inherited-* 33/158`,
    `child-hold-parent-* 33/158`).
11. A deleted file keeps its locks for the handles still open; a new file
    created under the name is another file with its own locks (observed:
    `del-*`). A hard link, a symbolic link and a full `\\?\` path reach the same
    locks (observed: `alias-*`). Replacing a locked, open file by a rename
    failed with `STATUS_ACCESS_DENIED` (observed: `rep-move 5`): that is a
    sharing rule, Task 15 step 4's.

## Arguments

12. A directory handle: `STATUS_INVALID_PARAMETER` (observed: `dir-ex-0-1 87`;
    minwine returned `STATUS_INVALID_DEVICE_REQUEST` before). A pipe end:
    `STATUS_INVALID_DEVICE_REQUEST` (observed, as before). A handle with
    neither `FILE_READ_DATA` nor `FILE_WRITE_DATA` (attributes only, append
    only): `STATUS_ACCESS_DENIED` (observed); read-only, write-only and
    read-data handles lock both kinds (observed). kernelbase's `LockFileEx`
    and `UnlockFileEx` refuse a nonzero reserved argument with
    `ERROR_INVALID_PARAMETER` (observed, as before) and ignore unknown flag
    bits (observed: `flags-unknown-0x100 0`).
13. `LockFileEx` on an `OVERLAPPED` writes the request's final status to
    `Internal` (0xC0000055 for a refused `FailImmediately` lock, observed:
    `ov-fi-internal`) and 0 to `InternalHigh` when the call completes before it
    returns; minwine's kernelbase now does that too.

## Recorded differences (not changed by this step)

- **An overlapped lock that has to wait** returns `ERROR_IO_PENDING` on
  Windows (observed: `ov-ex-o2-12-2-wait 997`). minwine has no pending lock
  request: `NtLockFile` refuses an event or an APC routine
  (`STATUS_NOT_SUPPORTED`, as since M4) and kernelbase's `LockFileEx` waits on
  the calling thread until the lock is granted, then returns TRUE. r1 also
  showed that Windows ends a pending lock request when the thread that issued
  it exits (the probe's helper thread exited: `ov-wait-signalled-at-300ms 1`,
  then 995); that has no counterpart in minwine because the call blocks its
  thread. r2 runs the corrected probe; a pending lock request, if a program
  needs it, is a separate change with its own entry.
- **An overlapped read into another owner's locked range** pends and then
  fails with `STATUS_FILE_LOCK_CONFLICT` on Windows (observed:
  `ov-read-locked 997`, result 33); minwine fails it before the call returns
  with the same status. An overlapped write fails at once on both (observed:
  `ov-write-locked 33`).
- `CancelSynchronousIo` cancels a waiting synchronous lock on Windows
  (observed: 995, the lock not taken); minwine does not export it (D260, item
  9: `wontfix-kept`).

Rests on D97 (the in-process lock table it replaces), D95, D255, D260, D271.
