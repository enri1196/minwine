# D756. M9 Task 46: comdlg32 and winspool follow native runs 1 and 2 of t46_comdlg32 (amends D753)

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M9
- **Amended by:** D757
- **Superseded by:** —

**Decision.** Where native run 2 of `t46_comdlg32` showed what Windows
does, comdlg32 and winspool now do the same, replacing D753's inferred
rules. Where the run only narrowed the question, minwine takes the least
harmful rule, marks it inferred, and the case observes it. The user made
the rule on 2026-12-09: Windows' observed behaviour wins over minwine's
guesses, and where Windows faults on a NULL structure, minwine raises the
guest's access violation (invariant 2's exception path) instead of
returning an error.

**Evidence.** Both runs used `.github/workflows/m9-comdlg32-windows.yml`
on Windows Server 2025 (build 26100), which had a default printer
("Microsoft Print to PDF"). The artifacts are filed unedited in
`docs/m9-evidence/task46-comdlg32/` (README, "Native runs"):
- run 48376010093 (`run-48376010093/`), built from `3932bf82`: exit
  0xC0000005 with stdout lost (buffered). It shows nothing.
- run 48380222015 (`run-48380222015/`), built from `240d750f`: exit
  0xC000041D (an exception inside a callback) in `ChooseFontA`, after
  the `observe font mode 3` line. Every rule marked "observed" below
  comes from this run's stdout.

**Rules.**
1. **Faults on NULL** (observed). `PrintDlgExW(NULL)` faults with
   0xC0000005. `ChooseColorW` with `lpCustColors` NULL faults too, before
   any dialog shows: the fault reached the case's own `__except`, which an
   exception inside a dialog callback does not reach. minwine raises the
   access violation at both points (`RtlRaiseStatus`, without reading
   NULL), after the size check, which Windows makes first (a zeroed
   `CHOOSECOLOR` gave `CDERR_STRUCTSIZE` and no fault).
   `GetOpenFileNameW(NULL)` and `ChooseColorW(NULL)` still return FALSE
   with `CDERR_INITIALIZATION`, as run 2 showed.
2. **A NULL buffer still shows the dialog** (observed for Cancel).
   `GetOpenFileNameW` with `lpstrFile` NULL and `ChooseFontW` with
   `lpLogFont` NULL show their dialogs, and Cancel gives FALSE with
   `CommDlgExtendedError` 0. What OK does was not observed. minwine writes
   nothing through the NULL pointer and the rest as usual, and returns
   TRUE (inferred, the least harm). With a NULL `lpLogFont`,
   `CF_INITTOLOGFONTSTRUCT` reads nothing. The case presses OK in both
   cases last, after everything else, as Windows may fault inside the
   dialog there. A non-NULL `lpstrFile` with `nMaxFile` 0 is still refused
   (inferred).
3. **Too small a buffer is TRUE** (observed, one file, the W function
   with an Explorer hook): `FNERR_BUFFERTOOSMALL`, the size needed in the
   buffer's first two bytes (as D753 had), and a return value of TRUE, not
   FALSE. minwine does the same for every form (the A forms and several
   files: inferred).
4. **`CDN_INITDONE` comes before the first folder** (observed: Windows'
   `CDM_GETFOLDERPATH` answered an empty string at `CDN_INITDONE`).
   minwine sends `CDN_INITDONE` before it enters the first folder and
   answers an empty string, returning 1. The first `CDN_FOLDERCHANGE`
   then follows. The return value, and whether Windows writes the empty
   string or leaves the buffer as it was, are inferred; the case observes
   both and the order of the two notifications.
5. **Confirmed as built** (observed): under `OFN_ALLOWMULTISELECT` one
   file chosen ends with two NULs; a four-character `lpstrDefExt`
   (`text`) is appended whole, not cut to three as Learn says; a chosen
   listed type leaves `lpstrCustomFilter` as the program passed it, as
   minwine does. minwine still does not offer the custom filter as a
   type (one diagnostic).
6. **winspool** (observed, on a machine with a printer, for a printer
   name that does not exist and a NULL handle): `OpenPrinterW` FALSE with
   `ERROR_INVALID_PRINTER_NAME`; `ClosePrinter(NULL)` and
   `GetPrinterW(NULL)` FALSE with `ERROR_INVALID_HANDLE`;
   `DeviceCapabilitiesW` -1 with `ERROR_INVALID_PRINTER_NAME`;
   `DocumentPropertiesW` (NULL handle) -1 with `ERROR_INVALID_HANDLE`,
   where D753 §8 had `ERROR_INVALID_PRINTER_NAME`. The codes do not depend
   on a printer existing, so the case checks them on every machine.
   `GetDefaultPrinterW` and `EnumPrintersW` on a machine with no printer
   stay D753's inferred rules.
7. **`SIMULATED_FONTTYPE`** (0x8000). Windows set it for Bold of Marlett
   (observed); that it follows from the face having no bold style of its
   own is inferred. minwine sets it when the chosen style is bold and an
   enumeration of the face's styles finds none of weight 600 or more.
   `PRINTER_FONTTYPE` (0x4000), which Windows also set, is taken as the
   runner's printer (inferred), so minwine, with no printer, keeps it
   clear. Both stay observe lines, not checks.

**The case's own assumptions** that run 2 showed wrong are fixed in the
case, not in minwine:
- The font face is now the first TrueType face of normal weight that is
  not a symbol font: Windows' first face, Marlett, has weight 500 and no
  "Regular" style. The style is checked for consistency (no "Bold" in a
  normal one), not as a fixed name.
- The DWLP_USER colour hook set a colour that is no box's with
  `SETRGBSTRING` at a later message, and Windows kept the first colour.
  The DWLP_USER check now sets a basic colour; the same `SETRGBSTRING`
  without DWLP_USER is observed alone, to tell whether the colour or the
  DWLP_USER caused it.
- `ChooseFontA` passed no `lpszStyle`. Learn says the dialog copies the
  style there when it closes; that this caused run 2's 0xC000041D is
  inferred. The case now passes a buffer and `CF_USESTYLE`.
- FAIL lines no longer print host paths: the case's folder and starting
  directory are shown by name, any other path not at all.

**Rules out.** Turning a fault Windows takes into an error return; a
NULL check that refuses a dialog Windows shows.
