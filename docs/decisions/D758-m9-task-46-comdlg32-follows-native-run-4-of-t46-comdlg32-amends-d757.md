# D758. M9 Task 46: comdlg32 follows native run 4 of t46_comdlg32 (amends D757)

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M9
- **Amended by:** D759
- **Superseded by:** —

**Decision.** Native run 4 of `t46_comdlg32` showed that `ChooseFontA` is
not what raised the exception of runs 2 and 3: run alone in child
processes, all five of D757's variants returned. The case's own process
then raised the same exception (0xC000041D, inside a callback) in the
COM open test, which in run 4 was the first dialog after `test_font`, as
`ChooseFontA` had been in runs 2 and 3. The cause is not known: the case
now runs the tests from the COM open test on in child processes, alone
and after earlier tests, and logs every call Windows makes on its
`IFileDialogEvents` sink and what each test leaves in the thread's
queue. minwine changes no rule from a guess at the cause. Three of run
4's values settle rules that were inferred, which comdlg32 and shell32
already followed, and the case now checks them. The rule of D756 stands
(the user, 2026-12-09): Windows' observed behaviour wins over minwine's
guesses.

**Evidence.** Run 48388330695, built from `d3e07d3a` with
`.github/workflows/m9-comdlg32-windows.yml` on Windows Server 2025
(build 26100, default printer "Microsoft Print to PDF"), filed unedited
in `docs/m9-evidence/task46-comdlg32/run-48388330695/`. It exited
0xC000041D right after `observe open options 0x1808`.

**Rules** (observed in run 4; minwine already did each):
1. **`SETRGBSTRING` in the full-open dialog** takes a colour no box
   holds (0x030201 for RGB(1, 2, 3)), while the closed dialog keeps its
   colour (D757 rule 3). D757 had the full-open half inferred.
2. **`SHCreateItemFromParsingName` with forward slashes** (`C:/...`)
   returns `E_INVALIDARG`, as D753 §5's rule for a path that is not a
   drive path gave (inferred there).
3. **`FileOpenDialog`'s default options** are
   `FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR` (0x1808).
   `FileSaveDialog`'s stay Learn's (inferred); the case observes them.

**Not settled.**
- **The exception in the case's process.** What runs 2 to 4 share is
  `test_font` earlier in the same process (its mode 3 sets the hook's
  own `DWLP_USER` and closes from a posted `WM_APP`). The child
  processes are: `com-open`, `com-save` and the NULL-buffer OK calls
  alone; `ChooseFontA`'s run-2 call alone and after `test_font`; the COM
  open test after `test_font`, after `test_font` without mode 3, after
  mode 3 alone, after the colour tests, after the file-dialog tests, and
  after every test before it (the parent's order). Under minwine every
  child exits 0.
- **`ChooseFontA` with a typed face** (variant 2: no
  `CF_INITTOLOGFONTSTRUCT`, the hook sets the face box's text and the
  size box's, then posts `IDOK`): Windows returned TRUE with another
  face than the one typed, which run 4 did not print. The case now
  prints the face returned and what the face box, its list selection and
  the size box hold at `IDOK`. minwine returns the typed face, keeps it
  as its rule (inferred) and checks it.
- Under minwine, `GetQueueStatus(QS_ALLINPUT)` after a dialog reports
  `QS_POSTMESSAGE` in its high word with no message to peek; the case
  prints it for Windows to compare.

**Rules out.** Changing `ChooseFontA` or the COM dialogs from a guess at
the exception; counting a crash in a child process as anything but that
child's failure.
