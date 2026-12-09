# D753. M9 Task 46: comdlg32, the file, colour, font and print dialogs the M9 target set calls, and winspool.drv with no printers (amends D348, D735)

- **Status:** active
- **Recorded:** 2026-12-08
- **Milestone:** M9
- **Amended by:** D756
- **Superseded by:** —

**Decision.** comdlg32.dll and winspool.drv become guest DLLs and leave
D735's absent list.
- **comdlg32.dll** (`guest-dlls/comdlg32`, base `0x3FF8_2900_0000`)
  exports the functions that the selected M9 targets and the two M9
  candidates import. These are tiers A and B of the scoping note
  (`docs/m9-evidence/task46-comdlg32/README.md`):
  - the file dialogs: `GetOpenFileNameA/W`, `GetSaveFileNameA/W`;
  - the colour and font dialogs: `ChooseColorA/W`, `ChooseFontA/W`;
  - the print dialogs: `PrintDlgA/W`, `PrintDlgExW`;
  - `CommDlgExtendedError`;
  - the COM classes `CLSID_FileOpenDialog` and `CLSID_FileSaveDialog`,
    through `DllGetClassObject` and `DllCanUnloadNow`.
- **winspool.drv** (`guest-dlls/winspool`, base `0x3FF8_2A00_0000`)
  exports the seven functions SumatraPDF 3.6.1 imports, each at its
  Windows ordinal. They answer as a machine with no printer installed
  does.
- **shell32** gains `SHCreateItemFromParsingName`, and its items gain
  files as well as folders (amends D348).

Every other export of the two DLLs stays absent (D54, D735): a
fail-closed thunk for a static import, NULL from `GetProcAddress`.
Nothing is stubbed.

The user decided this on 2026-12-08, accepting the scoping note's four
recommendations:
- scope: tiers A and B;
- the file dialog built from user32's own controls now, with an
  Explorer-style dialog as a later replacement behind the same engine;
- printing: "no printers installed";
- evidence: implement on Learn and the SDK headers, marking what is
  inferred, as D752 did, with a native run prepared but not taken.

**Sources.**
- **doc**: a Microsoft Learn page: the function and structure pages of
  each function named, "Open and Save As Dialog Boxes", "Explorer-Style
  Hook Procedures", "Color Dialog Box", "Font Dialog Box", "Print Dialog
  Box", the `IFileDialog`, `IFileOpenDialog`, `IFileSaveDialog`,
  `IFileDialogCustomize`, `IFileDialogEvents` and
  `IFileDialogControlEvents` pages, and the winspool function pages.
- **SDK**: the constants, from llvm-mingw 20261006's `commdlg.h`,
  `dlgs.h`, `colordlg.h`, `cderr.h`, `shobjidl.h` and `winspool.h`.
- **layout**: the structure layouts, filed in
  `docs/m9-evidence/task46-comdlg32/layout-records.txt`. They come from
  those headers (`layout.c` beside it), with clang's `offsetof` on x64.
- **observed**: the export tables of comdlg32.dll and winspool.drv
  10.0.26100.9818 x64, from Microsoft's symbol server (as D749 did),
  filed beside the scoping note. Their sha256 values are
  `85945c3a…b4a883` and `e0cf6cc6…0b8f6`.
- **source**: Notepad++ 8.9.9 and SumatraPDF 3.6.1, read for behaviour
  only (the scoping note's §2).
- **inferred**: minwine's reading where none of these says. Each is
  marked so a native run can check it.

No Wine or ReactOS code was read. No native run was made.

## 1. Exports

comdlg32 exports these by name, as the observed table does. No program
imports comdlg32 by ordinal.
- `ChooseColorA`, `ChooseColorW`
- `ChooseFontA`, `ChooseFontW`
- `CommDlgExtendedError`
- `DllCanUnloadNow`, `DllGetClassObject`
- `GetOpenFileNameA`, `GetOpenFileNameW`
- `GetSaveFileNameA`, `GetSaveFileNameW`
- `PrintDlgA`, `PrintDlgW`, `PrintDlgExW`

Left absent: `FindTextA/W`, `ReplaceTextA/W`, `GetFileTitleA/W`,
`PageSetupDlgA/W` and `PrintDlgExA` (tier C), and the five undocumented
exports.

winspool exports, at the observed ordinals:
- `ClosePrinter` @144
- `DeviceCapabilitiesW` @186
- `DocumentPropertiesW` @189
- `GetDefaultPrinterW` @203
- `EnumPrintersW` @248
- `GetPrinterW` @294
- `OpenPrinterW` @303

SumatraPDF imports `GetDefaultPrinterW` by ordinal 203.

## 2. Where the work is done

All of it is in the guest. No new system call and no host bridge are
added.
- The dialogs are modal `#32770` dialogs, run by user32's dialog manager
  from templates comdlg32 builds in memory, as TaskDialog's are (D434).
  Guest DLLs carry no resources.
- The file list comes from `FindFirstFileW` and `FindNextFileW`.
- The font list comes from gdi32's `EnumFontFamiliesExW`.
- The pure rules live in a new host-tested `no_std` crate,
  `crates/commdlg`, over `crates/shell`'s `PathMatchSpec` and HLS
  conversions (D738, D740):
  - the filter strings;
  - the typed-name resolution;
  - the `lpstrFile` result and its offsets;
  - the default extension;
  - the buffer-too-small rule;
  - the colour dialog's arithmetic;
  - the font sizes.
- comdlg32 imports ntdll, kernelbase, user32, gdi32, combase, shell32
  and winspool.

## 3. The file dialog (`GetOpenFileName`, `GetSaveFileName`, the COM classes)

**Form.** One dialog engine serves all three ways in. The controls carry
the dialog IDs of `dlgs.h` (SDK), so that the `CDM_*` messages and hook
code find them:
- the current folder, as a read-only edit `stc1`;
- the "Look in" combo `cmb2`, holding the drives, the known folders and
  the places a program adds;
- the folder list box `lst2`;
- the file list box `lst1`;
- the file-name drop-down combo `cmb13`, whose edit child holds the name;
- the file-type combo `cmb1`;
- the read-only check box `chx1`, unless `OFN_HIDEREADONLY`;
- OK (`IDOK`, labelled "Open" or "Save");
- Cancel (`IDCANCEL`);
- Help (`pshHelp`), under `OFN_SHOWHELP`.

The labels are `stc2` (file types) and `stc3` (file name).

This meets what Notepad++ assumes of Windows' dialog:
- a `ComboBox` holding an `Edit` with empty text;
- the leftmost text push button is OK.

The layout is minwine's own (inferred: Windows' Vista-style dialog
differs). Double-clicking a folder, or typing a folder name and pressing
OK, enters the folder. Typing a pattern with `*` or `?` and pressing OK
filters by it, as Learn describes.

**Names (doc, with inferred details).** The typed name is resolved
against the current folder:
- relative or absolute;
- `.` and `..` are folded;
- `/` is read as `\`.

`OFN_ALLOWMULTISELECT` with `OFN_EXPLORER` takes several quoted names.
The default extension applies:
- `lpstrDefExt`, or under the COM interface `SetDefaultExtension`, is
  appended when the typed name has no extension;
- in a save, the current filter's first pattern gives the extension when
  it has a plain one (`*.txt`), as Learn describes for
  `SetDefaultExtension` (inferred for the flat API).

The checks:
- `OFN_FILEMUSTEXIST` and `OFN_PATHMUSTEXIST` refuse with a message box
  and keep the dialog open.
- `OFN_OVERWRITEPROMPT` asks Yes/No.
- `OFN_CREATEPROMPT` asks before accepting a missing file.
- `OFN_NOVALIDATE` skips all of them.

**Results (doc).**
- A single file: its full path in `lpstrFile`.
  - `nFileOffset` is the index of the name.
  - `nFileExtension` is the index after the last dot, or 0 when there is
    no extension (or, doc, the index of the terminating NUL when the name
    ends with a dot).
- Several files under `OFN_EXPLORER`: the folder, NUL, each name, NUL,
  and a second NUL. `nFileOffset` is the index of the first name;
  `nFileExtension` is 0.
- `lpstrFileTitle` gets the name when given.
- `nFilterIndex` gets the chosen filter, one-based.
- `OFN_READONLY` is set from the check box.
- `OFN_EXTENSIONDIFFERENT` is set when the extension differs from
  `lpstrDefExt`.
- When `lpstrFile` is too small: FALSE, `FNERR_BUFFERTOOSMALL`, and the
  size needed in characters, in its first two bytes (doc).

**Current directory.** GetOpenFileName and GetSaveFileName set the
process's current directory to the chosen file's folder.
`OFN_NOCHANGEDIR` keeps it in a save. Learn says that flag is ineffective
for GetOpenFileName, so the open dialog always moves it. The COM dialog
never changes the current directory: Notepad++'s source notes this, and
it is inferred.

**Hooks.** `OFN_ENABLEHOOK` under `OFN_EXPLORER` is supported as Learn's
"Explorer-style hook":
- The hook is a child dialog of the file dialog, made from an empty
  template and placed in it.
- It gets `WM_INITDIALOG` with the `OPENFILENAME`, then `WM_NOTIFY`
  with the `CDN_*` codes: `CDN_INITDONE`, `CDN_FOLDERCHANGE`,
  `CDN_SELCHANGE`, `CDN_TYPECHANGE` and `CDN_FILEOK`. A nonzero
  `DWLP_MSGRESULT` refuses OK.
- Its parent, the file dialog, answers the `CDM_*` messages:
  `GETSPEC`, `GETFILEPATH`, `GETFOLDERPATH`, `SETCONTROLTEXT`,
  `HIDECONTROL` and `SETDEFEXT`. `CDM_GETFOLDERIDLIST` answers -1
  (inferred).

Not built, each failing as below with one diagnostic line a process:
- a hook without `OFN_EXPLORER` (the old-style dialog's own procedure);
- `OFN_ENABLETEMPLATE` and `OFN_ENABLETEMPLATEHANDLE`;
- `OFN_ENABLESIZING`, which has no effect: the dialog has a fixed size
  (inferred harmless);
- `OFN_SHAREAWARE` share checks, never raised.

A refused call returns FALSE with `CDERR_INITIALIZATION`.

**Errors (doc, SDK).**
- A size other than 152 bytes, or `OPENFILENAME_SIZE_VERSION_400` (136),
  is `CDERR_STRUCTSIZE`. NULL is `CDERR_INITIALIZATION` (inferred).
- A NULL or zero-size `lpstrFile` is `CDERR_INITIALIZATION` (inferred).
- An initial name with characters a name cannot hold is
  `FNERR_INVALIDFILENAME`.
- Cancel and Escape give FALSE with error 0.

`CommDlgExtendedError` keeps its value per thread (inferred: Learn
says only that it returns the last error). The comdlg32 functions set it
to 0 when they succeed.

**The A functions** convert the structure and strings through the ANSI
code page in both directions, as Learn's `A`/`W` pairs do:
- the filter, custom filter, file, file title, initial folder, title and
  default extension;
- `lpstrFile`'s multi-select layout is converted name by name;
- `nFileOffset` and `nFileExtension` count bytes;
- the A hook gets the A structure.

## 4. The COM file dialog

`CLSID_FileOpenDialog` {DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7} and
`CLSID_FileSaveDialog` {C0B4E2F3-BA21-4773-8DBA-335EC946EB8B} are seeded
at registry level 12, in D460's shape:
- the class key's default value is "File Open Dialog" or "File Save
  Dialog" (inferred);
- `InprocServer32` is `%SystemRoot%\System32\comdlg32.dll` as
  `REG_EXPAND_SZ`;
- `ThreadingModel` is `Apartment` (inferred).

combase then finds them as it finds dinput8 (D319).

**One object** holds several interfaces:
- `IFileDialog` through `IFileOpenDialog` or `IFileSaveDialog`, as the
  class says;
- `IFileDialogCustomize`;
- `IOleWindow`, whose `GetWindow` gives the dialog while it shows and
  `E_FAIL` otherwise (inferred).

The objects are owned by a `handles::Table` (D682 item 6), and no call
holds its lock while calling the program.

**Methods (doc).**
- Options: `SetOptions`, `GetOptions`.
- Text and buttons: `SetTitle`, `SetOkButtonLabel`, `SetFileNameLabel`.
- Name: `SetFileName`, `GetFileName`.
- Types: `SetFileTypes` (once, before `Show`: `E_UNEXPECTED` after),
  `SetFileTypeIndex`, `GetFileTypeIndex` (one-based).
- Folders: `SetFolder`, `SetDefaultFolder`, `GetFolder`.
- `SetDefaultExtension`.
- Events: `Advise` and `Unadvise`, up to eight sinks, with cookies.
- `Show`:
  - `S_OK`, or `HRESULT_FROM_WIN32(ERROR_CANCELLED)` when cancelled;
  - `E_UNEXPECTED` while already showing.
- Results: `GetResult`, an `IShellItem` (`E_UNEXPECTED` before a
  result).
- `GetCurrentSelection`.
- `Close(hr)` ends the dialog so `Show` returns `hr`.
- `AddPlace` adds the folder to the "Look in" combo.
- `SetClientGuid`, `ClearClientData`.

Then:
- `IFileOpenDialog::GetResults` gives an `IShellItemArray`
  (comdlg32's own) with `GetCount`, `GetItemAt` and `EnumItems`.
  `GetSelectedItems` gives the current selection.
- `IFileSaveDialog::SetSaveAsItem` sets the folder and the name.

**Not built** (`E_NOTIMPL` and one diagnostic line):
- the property-store methods: `SetProperties`, `SetCollectedProperties`,
  `GetProperties`, `ApplyProperties`;
- `SetFilter`, deprecated per doc;
- `IShellItemArray`'s property methods and `BindToHandler`.

**Options.**
- `FOS_PICKFOLDERS`: the file list is hidden and OK takes the current
  folder, or the folder named.
- `FOS_ALLOWMULTISELECT`.
- `FOS_FILEMUSTEXIST`, `FOS_PATHMUSTEXIST`.
- `FOS_OVERWRITEPROMPT`, the save dialog's default (doc).
- `FOS_NOCHANGEDIR` has no effect: the dialog never changes the current
  directory.
- `FOS_NOVALIDATE`, `FOS_STRICTFILETYPES`.
- `FOS_FORCEFILESYSTEM`, `FOS_NOTESTFILECREATE`, `FOS_DONTADDTORECENT`,
  `FOS_FORCESHOWHIDDEN`, `FOS_NODEREFERENCELINKS` and the others are kept
  and answered by `GetOptions`. Only hidden files are affected:
  `FOS_FORCESHOWHIDDEN` shows them.

**Events (doc).**
- `OnFolderChanging`: a failure refuses the change.
- `OnFolderChange`, `OnSelectionChange`, `OnTypeChange`.
- `OnFileOk`: `S_OK` accepts; anything else keeps the dialog open.
- `OnOverwrite`: `FDEOR_ACCEPT` skips the prompt, `FDEOR_REFUSE` keeps
  the dialog open, `FDEOR_DEFAULT` prompts.
- `OnShareViolation` is never raised.
- The control events: `OnItemSelected`, `OnButtonClicked`,
  `OnCheckButtonToggled`.
- `OnControlActivating` is never raised: no menus are built.

**`IFileDialogCustomize` (doc).** Its controls are placed in a row below
the file name, in the order added, with `StartVisualGroup` giving a
label:
- check buttons, push buttons, text, edit boxes, separators;
- combo boxes and radio-button lists, with their items.

The methods work: `SetControlLabel`, `Get/SetControlState`
(`CDCS_ENABLED`, `CDCS_VISIBLE`), `Get/SetCheckButtonState`,
`Get/SetEditBoxText`, `Get/SetSelectedControlItem`,
`AddControlItem`, `RemoveControlItem`, `SetControlItemText` and
`Get/SetControlItemState`.

`AddMenu` and `EnableOpenDropDown` are not built (`E_NOTIMPL`).
`MakeProminent` and `EndVisualGroup` are accepted.

## 5. shell32 (amends D348)

`SHCreateItemFromParsingName(path, NULL, riid, ppv)` gives an
`IShellItem` of an existing file or folder:
- `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)` when it is not there (doc
  and inferred);
- `E_INVALIDARG` for NULL;
- a bind context is ignored.

Items name files as well as folders:
- a file component is item type `0x32` beside the folders' `0x31`
  (inferred: Windows' simple-item types);
- `GetAttributes` reads the disk: `SFGAO_FOLDER` only for a directory,
  `SFGAO_READONLY` for a read-only file.

D348's items for known folders are unchanged.

## 6. The colour dialog

**Form (inferred).** The classic dialog:
- 48 basic colours and 16 custom colours, as owner-drawn buttons;
- "Define Custom Colors >>";
- under `CC_FULLOPEN`, or once opened: the hue and saturation spectrum,
  the luminance bar, the colour/solid sample, edits for hue, saturation
  and luminance (0 to 240) and for red, green and blue, and "Add to
  Custom Colors".

The control IDs come from `colordlg.h`. `CC_PREVENTFULLOPEN` disables the
button.

**Inputs and results (doc).**
- `CC_RGBINIT` selects `rgbResult` initially.
- `lpCustColors` (16 `COLORREF`s) is read and written back on OK.
- `rgbResult` gets the colour.
- `CC_SOLIDCOLOR` and `CC_ANYCOLOR` are accepted. The sample shows the
  nearest solid colour, which on a true-colour screen is the colour
  itself.

The basic colours' values are minwine's (inferred).

**Hook.** `CC_ENABLEHOOK`'s hook gets every message first, as Learn's
`CCHookProc`: `WM_INITDIALOG` with the `CHOOSECOLOR`, and a nonzero
return skips the default processing. The registered messages
`COLOROKSTRING` and `SETRGBSTRING` work.

**Errors.**
- A size other than 72 bytes is `CDERR_STRUCTSIZE`.
- A NULL `lpCustColors` is `CDERR_INITIALIZATION` (inferred).
- Templates are refused as in §3.

## 7. The font dialog

**Form (inferred).** The classic dialog:
- the face combo `cmb1`, a simple combo with its list shown;
- the style combo `cmb2`;
- the size combo `cmb3`;
- under `CF_EFFECTS`: Strikeout (`chx1`), Underline (`chx2`) and the
  colour combo `cmb4`;
- the sample `stc5`;
- the script combo `cmb5`, unless `CF_NOSCRIPTSEL`.

The faces are those `EnumFontFamiliesExW` gives for `DEFAULT_CHARSET`:
- `@` vertical faces are left out under `CF_NOVERTFONTS`;
- `CF_FIXEDPITCHONLY`, `CF_TTONLY`, `CF_SCALABLEONLY` and
  `CF_NOVECTORFONTS` filter them;
- the styles are Regular, Italic, Bold and Bold Italic.

The sizes are the classic TrueType list (8, 9, 10, 11, 12, 14, 16, 18,
20, 22, 24, 26, 28, 36, 48, 72; inferred), limited by `CF_LIMITSIZE`'s
`nSizeMin`/`nSizeMax` (doc).

**Inputs and results (doc).**
- `CF_INITTOLOGFONTSTRUCT` selects `lpLogFont`'s face, style and size;
  `CF_USESTYLE` selects `lpszStyle`.
- On OK:
  - `lpLogFont` is filled (`lfHeight` from the size at the screen's
    DPI);
  - `iPointSize` is in tenths;
  - `rgbColors` is set;
  - `nFontType` is `SCREEN_FONTTYPE` with `BOLD_FONTTYPE`,
    `ITALIC_FONTTYPE` or `REGULAR_FONTTYPE`;
  - `lpszStyle` is set under `CF_USESTYLE`.
- `CF_FORCEFONTEXIST` refuses a typed face that is not listed.
- `CF_PRINTERFONTS` or `CF_BOTH` add nothing, as there is no printer
  (§8). `CF_PRINTERFONTS` alone fails with `CFERR_NOFONTS`.
- `CF_LIMITSIZE` with `nSizeMax < nSizeMin` is `CFERR_MAXLESSTHANMIN`.
- `CF_APPLY` shows Apply (`psh3`), which reaches the hook only.

**Hook and errors.** These are as in §6:
- `CF_ENABLEHOOK`'s hook gets messages first;
- `WM_CHOOSEFONT_GETLOGFONT` answers the current choice;
- a size other than 104 bytes is `CDERR_STRUCTSIZE`;
- a NULL `lpLogFont` is `CDERR_INITIALIZATION`;
- templates are refused.

## 8. Printing: no printer installed

minwine has no printers: no spooler, no printer DC. winspool answers as
a machine with none installed (doc for each function's failure;
inferred that these are the failures Windows picks with no printer):
- `EnumPrintersW` with level 1, 2, 4 or 5 succeeds with
  `*pcbNeeded = 0` and `*pcReturned = 0`. Other levels fail with
  `ERROR_INVALID_LEVEL`.
- `GetDefaultPrinterW` fails with `ERROR_FILE_NOT_FOUND`, as Learn says
  for no default printer.
- `OpenPrinterW` fails with `ERROR_INVALID_PRINTER_NAME`. NULL opens the
  local print server on Windows, which is not built here; that also
  fails with `ERROR_INVALID_PRINTER_NAME` (inferred).
- `ClosePrinter` and `GetPrinterW` fail with `ERROR_INVALID_HANDLE`, as
  no handle can exist.
- `DocumentPropertiesW` and `DeviceCapabilitiesW` return -1 with
  `ERROR_INVALID_PRINTER_NAME`.

comdlg32 asks winspool: `GetDefaultPrinterW` fails and `EnumPrintersW`
lists none, so:
- **`PrintDlgW`/`A`**: FALSE with `PDERR_NODEFAULTPRN`, with or without
  `PD_RETURNDEFAULT`. No dialog shows. Windows may show a message box
  offering to add a printer before failing (inferred, for the native run
  to check). minwine shows none.
- **`PrintDlgExW`**: `E_FAIL` with `PDERR_NODEFAULTPRN` (inferred:
  Learn lists `E_FAIL` among the failures).
- `PD_RETURNDEFAULT` with `hDevMode` or `hDevNames` set is
  `PDERR_RETDEFFAILURE` (doc).
- A wrong size is `CDERR_STRUCTSIZE`, and for `PrintDlgEx`
  `E_INVALIDARG`. NULL is `E_POINTER` for `PrintDlgEx`.

So Notepad++'s Print does nothing, and SumatraPDF logs that
`PrintDlgEx` failed: both programs' own handling of a machine without a
printer. This is not a success stub: every function reports the failure
Windows reports for that state.

## 9. Ledger

comdlg32's tier-A and tier-B functions, and the seven winspool
functions, move from `POST` (`absent-comdlg32`, `absent-winspool`) to
M9 under new rules `t46-comdlg32` and `t46-winspool`.

Each DLL's other rows stay `POST` under their absent rules: tier C, and
the remaining 250 winspool exports.

`SHCreateItemFromParsingName` joins rule `t46-shell` if it exists, or a
new `t46-shell-item` rule.

## 10. Tests and evidence

**The case.** A self-checking case, `t46_comdlg32` (`oracle = no`), drives
each dialog the way a person would:
- from a hook, or from the COM events, it sets controls and presses OK
  or Cancel;
- it prints the results and the errors;
- it prints `observe` lines where Windows' answer is inferred.

**The native run.** A workflow that runs the same program on Windows,
`m9-comdlg32-windows.yml`, is prepared but not run: it needs the user's
yes per run (CLAUDE.md).

## What this rules out

- Success stubs for any function: a print dialog never claims a printer.
- Loading Microsoft's comdlg32 or winspool.
- Resources inside the guest DLLs: the templates are built in code.
- An Explorer-style dialog over `SysListView32`. That is a later
  replacement behind the same engine, needing comctl32's list view first.
