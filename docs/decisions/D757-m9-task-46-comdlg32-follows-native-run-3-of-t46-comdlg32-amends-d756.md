# D757. M9 Task 46: comdlg32 follows native run 3 of t46_comdlg32 (amends D756)

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M9
- **Amended by:** D758
- **Superseded by:** —

**Decision.** Where native run 3 of `t46_comdlg32` showed what Windows
does, comdlg32 now does the same, replacing D756 rule 4's inferred parts
and the colour dialog's `SETRGBSTRING`, and adding `TRUETYPE_FONTTYPE` to
`ChooseFont`'s `nFontType`. `ChooseFontA`, which ended runs 2 and 3 with
an exception inside a dialog callback, keeps D753's rules: no run has
shown the cause yet, so the case now runs it in child processes to find
it, and minwine's rules change only once a run shows it. The rule of
D756 stands (the user, 2026-12-09): Windows' observed behaviour wins over
minwine's guesses.

**Evidence.** Run 48385001354, built from `128335fa` with
`.github/workflows/m9-comdlg32-windows.yml` on Windows Server 2025
(build 26100, default printer "Microsoft Print to PDF"), filed unedited
in `docs/m9-evidence/task46-comdlg32/run-48385001354/`. It exited
0xC000041D right after `observe font A begins`, so the `lpszStyle`
buffer D756 added was not the cause of run 2's exit. Every rule marked
"observed" below comes from this run's stdout unless it names run 2
(`run-48380222015/`).

**Rules.**
1. **`CDM_GETFOLDERPATH` before the first folder** (observed): at
   `CDN_INITDONE` it returns -1 and leaves the buffer as it was (the
   case's `########` came back untouched). D756 rule 4 had "returns 1 and
   writes an empty string" (inferred), from run 2's buffer, which was
   empty (zeroed) before the call. minwine answers -1 and writes nothing
   until it enters the first folder.
2. **`CDN_INITDONE` before `CDN_FOLDERCHANGE`** (observed): one
   `CDN_FOLDERCHANGE`, none before `CDN_INITDONE`. D756 rule 4's order,
   inferred there, is now Windows' and checked.
3. **`SETRGBSTRING` of a colour no box holds** (observed in the closed
   dialog, runs 2 and 3): the dialog keeps its current colour. Run 2 did
   it with the hook's own `DWLP_USER` set, run 3 without, so the colour
   decided it, not `DWLP_USER`. minwine chooses a colour that a basic or
   custom box holds and keeps the current one otherwise. In the full-open
   dialog it still takes any colour into the editor (inferred: the
   custom-colour editor can show any colour); the case observes it.
4. **`TRUETYPE_FONTTYPE`** (0x4). Windows set it for Arial (run 3:
   0x6404 Regular, 0x6104 Bold) and not for Marlett (run 2: 0x6400,
   0xE100), both TrueType faces, Marlett a symbol one. minwine sets it
   when the chosen face enumerates as TrueType with a character set
   other than Symbol (inferred between the two observations). The case
   checks it for its face (TrueType, not symbol). `PRINTER_FONTTYPE`
   (0x4000) stays D756 rule 7's inferred printer-dependent bit, clear in
   minwine; Arial's Bold had no `SIMULATED_FONTTYPE`, as minwine gives
   for a face with a bold style of its own (D756 rule 7).
5. **The hook of the no-custom-colours call never runs** (observed):
   `ChooseColorW` faults before any dialog, as D756 rule 1 says. The case
   checks it.

**`ChooseFontA`'s exception** (not settled). The case runs five variants,
each as a child process (this program with `fontA <n>`): no hook and
`CF_INITTOLOGFONTSTRUCT`, closed by another thread's `IDOK`; the hook
posting `IDCANCEL`; the hook typing the face and size without
`CF_INITTOLOGFONTSTRUCT`; the hook posting `IDOK` (run 2's call); and
that with `CF_USESTYLE` (run 3's call). The hook catches its own faults
and prints every message but drawing and mouse ones, and at
`WM_INITDIALOG` whether `lParam` is the program's `CHOOSEFONTA` and
`IsWindowUnicode`. Under minwine the hook gets the program's
`CHOOSEFONTA` and a Unicode window, every variant returns as Learn says,
and the runner runs the children as Windows does.

**Rules out.** Changing `ChooseFontA` from a guess at run 2's or run
3's exception; writing to the buffer of a `CDM_GETFOLDERPATH` that has no
folder to give.
