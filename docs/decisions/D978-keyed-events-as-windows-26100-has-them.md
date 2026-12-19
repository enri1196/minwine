# D978. Keyed events as Windows 26100 has them: NtCreateKeyedEvent, NtOpenKeyedEvent, NtWaitForKeyedEvent, NtReleaseKeyedEvent (amends D75, D977)

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** D981
- **Superseded by:** —

minwine implements the four keyed-event calls as syscalls 183 to 186
(Broker class), with `Zw*` aliases in ntdll. They follow what native run
50316184658 of `m11_keyedevent_probe` shows on Windows 26100. Keyed events
leave D75's "wontfix or later" list and are M11 work. The reason is the PS
PC SDK packer in God of War Ragnarök's helpers (`PsPcSdkAppMgr.exe`). It
issues `ZwWaitForKeyedEvent` as a raw syscall (D953, D977) and judges the
status. Before this decision minwine had no `Zw*KeyedEvent` export, so the
call reached no handler and answered `STATUS_INVALID_SYSTEM_SERVICE`.

## The rules

### Observed

Native run 50316184658 (Windows Server 2025, build 26100) is filed in
`docs/m11-evidence/keyedevent/run-50316184658/`, from the
`tests/guest-progs/m11_keyedevent_probe.c` lines `ke.*`.

- **Check order for `NtWaitForKeyedEvent` and `NtReleaseKeyedEvent`.**
  - The key's low bit comes first: a set bit is
    `STATUS_INVALID_PARAMETER_1` (0xC00000EF), whatever the handle and the
    timeout pointer are. Bit 1 is allowed.
  - The timeout pointer comes next: a bad pointer (-10000) is
    `STATUS_ACCESS_VIOLATION`, even with a bad handle.
  - The handle comes last:
    - an unopened value is `STATUS_INVALID_HANDLE`;
    - the current-process pseudo-handle, the current-thread
      pseudo-handle or an event is `STATUS_OBJECT_TYPE_MISMATCH`;
    - a wait through a handle without `KEYEDEVENT_WAIT` (1) is
      `STATUS_ACCESS_DENIED`, and so is a release through one without
      `KEYEDEVENT_WAKE` (2).
- **The packer's three calls** answer as follows:
  - `(-1, key 0, zero timeout)` gives 0xC0000024;
  - `(-1, key 1, NULL)` gives 0xC00000EF;
  - `(-1, key 0, -10000)` gives 0xC0000005.
- **A NULL handle** works. With a zero timeout, a wait or a release on it
  answers `STATUS_TIMEOUT`. It is the system keyed event.
- **Pairing.** A release with a waiter on its key wakes the waiter, and
  both answer `STATUS_SUCCESS`. A wait or a release with no partner
  answers `STATUS_TIMEOUT` when its timeout passes. A release that timed
  out leaves nothing behind: a later wait on its key times out too.
- **The type name** reported by `NtQueryObject(ObjectTypeInformation)` is
  "KeyedEvent".
- **`NtCreateKeyedEvent`.** `Flags` 1 is `STATUS_INVALID_PARAMETER_4`
  (0xC00000F2). A NULL handle pointer is `STATUS_ACCESS_VIOLATION`.
- **`NtOpenKeyedEvent`.**
  - Opening `\KernelObjects\CritSecOutOfMemoryEvent` with 0x1F0003
    (`KEYEDEVENT_ALL_ACCESS | SYNCHRONIZE`) is `STATUS_ACCESS_DENIED`.
  - NULL object attributes are `STATUS_INVALID_PARAMETER`.

### Inferred, not observed

None of these were observed. They are labelled as inferred in the code.

- **Access rights.**
  - The rights opening the system name grants: `KEYEDEVENT_WAIT`,
    `KEYEDEVENT_WAKE` and `READ_CONTROL` at most.
  - The generic mapping: read gives WAIT, write gives WAKE, execute gives
    no specific right.
  - `KEYEDEVENT_ALL_ACCESS` = `STANDARD_RIGHTS_REQUIRED | 3`.
- **The system keyed event's extent.** It exists once per minwine process.
  The handle-NULL keyed event and the one opened by name are the same
  object.
  - Windows pairs only threads of one process (phnt's and ReactOS's
    descriptions; not observed).
  - The rule that a minwine session has one system keyed event per
    process is minwine's own.
- **Waiting.**
  - Parties of one key pair first in, first out.
  - An alertable wait ends for an alert or a user APC with
    `STATUS_ALERTED`, which the runtime turns into `STATUS_USER_APC`, as
    the other waits do (D243). It leaves the queue.
- **`NtCreateKeyedEvent`'s check order.** `Flags` is checked before the
  handle pointer.
- **Names.** A named keyed event shares the namespace of events and
  sections. `OBJ_OPENIF` gives `STATUS_OBJECT_NAME_EXISTS`, and another
  type's name gives `STATUS_OBJECT_TYPE_MISMATCH`.

## In minwine

- **The handler.** `crates/nt-layer/src/keyed.rs` keeps one queue per keyed
  event, under its own lock. Each queued party has an auto-reset event.
  - A call that finds a partner of the other kind on its key takes the
    partner out of the queue, signals it, and answers `STATUS_SUCCESS`.
  - Otherwise the call queues itself and blocks through the ordinary
    `WaitOp`, outside the NT-layer lock (D69, D243), honouring
    `Alertable` and the timeout.
  - On a timeout or an alert, the party takes itself out of the queue. If
    a partner took it out first, it answers `STATUS_SUCCESS`.
- **Not waitable.** A keyed event cannot be waited on with
  `NtWaitForSingleObject` or the other waits.
- **Not inherited.** A keyed event is not carried into a child process. An
  inheritable keyed-event handle fails visibly at process creation, as
  GPU-shared handles do.
- **Raw-syscall numbers.** The four `Zw*` aliases shift the D953 numbers
  of the `Zw*` exports that sort after them. Nothing hard-codes those
  numbers: the packer computes them from ntdll's export order, and so do
  `m11_raw_syscall` and `m11_rawsys_probe`.
- **Tests.**
  - `tests/conformance/m11_keyed_event` (`oracle = no`) checks each `ke.*`
    status against the run.
  - Under minwine, `m11_keyedevent_probe` prints the run's stdout byte for
    byte.

## The SEH observation (no change)

The same run's `seh.mapped` and `seh.mapped2` cases map a DLL with only
`NtCreateSection(SEC_IMAGE)` and `NtMapViewOfSection`, then fault in its
code. On Windows 26100:
- `RtlLookupFunctionEntry` and `RtlPcToFileHeader` find nothing;
- the loader does not list the module;
- the image's own handler never runs;
- the fault is unhandled (0xC0000005 seen by the probe's vectored
  handler).

The same DLL loaded with `LoadLibrary` (`seh.loaded`) reaches its handler.
minwine already behaves the same way for such a view. This decision changes
nothing there. A packer whose runtime faults inside a view mapped this way
must install its own unwind data (`RtlAddFunctionTable` or
`RtlInstallFunctionTableCallback`) or a vectored handler. Windows would not
find one for it either.

## What it amends

- **D75.** D75 placed keyed events in "wontfix or later". They are now in
  M11 scope.
- **D977.** D977's raw-syscall work found the packer's keyed-event call.
  D977's register state applies to these four calls as well, and its
  numbering note now has four more `Zw*` exports.

## Rules out

- Answering keyed-event calls with fake success, or special-casing the
  packer.
- A machine-wide system keyed event.
