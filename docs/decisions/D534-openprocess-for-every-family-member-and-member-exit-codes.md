# D534. OpenProcess for every family member, and member exit codes

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D535
- **Superseded by:** —

**Decision.** `NtOpenProcess` opens any live member of this process's family
by its Windows process id, not only the process itself and its own children
as D278 allowed. The handle refers to a *member process* object:
- it is backed by a pidfd that the opener makes itself;
- it is signalled when the member ends;
- it answers the basic and times queries from the arena's member table and
  from the host.

The member's exit code reaches other members through its arena slot:
- a member that ends through `NtTerminateProcess` on itself writes its code
  there first;
- a member that ended without writing one has no exit code. Its queries then
  fail with `STATUS_NOT_SUPPORTED` rather than inventing a value.

The user approved this design on 2026-11-26. It is the `OpenProcess` part of
D532's order of work, and it amends D278.

## Context

The launcher fixture's B7 check opens the launcher's process from the game,
waits on it and reads its id (`docs/launcher-plan.md` §6). It passes natively
(run 45896115707, `docs/m9-evidence/launcher-r1-windows`) and failed under
minwine with `ERROR_NOT_SUPPORTED`, D278's answer for a family member that is
not a child.

A pidfd tells any process when another one ends, but Linux reports the exit
status only to the parent. So the code has to come from the member itself.

## Design

- **Opening.** The opener looks the pid up in the member table under the
  arena lock and calls `pidfd_open` on the member's host pid. Then it checks
  that the member still holds its liveness lock (D272) and still has the same
  generation. Only if both hold does it keep the pidfd: a host pid cannot be
  reused while that process is alive, so the pidfd then refers to the member.
  A member that is reserved and not yet up, or that has gone, is
  `STATUS_INVALID_PARAMETER`, as for an unknown id.
- **Access.** The access mask is mapped and checked as for a child (D278).
  `TerminateProcess` on a member that is not a child stays
  `STATUS_NOT_SUPPORTED`, and so do suspension and memory access.
- **Waits.** The object has a manual-reset exit event in this process's
  engine. It is set when the pidfd becomes readable, by the same watcher
  that reaps children, but without `waitid`.
- **The exit-code record.** Bytes 20 to 31 of a member slot were unused in
  layout version 1. They now hold:

  | Field | Offset | Size |
  |---|---|---|
  | `M_EXIT_CODE` | 20 | u32 |
  | `M_EXIT_SET` | 24 | u32, 1 once the code is written |

  A member writes both under the arena lock, as the first step of
  `NtTerminateProcess` on itself. When the pidfd fires, the holder copies the
  code under the lock, provided the slot still has the generation it opened.
  - If it does, queries report that code.
  - If not (no code was written, or the slot was reaped and reused first),
    `ProcessBasicInformation` and `GetExitCodeProcess` fail with
    `STATUS_NOT_SUPPORTED`.
  - While the member runs, the code is `STATUS_PENDING` (`STILL_ACTIVE`),
    as for a child.
- **Layout.** The arena stays at version 1. Version-1 code never reads these
  bytes, and the new code treats a zero `M_EXIT_SET` as "no code". No
  capacity or offset changes.
- **`NtGetNextProcess`** keeps D278's walk: this process, then its own
  children. Members are reachable only by id.

## Rules out

- Asking another member, or any process, for an exit code.
- Inventing an exit code (0, or `STATUS_UNSUCCESSFUL`) for a member that left
  none.
- A pidfd that is kept without the liveness check after it.
- Terminating, suspending or reading the memory of a member that is not a
  child.
