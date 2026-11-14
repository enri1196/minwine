# D291. M9 Task 15 step 3: native evidence of run r2, zero-length ranges and the overlapped waiting lock (amends D288)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The step's second and last native run confirms every rule D288
marked "default" for zero-length locks and for ranges past 2^64, as minwine
implements them, with one exception now fixed: `NtUnlockFile` of a range whose
end is past 2^64 is `STATUS_INVALID_LOCK_RANGE`, as `NtLockFile` is (minwine
returned `STATUS_RANGE_NOT_LOCKED`). It also settles what r1 could not show of
an overlapped waiting lock; minwine keeps D288's recorded difference there (no
pending lock request), now with the full Windows behaviour on record.

Native evidence: run `43570857835` (r2) of the manual workflow
`m9-inherit-windows`, built from `e3700a7`, on `windows-2025` (Windows Server
2025 Datacenter 24H2, build 10.0.26100.33674, runner image
`win25-vs2026 20261103.298.1`); `m9_locks.exe` sha256 `4e4d37b3…706fe346ec`,
"m9 locks: pass", exit 0; `m9_lock_probe.exe` sha256 `1a2bff4e…13706b28e`,
exit 0, "m9 lock probe: done"; evidence `docs/m9-evidence/task15-s3-r2-windows/`.

## Confirmed (minwine prints the same)

- **Zero length** (D288 rule 6, its symmetric overlap): a range over another
  owner's zero-length lock is refused, exclusive or shared
  (`z2-ex-h2-65-10-over-other-zero 33`, `z2-sh-h2-65-10-over-other-zero 33`;
  the fixture's `ex-h1-65-10-over-other-zero 33`); over the owner's own one, an
  exclusive range is refused and a shared one granted (`z2-ex-…-over-own-zero
  33`, `z2-sh-…-over-own-zero 0`); a zero-length shared lock inside the owner's
  own exclusive range is granted (`z2-sh-h1-15-0-inside-own-exclusive 0`, the
  fixture's line too); inside a shared range, a zero-length exclusive lock is
  refused, for another owner's range and the owner's own, and a zero-length
  shared lock is granted (`z2-*-45-0-inside-*`).
- **Ranges past 2^64** (D288 rule 5): `NtLockFile` with offset 2 and length
  2^64 − 1, or offset 2^64 − 1 and length 2, is `STATUS_INVALID_LOCK_RANGE`
  (307); the last byte alone is granted.

## Fixed

- `NtUnlockFile` with a range past 2^64: `STATUS_INVALID_LOCK_RANGE`
  (`z2-unlock-h1-2-max 307`), checked after the handle.

## The overlapped waiting lock on Windows (recorded difference stands)

With the issuing thread alive until its case ends (r1's helper thread exited
at once):

- `LockFileEx` without `LOCKFILE_FAIL_IMMEDIATELY` on an overlapped handle,
  against another handle's lock, returns FALSE with `ERROR_IO_PENDING`
  (`ov-ex-o2-12-2-wait 997`), is not complete at 300 ms, and completes with
  success when the holder unlocks (`ov-wait-result 0`); the lock is then held.
- `CancelIoEx` of it succeeds and it completes `STATUS_CANCELLED` (995)
  without the lock (`ov-cancel-*`).
- Closing its own handle completes it with `STATUS_RANGE_NOT_LOCKED`
  (`ov-close-internal 0xc000007e`).
- r1's line stands: when the issuing thread exits, the pending lock completes
  `STATUS_CANCELLED`.

minwine has no pending lock request (D288): `LockFileEx` waits on the calling
thread and returns TRUE once granted (the fixture's `ov-wait-call` lines:
Windows 997, minwine 0 after the wait). A program that issues an overlapped
lock and goes on to do other work on the same thread is blocked until the lock
is granted. Implementing a pending lock request (NtLockFile with an event,
an APC or a completion port; cancel, close and thread exit as above) is a
separate change with its own entry.

Amends D288 by header.
