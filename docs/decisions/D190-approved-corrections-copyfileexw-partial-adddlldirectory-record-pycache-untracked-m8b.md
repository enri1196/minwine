# D190. Approved corrections: CopyFileExW partial, AddDllDirectory record, pycache untracked (M8b)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D302
- **Superseded by:** —

Recorded 2026-11-05 on the user's approval of three recommendations.

- **CopyFileExW is `partial`** (was `tested`). `CopyFileExW` copies the data
  and attributes but never calls the progress routine, so a `tested` status
  would cover a contract it does not meet. CopyFileExA (`implemented`) is
  unchanged. The status comment names the gap; the test references stay. The
  routine is still to be implemented, so it moves back to `tested` only with a
  case that calls it.
- **AddDllDirectory is `partial` under D179**, not "fails closed". D114 and the
  Task 19 record said it fails closed; that was true before D179, and it is
  superseded. The code has eight user-directory slots, and the open points are
  the ones named in `api/status.txt` (unverified on Windows).
- **`tools/math/__pycache__/` is untracked** (git index only; files stay on
  disk) and ignored, because it is regenerated on every run.
