# D306. M9 Task 19: registry change notification

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D870, D1432
- **Superseded by:** —

**Decision.** `NtNotifyChangeKey` and `NtNotifyChangeMultipleKeys` are
pending requests in the sense of D255. They are prepared, submitted and
published by the same request registry as file I/O, with a new operation,
`KeyNotify`, that moves no data. Each key handle has a *notify block*: the
request armed on it, and whether a change came while none was armed. A
commit made through this process's NT layer completes the matching requests
before the call that made it returns. A commit made by another process of
the prefix is found by a per-process watcher thread that sleeps on the
store's change counter (D304) and then catches up. The rules are those of
native runs r3 and r4 of M9 Task 19.

## Which changes complete a request (r4, case by case)

- `REG_NOTIFY_CHANGE_LAST_SET` completes on:
  - a value set to new data or a new type, or a value deleted, on the
    watched key;
  - a rename of the watched key itself;
  - with `WatchTree`, the same changes on a key below it.

  It does not complete on an identical re-set, a failed delete, a subkey's
  create, delete or rename, a write time, user flags or a DACL.
- `REG_NOTIFY_CHANGE_NAME` completes on a subkey of the watched key (or,
  with `WatchTree`, of any key below it) created, deleted or renamed,
  volatile subkeys included, and on a rename of the watched key itself.
- `REG_NOTIFY_CHANGE_SECURITY` completes on a security descriptor set.
- `REG_NOTIFY_CHANGE_ATTRIBUTES` completed for nothing r4 tried (user
  flags included), so it completes for no change here. It is a recorded
  difference if Windows has a trigger r4 did not try.
- A flush completes nothing. Deleting the watched key completes its
  request (r3), with `STATUS_NOTIFY_ENUM_DIR`; the status is not measured.

## The notify block (r4)

- A change that matches the block's last filter while no request is armed
  is *queued*. The next request on the same handle then completes at once,
  whatever its own filter. A new handle to the same key has its own block
  and sees nothing queued.
- The block's tree is the request's: a request replaces the filter and
  `WatchTree` of the block.
- An asynchronous request returns `STATUS_PENDING`, writes
  `STATUS_PENDING` to the IOSB status and zeroes the IOSB information. It
  completes with `STATUS_NOTIFY_ENUM_DIR` (0x10C) and information 0.
- A request that a queued change completes at once returns
  `STATUS_SUCCESS` when asynchronous and `STATUS_NOTIFY_ENUM_DIR` when
  synchronous, with the IOSB as above (r4, `notify-nt-queued`,
  `notify-nt-sync-queued`).
- The last close of the handle completes an armed request with
  `STATUS_NOTIFY_CLEANUP` (0x10B).
- A synchronous request (`Asynchronous = FALSE`) waits in ntdll. ntdll arms
  an asynchronous request with a private event, waits on it alertably, and
  returns the IOSB's status. This is equivalent to the kernel's wait as far
  as a program can see, and keeps the NT layer free of a blocking path.
- An event, an APC routine, or both are accepted, as for `NtReadFile`
  (D255). The APC routine follows D250's rule. A buffer, which Windows
  ignores here, is ignored. A NULL IOSB is `STATUS_ACCESS_VIOLATION`. A
  filter with bits outside `0xF`, or `0x10000000` (thread agnostic, which
  only the Win32 call takes), is `STATUS_INVALID_PARAMETER`. A filter of 0
  is accepted and completes on nothing but the queued and close cases.
- `NtNotifyChangeMultipleKeys` with a count of 0 is `NtNotifyChangeKey`.
  With a count of 1, the subordinate key must be in another hive than the
  master (`STATUS_INVALID_PARAMETER` otherwise, r4), and a change under
  either completes the request. A count above 1 is
  `STATUS_INVALID_PARAMETER` (r3).

## Delivery

- **Local commits.** A handler that commits records the changes, then marks
  each matching block's request ready under the NT-layer lock. The gateway
  publishes the ready requests (IOSB, event, APC) through its guarded guest
  copy before it returns the setter's reply. This process's waiters thus
  see the event set when the setting call returns, as on Windows.
- **Other processes' commits.** The runtime starts a watcher thread the
  first time a request is armed. It sleeps on the store's change counter: a
  new word in `registry/shared`, offset 48, that every commit of any hive
  raises and wakes. When woken, it takes the gateway's lock, catches the
  hives up (D304) and publishes the matching requests. Each hive keeps the
  last 4,096 changes (D304). A watcher that fell further behind completes
  every armed request, which is a spurious notification but never a lost
  one.
- A thread's exit does not cancel its requests. `RegNotifyChangeKeyValue`
  without `REG_NOTIFY_THREAD_AGNOSTIC` would end with its thread on Windows
  (a recorded difference).

## The storage's change records (amends D304)

D304's `ChangeKind` becomes the following:
- `Name` on a parent, for a subkey's create, delete or rename;
- `Renamed` on the renamed key, which counts as both name and last set;
- `LastSet` for a value's set or delete;
- `Security`;
- `Deleted`.

A write time or user flags record no change.

**Rules out:** polling the journals on a timer; a notification server;
delivering this process's own changes only through the watcher thread.

Rests on D304, D305, D255, D250, D257.
