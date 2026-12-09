# D760. M9 Task 46: comdlg32 follows native run 6 of t46_comdlg32 (amends D759)

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native run 6 of `t46_comdlg32` settles the exception of
runs 2 to 5 and comdlg32's `DllCanUnloadNow`. Windows' `ChooseColorW`
with `lpCustColors` NULL creates its dialog window and faults while
setting it up; the window stays alive after the fault and breaks the
next dialog of the process. minwine keeps faulting before it creates
any window. comdlg32's `DllCanUnloadNow` now answers S_FALSE always.
The rule of D756 stands (the user, 2026-12-09): Windows' observed
behaviour wins over minwine's guesses.

**Evidence.** Run 48395097649, built from `53bc5b5d` with
`.github/workflows/m9-comdlg32-windows.yml` on Windows Server 2025
(build 26100), filed unedited in
`docs/m9-evidence/task46-comdlg32/run-48395097649/`. Exit 2: the child
`color-fault then font` and `DllCanUnloadNow` after the COM tests.

**Rules.**
1. **`ChooseColorW`'s fault leaves its window** (observed in run 6). In
   a child process that made only that call, the queue afterwards held
   `0x31F` for a live `#32770` window; dispatching it ended cleanly, but
   the child that went on to `test_font` ended in 0xC000041D before
   `test_font`'s first line. The case's own process, which no longer
   makes the call, ran to its end, as did every `PrintDlgExW(NULL)`
   child (nothing left in the queue). The fault comes before the hook's
   `WM_INITDIALOG` (run 3: the hook did not run). So D759's inferred
   cause is now observed for `ChooseColorW`: a program that catches that
   fault is left with a broken process.
   minwine raises the access violation before it creates any window
   (D756 rule 1) and keeps doing so: copying a broken process state helps
   no program, and both fault before the hook, which is all a program
   can see of the call. The case prints that child's exit code as an
   observation and does not check it; the other children's exit codes
   stay checks.
2. **`DllCanUnloadNow` is S_FALSE** with a dialog object alive and after
   the case released every object (observed in runs 5 and 6; S_OK was
   never seen). minwine answers S_FALSE always (that Windows never
   answers S_OK is inferred), replacing D753 §4's "S_OK when no object
   or lock is alive". The count of live objects and `LockServer`'s
   locks, used only for it, is gone.

**Rules out.** Leaving a window behind a fault in minwine to match
Windows; counting comdlg32's objects for an unload that never happens.
