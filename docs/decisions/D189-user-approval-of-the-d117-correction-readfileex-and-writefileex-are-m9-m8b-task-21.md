# D189. User approval of the D117 correction: ReadFileEx and WriteFileEx are M9 (M8b Task 21)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-05 on the user's explicit approval ("Yes"), after the user
asked whether the *FileEx move to M9 was right.

- `ReadFileEx` and `WriteFileEx` (kernel32 and kernelbase) move from M4 to M9,
  as D117 proposed. Their completion routines are APCs, and APC delivery is M9
  (plan section 1 lists APCs as a non-goal for M8). The scope rules are in
  `api/scope.txt` (the "D117 correction (D181)" block) and were applied in
  phase 2 (D181); this decision is the approval record that the Task 21 exit
  gate requires for moved scope.
- Both stay `stub` (fail closed). No synchronous substitute is added.
- `CancelIoEx` stays `partial` under D117. `CopyFileEx` and `CopyFileW` are
  unaffected; they are M4 and not tied to completion routines.
- No status changed: the approval records existing `M9` scope and `stub` status
  that the generator already reports (`cargo xtask api-status --list`).
