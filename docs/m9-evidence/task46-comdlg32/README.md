# M9 Task 46: comdlg32 scoped, not implemented

Scoping only, 2026-12-08, in the form of the GDI+ scoping note
(`docs/m9-evidence/task46-step4/README.md`). Nothing here is implemented
and no decision is recorded: comdlg32 stays on D735's absent list, and
its rows stay `POST` (`absent-comdlg32`). The user decides the scope
next. The decisions it needs are listed in "Decisions for the user"
below.

Sources:
- **imports**: `llvm-readobj --coff-imports` on the pinned binaries
  (`imports.txt`, with each file's sha256). Notepad++ 8.9.9 and SumatraPDF
  3.6.1 came from `cargo xtask targets fetch`. PuTTY 0.85 and the Puzzles'
  `netgame.exe` were downloaded from their manifest `source` URLs.
  PuTTY's hash equals the manifest's. `netgame.exe`'s does not
  (`0a43b0d8…` against the manifest's `9ec8d4af…`): its URL is unversioned,
  as the manifest's note warns, so this is a newer build.
- **source**: Notepad++ at tag `v8.9.9` and SumatraPDF at tag `3.6.1rel`,
  read for behaviour only.
- **minwine**: the current tree.

No Wine or ReactOS code was read. No native run was made.

## 1. Who imports what

| program | target-set status | comdlg32 imports | reached from |
|---|---|---|---|
| Notepad++ 8.9.9 | selected, M9 | `PrintDlgW`, `ChooseColorW` | File > Print; the style configurator's "More colours…" |
| Notepad++ 8.9.9, the `CLSID_FileOpenDialog`/`CLSID_FileSaveDialog` COM classes | selected, M9 | none (COM: `CoCreateInstance`) | File > Open, Save As, Open Folder as Workspace, every folder picker |
| Notepad++'s NppExport plugin | selected, M9 (bundled) | `GetSaveFileNameW` | Plugins > NppExport > Export to RTF/HTML |
| SumatraPDF 3.6.1 | selected, M9 | `GetOpenFileNameW`, `GetSaveFileNameW`, `PrintDlgExW` | File > Open, Save As, Rename, save an annotation's attachment; File > Print |
| PuTTY 0.85 | candidate, M9 | `ChooseColorA`, `ChooseFontA`, `GetOpenFileNameA/W`, `GetSaveFileNameA/W` | the configuration dialog: colours, font, private-key and log-file pickers |
| Puzzles (`netgame.exe`) | candidate, M9 | `GetOpenFileNameA`, `GetSaveFileNameA`, `PrintDlgA` | Game > Load, Save, Print |

Unvanquished and its dedicated server (M10) also import comdlg32. Neither
was downloaded for this note.

**What happens today.** A static import from comdlg32 binds to a
fail-closed thunk (D735).
- Clicking SumatraPDF's Open, Notepad++'s Print or "More colours…", or
  NppExport's export ends the process with `STATUS_NOT_IMPLEMENTED`.
- Notepad++'s Open and Save As do nothing: `CoCreateInstance` fails with
  `REGDB_E_CLASSNOTREG`, and `CustomFileDialog::Impl::init` returns false
  before it calls anything else. Every Save As of a new document is
  silently lost.

The scripted runs (Task 45) reach none of these, so all four targets
pass. A user reaches them in the first minute.

## 2. How each program calls them

### Notepad++: the COM file dialog (`WinControls/OpenSaveFileDialog/CustomFileDialog.cpp`)

On Windows these two classes are served by comdlg32: their
`InprocServer32` is `comdlg32.dll`. This is inferred: no registry dump was
taken. So "all of comdlg32" includes them.

Notepad++ uses:
- **`IFileDialog`**: `SetTitle`, `SetFolder`, `GetFolder`, `SetFileName`,
  `GetFileName`, `SetFileTypes`, `SetFileTypeIndex`, `GetFileTypeIndex`,
  `SetDefaultExtension`, `GetOptions`, `SetOptions`, `Advise`, `Unadvise`,
  `Show` and `GetResult`.
  - Options: `FOS_PATHMUSTEXIST`, `FOS_FILEMUSTEXIST`,
    `FOS_FORCEFILESYSTEM`, `FOS_NOTESTFILECREATE`, `FOS_ALLOWMULTISELECT`
    and `FOS_PICKFOLDERS`.
- **`IFileOpenDialog::GetResults`**, then `IShellItemArray::GetCount` and
  `GetItemAt`.
- **`IFileDialogCustomize`**: `AddCheckButton`, `SetControlState`,
  `GetCheckButtonState` and `SetCheckButtonState`. This is the "append
  extension" checkbox.
- **`IOleWindow::GetWindow`**, which gives the dialog's `HWND`.
- **Events**: `IFileDialogEvents` (all seven methods, through `Advise`)
  and `IFileDialogControlEvents::OnCheckButtonToggled`.
- **Shell items**: `IShellItem::GetDisplayName(SIGDN_FILESYSPATH)`,
  `GetParent` and `GetAttributes(SFGAO_READONLY)`.
- **shell32**: `SHCreateItemFromParsingName`, a static import that
  minwine's shell32 lacks (`imports.txt`). Once `CoCreateInstance`
  succeeds, setting the initial folder calls it, which is a fail-closed
  stop.
- **Assumptions about the dialog's window tree.** Notepad++ relies on
  these, so minwine's dialog must meet them:
  - `EnumChildWindows` from the dialog finds the file-name field as an
    `Edit` with empty text, a child of a `ComboBox`. The first such combo
    wins.
  - The OK button is the leftmost enabled push button with text
    (`BS_PUSHBUTTON`/`BS_DEFPUSHBUTTON`, `BS_TEXT`).
  - Thread hooks `WH_KEYBOARD` and `WH_CALLWNDPROC` (`SetWindowsHookEx`)
    watch Enter in that edit and `BN_CLICKED` from that button, so that
    Notepad++ can fix the extension before `OnFileOk`.
  - minwine's user32 has both hook types (`guest-dlls/user32/src/hooks.rs`)
    and a `CBS_DROPDOWN` combo with an edit child (`combo.rs`).

### Notepad++: `ChooseColorW` (`ColourPicker/ColourPopup.cpp`)

- Flags `CC_FULLOPEN | CC_RGBINIT | CC_ENABLEHOOK`, with a 16-entry
  custom-colour array that Notepad++ saves.
- The hook handles `WM_INITDIALOG` (dark-mode subclassing of every child)
  and the `WM_CTLCOLOR*` messages. So hooks must be supported: the dialog
  is a real user32 dialog whose children answer `WM_CTLCOLOR*`.

### Notepad++: `PrintDlgW` (`ScintillaComponent/Printer.cpp`)

- Flags `PD_USEDEVMODECOPIES | PD_ALLPAGES | PD_RETURNDC`, plus
  `PD_SELECTION` or `PD_NOSELECTION`.
- "Print now" adds `PD_RETURNDEFAULT` (no dialog, the default printer's
  DC).
- After the call it prints through the returned DC, using `PD_PAGENUMS`,
  `nFromPage` and `nToPage`.

### SumatraPDF (`src/SumatraPDF.cpp`, `src/Print.cpp`)

- **`GetOpenFileNameW`**:
  - Flags `OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_HIDEREADONLY |
    OFN_ALLOWMULTISELECT | OFN_EXPLORER`.
  - No hook: the hook is disabled in the source, because a hook brings
    back the old-style dialog on Vista and later.
  - `nMaxFile = MAX_PATH * 100`, a 15-entry filter list, `nFilterIndex
    = 1`.
  - It reads the multi-select layout `<dir>\0<file>\0…\0\0` and tells it
    from a single path by `lpstrFile[nFileOffset - 1] != 0`.
- **`GetSaveFileNameW`**, from four call sites: flags
  `OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY`, a filter
  and a default extension. It notes that the dialog pumps messages while
  open.
- **`PrintDlgExW`**:
  - `PD_USEDEVMODECOPIESANDCOLLATE | PD_COLLATE`, `PD_NOSELECTION` when
    there is no selection.
  - Ten page ranges, `START_PAGE_GENERAL`, and one application property
    page (`lphPropertyPages`, its "advanced" page).
  - It reads `dwResultAction`, `hDevNames` (the `DEVNAMES` block),
    `hDevMode`, `PD_CURRENTPAGE`, `PD_SELECTION` and `PD_PAGENUMS`.
  - The General page is a property sheet. minwine's comctl32 has
    `CreatePropertySheetPageW` but not `PropertySheetW`.

## 3. What minwine has to build on

| need | minwine today |
|---|---|
| a modal dialog built from a template in memory | user32's dialog manager: `DialogBoxIndirectParamW` and `CreateDialogIndirectParamW`, as TaskDialog uses (D434) |
| edit, button, static, list box and drop-down combo box controls | user32 (`combo.rs` and its list box) |
| `SysListView32`, `SysTreeView32`, `ComboBoxEx32` | **not implemented**: comctl32 names them but registers nothing (`guest-dlls/comctl32/src/lib.rs`, `CLASSES`) |
| property sheets (`PropertySheetW`) | **not implemented** (pages can be created, but no sheet can show them) |
| file and folder listing, known folders | NT file calls; shell32 known folders, ID lists and an `IShellItem` (Task 22, D748) |
| `SHCreateItemFromParsingName`, `IShellItemArray` | **missing** |
| COM activation from `InprocServer32` | combase (`activate.rs`) over registry keys the prefix seeds (`crates/registry/src/seed.rs`) |
| font enumeration (ChooseFont) | gdi32 `EnumFontFamiliesExW` |
| printers, printer DCs, `DEVMODE`/`DEVNAMES` | **nothing**: winspool.drv is absent (D735), and gdi32's `CreateDCW` makes display DCs only |
| resources in a guest DLL (dialog templates as `.rc`) | **no**: windres is wired up only for guest test programs (D441), so the templates would be built in code |

## 4. Tiers

The dialog work is shared. One file-dialog engine serves `GetOpenFileName`,
`GetSaveFileName` and the COM classes. The `A` functions are conversions
over the `W` ones.

- **Tier A: what the two selected GUI targets reach.**
  - `GetOpenFileNameW`, `GetSaveFileNameW` and `CommDlgExtendedError`.
  - The `FileOpenDialog`/`FileSaveDialog` COM classes with the
    interfaces above, and their `InprocServer32` seed keys.
  - In shell32, `SHCreateItemFromParsingName` and `IShellItemArray`.
  - `ChooseColorW`, with hooks.
  - `PrintDlgW` and `PrintDlgExW`: see decision 3.
- **Tier B: what the two M9 candidates add.**
  - `GetOpenFileNameA`, `GetSaveFileNameA`, `ChooseColorA`.
  - `ChooseFontA/W`: a family, style and size list from
    `EnumFontFamiliesExW`, effects and a sample.
  - `PrintDlgA`.
- **Tier C: the rest of the documented exports, for "full".**
  - `FindTextA/W` and `ReplaceTextA/W`: modeless dialogs, the registered
    `FINDMSGSTRING` message, `IsDialogMessage` in the program's loop.
  - `GetFileTitleA/W`: a pure function.
  - `PageSetupDlgA/W` (printer-bound) and `PrintDlgExA`.
  - Custom templates (`*_ENABLETEMPLATE`, `*_ENABLETEMPLATEHANDLE`) for
    every dialog. None of the six programs uses them.
- **Left absent under every option.** Five undocumented exports:
  `LoadAlterBitmap`, `WantArrows`, `dwLBSubclass`, `dwOKSubclass` and
  `Ssync_ANSI_UNICODE_Struct_For_WOW`. No program imports them.

Relative size: tier A's file-dialog engine and its COM layer are the
bulk. `ChooseColor` and `ChooseFont` are each a self-contained dialog.
`FindText`/`ReplaceText` are small. The print family is small only under
decision 3's first option.

## 5. Decisions for the user

1. **Scope.**
   - (a) Tier A only.
   - (b) Tiers A and B: every comdlg32 call the M9 target set and its
     candidates make.
   - (c) A, B and C: all 21 documented functions.

   Whichever is chosen, comdlg32's chosen rows move from `POST` to M9,
   amending D735 and D224 as D744 did for gdiplus.

2. **The file dialog's form.**
   - (a) **A dialog of user32 controls now.** A folder list box, a file
     list box, a drop-down name combo, a filter combo and a drive or
     known-folder combo: the classic layout. It fits Notepad++'s
     window-tree assumptions directly.
   - (b) **An Explorer-style dialog**, after implementing `SysListView32`
     (with `SysHeader32`) and `ComboBoxEx32` in comctl32 first. These
     are large classes, but most real GUI programs need them anyway.

   Recommendation: (a) now, with (b) as a later replacement behind the
   same engine. The API results (`lpstrFile` layout, `nFileOffset`,
   `nFileExtension`, error codes, `IShellItem` results) are the same
   under both.

3. **Printing.** There is no printer support anywhere in minwine.
   - (a) **"No printers installed."** A minimal winspool: `EnumPrinters`
     returns none and `GetDefaultPrinter` fails. Then `PrintDlg` and
     `PrintDlgEx` give Windows' own answer for a machine with no printer
     (inferred: `FALSE` and `PDERR_NODEFAULTPRN`; a native run must
     check it, and whether Windows shows a message box first).
     Notepad++'s Print then does nothing, and SumatraPDF logs that
     `PrintDlgEx` failed.
   - (b) **Leave the print functions absent.** The click keeps ending the
     process, and the log names the function.
   - (c) **Real printing.** A winspool over CUPS, or print-to-PDF, with
     printer DCs in gdi32 and `PropertySheetW`. This is a project of its
     own.

   Recommendation: (a). It is the truthful state of a minwine machine,
   and it is not a success stub: the function reports failure, as Windows
   does.

4. **Evidence.** Most return values here can be observed on a Windows
   runner by a probe that drives the dialogs:
   - a hook or `IFileDialogEvents` that sets the name through `edt1` or
     `cmb13` (or `CDM_*`) and presses OK;
   - the `lpstrFile` layout, `nFileOffset`, `nFileExtension`,
     `FNERR_BUFFERTOOSMALL`'s required size, the `CDERR_*` and `FNERR_*`
     codes, `IShellItem` paths, and `ChooseColor`'s `rgbResult` and
     custom array.

   The prepared workflow would need the usual yes per run. Should the
   implementation wait for that run, or go ahead on Learn and the SDK
   headers, marking `inferred` and printing `observe` lines as D752 did?

## Native runs of t46_comdlg32 (D753, D756)

Each run's artifacts are filed unedited under `run-<id>/`, as
`.github/workflows/m9-comdlg32-windows.yml` uploads them: the build job's
folder (`t46-comdlg32-exe-<id>`: imports, hashes, source revision; the
exe itself is not committed, its hash is in `SHA256SUMS`) and the Windows
job's (`t46-comdlg32-windows-<id>`: stdout, stderr, exit code, printers).
Both runs ran on Windows Server 2025 (build 26100) with a default printer,
"Microsoft Print to PDF".

- `run-48376010093` (run 1): built from `3932bf82`. Exit -1073741819
  (0xC0000005); stdout empty, the buffered output lost with the fault.
- `run-48380222015` (run 2): built from `240d750f`. Exit -1073740771
  (0xC000041D, an exception in a callback) after `observe font mode 3`;
  the print, winspool, file-dialog and colour lines before it are D756's
  observations.
- `run-48385001354` (run 3): built from `128335fa`. Exit -1073740771
  (0xC000041D) again in `ChooseFontA`, right after `observe font A begins`,
  so the missing `lpszStyle` was not the cause; the lines before it are
  D757's observations.
- `run-48388330695` (run 4): built from `d3e07d3a`. All five `ChooseFontA`
  variants exited 0 in their own processes (variant 2 with one FAIL: the
  face); the case itself exited -1073740771 (0xC000041D) in the COM open
  test, right after `observe open options 0x1808`. D758 follows it.
- `run-48392081766` (run 5): built from `200bfc1e`. The first run to reach
  the case's end: exit 2 (`t46_comdlg32: 2 failures`), the `ChooseFontA`
  variant 2 face and the child `all before then com-open`, which ended
  in 0xC0000409 during `test_font`. D759 follows it.
- `run-48395097649` (run 6): built from `53bc5b5d`. Exit 2: the case's
  own process, without the calls that fault inside comdlg32, ran to its
  end; the child `color-fault then font` ended in 0xC000041D after
  ChooseColorW's fault left a live `#32770` window, and DllCanUnloadNow
  was S_FALSE after every object was released. D760 follows it.
- `run-48397794973` (run 7): built from `01c56310`. Exit 0,
  `t46_comdlg32: 0 failures`: every check holds on Windows, with the
  calls that fault inside comdlg32 in their own child processes (D760).
