# D224. M9 ownership ledger, bounded scope and tier additions

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** —
- **Amended by:** D437, D445, D735, D748, D828
- **Superseded by:** —

Recorded 2026-11-07 (M9 Task 01).

- The ownership ledger is `docs/m9-api-scope.tsv`. It is generated from
  `docs/m9-scope-rules.tsv` (ordered first-match ownership rules) by
  `docs/m9-ledger.awk`, a plain-text generator. It is not an xtask command and
  adds no dependency. It covers 19,357 rows: the coverage model's core and later
  reference rows, the `noref` implementation DLLs (kernelbase, msvcp140,
  vcruntime140_1) and 12 private bridges. It has no unowned rows.
- `api/scope.txt` gains seven `tier later` lines (winmm, mmdevapi, xaudio2_9,
  xinput1_4, dinput8, imm32, shcore) and their whole-DLL `later` entries. No
  existing target changes. `api/STATUS.md` is regenerated with 497 new later
  rows, all `missing`. Targets for M9 bounded scope stay as recorded until Task 47.
- The M9-target rows are 372: 290 core reference rows, 64 bcrypt rows (D195), and
  18 kernelbase rows. These are the rows the coverage model assigns M9, plus the
  kernelbase implementation rows of the same plan rules.
- M9-bounded rows (1,081) are the proposed M9 scope for the listed task families.
  They are proposals: a later target still means unscheduled, so they are not M9
  completion until the user confirms them and Task 47 reconciles scope and status.
- Reopened `wontfix` rows (12) that M9 needs: `QueueUserAPC`, `NtQueueApcThread`,
  `NtQueueApcThreadEx`, `ZwQueueApcThread`, `NtAlertThread`, `NtAlertResumeThread`,
  `NtTestAlert` (Task 07, alertable waits and APCs, from plan M9 "what games
  need"); `CancelSynchronousIo` (two rows, Task 11); and `OpenConsoleW` and
  `GetConsoleInputWaitHandle` (Task 40, console extensions D181 assigns to M9).
  Each reopened row needs the user's confirmation before its target changes.
- Explicitly post-M9 (17,604 rows): every other tracked row, including the msvcrt
  breadth, most of ws2_32, version.dll, the later-tier VDM, WOW and MCI/MIDI/mixer
  families, shell string helpers, and the NLS language-group enumeration. Other
  DLLs with no tier line (comctl32, comdlg32, uxtheme, dwmapi, gdiplus, opengl32
  and similar) are untracked and not M9 obligations until a later decision adds
  a tier line.
- D181 and D195 are preserved. D181's M9 groups P1, P2 and P6 are owned by
  Tasks 40, 41 and 42 in the ledger; D195's 64 bcrypt rows are owned by Tasks 35
  to 39.
- `IMPLEMENTED` stays 8. No row is promoted by this decision.
