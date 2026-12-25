# D1266. M11: Windows keeps a pool wait's object after its handle is closed, and minwine does not yet

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A thread-pool wait whose handle is closed still runs its callback on Windows when the object is
signaled through another handle. minwine keeps D1221's rule, by which that wait is lost, as a
known difference. This amends D1221, which had the question open.

## Observed

`observe signaled-after-close-runs: 1` in `m11_pool_closed` and `m11_wow64_pool_closed`, native
run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`); minwine
prints 0. The other lines agree. That Windows' wait holds a reference to the object is inferred
from the line.

## Why it is not changed here

- ntdll's wait thread names its objects by handle value in each `NtWaitForMultipleObjects`. It
  has no way to name an object that no handle names any more.
- A duplicate handle would keep the object. D1221 ruled it out, since a duplicate keeps a file
  open and a name in the namespace. Whether Windows' reference does the same is not observed.
- A reference without a handle needs a new NT call: Windows has
  `NtCreateWaitCompletionPacket` and `NtAssociateWaitCompletionPacket`, which the scope marks
  `wontfix`. That is a change of the guest ABI and of the scope, which is for the user to decide.

No program is known to depend on it, and Learn calls a handle closed during the wait undefined.

## For the next native run

`m11_pool_closed` and its twin now print two more lines:

- `named-opens-after-close`: whether the name of an event survives its last handle while the wait
  is armed. minwine: 1, because the wait in progress holds the object. If Windows says 1 too,
  D1221's reason against a duplicate falls for named objects.
- `handle-value-given-again-runs`: whether a new event at the same handle value runs the old
  wait. minwine: 1, as D1221 says; a wait by reference would not.
