# D759. M9 Task 46: comdlg32 follows native run 5 of t46_comdlg32 (amends D758)

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M9
- **Amended by:** D760
- **Superseded by:** —

**Decision.** Native run 5 of `t46_comdlg32` is the first to reach the
case's end. comdlg32 now follows it in one rule: `ChooseFont`'s OK takes
the current face (the one the list's selection or the face box's
editing set), not the face box's text at OK, and with none it returns
TRUE with an empty `lfFaceName`. `FileSaveDialog`'s default options are
now observed and checked. The exception of runs 2 to 4 is narrowed to
the calls Windows faults on inside comdlg32, which the case caught
under `__try` in its own process: a fault there leaves the call's state
behind (inferred from what run 5 shows, below). The case now makes
those calls only in child processes. That is the case's robustness, not
a rule for minwine: minwine raises its access violation before it
creates any state, and keeps doing so. The rule of D756 stands (the
user, 2026-12-09): Windows' observed behaviour wins over minwine's
guesses.

**Evidence.** Run 48392081766, built from `200bfc1e` with
`.github/workflows/m9-comdlg32-windows.yml` on Windows Server 2025
(build 26100, default printer "Microsoft Print to PDF"), filed unedited
in `docs/m9-evidence/task46-comdlg32/run-48392081766/`. Exit 2: the
`ChooseFontA` variant 2 face, and the child that ran every test before
the COM open test, which ended in 0xC0000409 during `test_font`.

**Rules.**
1. **`ChooseFont`'s face at OK.** Observed: with no
   `CF_INITTOLOGFONTSTRUCT`, the hook set the face box's text with
   `WM_SETTEXT` (`SetDlgItemTextA`, which sends no `CBN_EDITCHANGE`) and
   the size box's, nothing was selected in the face list (`CB_GETCURSEL`
   -1 at OK), and Windows returned TRUE with an empty `lfFaceName` and
   the size typed (12 points). Inferred: the face is the one the list's
   selection or the face box's `CBN_EDITCHANGE` last set (minwine had
   read the face box's text at OK). An empty face is no face and no
   warning; a typed face not in the list keeps D753 §7's rule
   (`CF_FORCEFONTEXIST` warns). The size is the size box's text at OK.
2. **`FileSaveDialog`'s default options** are
   `FOS_OVERWRITEPROMPT | FOS_NOREADONLYRETURN | FOS_PATHMUSTEXIST |
   FOS_NOCHANGEDIR` (0x880A), as minwine had from Learn (inferred
   there). The case checks it.

**The exception of runs 2 to 4** (the case's, not minwine's).
- Observed in run 5: every child process without the colour test ran
  to its end, the COM open test included. The child that ran the colour
  test and then the COM open test showed a `WM_TIMER` with no window in
  the thread's queue after the colour test (the case sets no timer). The
  child that ran every test before the COM open test, the colour test
  among them, ended in 0xC0000409 in `test_font`. The case's own
  process, running the same tests, did not.
- Inferred: `ChooseColorW` with `lpCustColors` NULL, which faults
  inside comdlg32 before any dialog callback (D756 rule 1), sets up
  per-call state (that timer, perhaps more) before the fault, and the
  case's `__except` unwinds past its cleanup; the state then fires in a
  later modal loop, at a dialog that varies from run to run.
  `PrintDlgExW(NULL)` faults the same way and may do the same.
- The case now calls both only in child processes: alone (what each
  leaves in the queue, a timer's procedure by module), then dispatching
  what is left for half a second, then followed by `test_font`. The
  rest, the COM tests and the NULL-buffer OK calls included, runs in the
  case's own process again. Under minwine every child exits 0 and leaves
  nothing in the queue.
- Windows' file dialogs leave a `0x400` message (`wParam` ending in
  `babe`) for a window that is still alive. The case prints that
  window's class; there is no rule.

**Rules out.** Copying the state Windows leaves behind after a fault
into minwine; catching a fault from inside comdlg32 in the case's own
process.
