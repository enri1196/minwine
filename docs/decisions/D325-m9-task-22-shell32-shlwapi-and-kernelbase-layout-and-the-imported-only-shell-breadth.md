# D325. M9 Task 22: shell32, shlwapi and kernelbase layout, and the imported-only shell breadth

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D348, D435, D748, D1450
- **Superseded by:** —

**Decision.** Task 22 adds two guest DLLs and extends kernelbase:
`shell32.dll` implements the known-folder functions (D326), `shlwapi.dll`
forwards its `Path*` helpers to kernelbase and keeps `PathIsDirectoryA/W`,
and kernelbase implements the `Path*` helpers (A and W) and every
`PathCch*` function of its ledger rows (D327). Shell functions that the
approved programs import but that Task 22 does not own stay missing
exports: a static import of one binds to the loader's logging thunk and
`GetProcAddress` answers NULL. No success stub stands in for a desktop
shell, file associations or shell execution. Every layout fact below is
from the native probe runs r1 and r2 (`docs/m9-evidence/task22-shell-probe-r{1,2}-windows/`,
the `m9-inherit-windows` workflow on Windows Server 2025, build
10.0.26100.33674); the user approved the runs and the downloads below on
2026-11-16.

**The DLLs** (the exports family). On Windows Server 2025 shell32 exports
every known-folder function as its own code, shlwapi has its own copy of
each `Path*` helper, kernelbase a second copy (the one
`api-ms-win-core-shlwapi-legacy-l1-1-0` and
`api-ms-win-downlevel-shlwapi-l1-1-0` reach), kernel32 exports none of
them, and `PathIsDirectoryA/W` is shlwapi's alone. Run r2 called every
`Path*` case of the probe through both copies on the same inputs and found
no difference in result or buffer (no `kbdiff` line in 16,201). So minwine
keeps one implementation, in kernelbase, and shlwapi forwards to it; the
only observable difference is that `GetProcAddress` gives the same address
for both, which no program can rely on. `PathCch*` is kernelbase's only
(`api-ms-win-core-path-l1-1-0`), as on Windows. `api/apiset.txt` already
maps both API sets to kernelbase. shell32 keeps the known-folder functions
itself; Windows 10 moved them to `windows.storage.dll`, which no program
imports directly and which this task does not add.

**What shell32 exports.** `SHGetKnownFolderPath`, `SHSetKnownFolderPath`,
`SHGetFolderPathA/W` and `SHGetSpecialFolderPathA/W`: the functions the
approved programs reach and their direct relatives. The four ID-list and
shell-item functions among Task 22's rows, `SHGetKnownFolderIDList`,
`SHGetKnownFolderItem`, `SHGetFolderLocation` and
`SHGetSpecialFolderLocation`, are not exported: an ID list or an
`IShellItem` is only useful through the shell namespace
(`SHGetPathFromIDList`, `IShellFolder`, `SHBrowseForFolder`), which minwine
does not have, and no approved program imports them. They stay `missing`
in the ledger, owned by Task 22, so that the gap is visible rather than
answered by an object that cannot be used.

**Imported-only breadth.** The user approved downloading the four selected
GUI targets' pinned archives to read their import tables (manifest sha256
checked; nothing run): Notepad++ 8.9.9 portable, SumatraPDF 3.6.1, OpenTTD
15.3, Chocolate Doom 3.1.1. With the corpus (`tests/corpus/bin`), the
shell imports are:

- reached and Task 22's: `SHGetKnownFolderPath` (corpus `bat`, `fd`;
  Chocolate Doom's glib), `SHGetFolderPathW` (all four targets),
  `PathAppendW`, `PathCanonicalizeW`, `PathCombineW`, `PathFileExistsA/W`,
  `PathFindExtensionW`, `PathFindFileNameW`, `PathGetDriveNumberW`,
  `PathIsDirectoryW`, `PathIsRelativeA/W`, `PathIsUNCW`,
  `PathRemoveExtensionW`, `PathRemoveFileSpecW` (Notepad++, its plugins and
  updater, Chocolate Doom's libmpg123, corpus `jq`), `PathCchCombineEx`,
  `PathCchSkipRoot` (corpus python);
- imported, not Task 22's (ledger `POST`), left missing: shell32
  `CommandLineToArgvW`, `DragAcceptFiles`, `DragFinish`, `DragQueryFileW`,
  `DragQueryPoint`, `SHAddToRecentDocs`, `SHBrowseForFolderW`,
  `SHChangeNotify`, `SHCreateDirectoryExW`, `SHCreateItemFromParsingName`,
  `ShellExecuteA`, `ShellExecuteW`, `ShellExecuteExW`, `Shell_NotifyIconW`,
  `SHFileOperationW`, `SHGetFileInfoW`, `SHGetMalloc`,
  `SHGetPathFromIDListW`, `SHOpenFolderAndSelectItems`,
  `SHParseDisplayName`; shlwapi `AssocQueryStringW`, `ColorAdjustLuma`,
  `ColorHLSToRGB`, `ColorRGBToHLS`, `PathCompactPathExW`,
  `PathCreateFromUrlW`, `PathIsNetworkPathW`, `PathMatchSpecW`,
  `PathStripPathW`. Which of them a target's end state reaches is Task
  46's to find and close (or to move into a task by a new entry); this
  entry only records that they are imported.

The import list is `target/m9/task-22/targets/shell-imports.tsv`, made
with `x86_64-w64-mingw32-objdump -p` from the extracted archives; the
archives are not committed.

**Rules out.** A shell32 or shlwapi export that returns success without
doing the work (`ShellExecute*` opening nothing, a drag-and-drop or tray
call that pretends); a second, diverging implementation of the `Path*`
helpers in shlwapi.
