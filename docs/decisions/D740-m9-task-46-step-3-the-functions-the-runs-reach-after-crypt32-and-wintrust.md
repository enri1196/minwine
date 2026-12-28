# D740. M9 Task 46 step 3: the functions the runs reach after crypt32 and wintrust

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D798, D1324, D1416, D1445, D1467
- **Superseded by:** —

**Decision.** After crypt32 and wintrust (D739), Task 46 step 3 runs
SumatraPDF and Notepad++ again and implements the function each stops at,
as step 2 did (D738), until the program passes, reaches ws2_32 or another
absent DLL (D735), reaches something that needs the user's decision, or
has had about eight rounds. This entry lists the functions implemented and
their rules. The rounds are in `docs/m9-evidence/task46-step3/README.md`.

Sources. "doc" means a Microsoft Learn page (retrieved 2026-12-07: the
page of each function named). "inferred" means a reading of how Windows
is built or behaves that no native run has shown, kept as minwine's
choice until a run checks it. No Wine or ReactOS code was read. No native
run was made (none is authorised for this step).

### 1. version.dll: `GetFileVersionInfoW`, `GetFileVersionInfoSizeW`, `VerQueryValueW`

Notepad++ 8.9.9 imports these three from version.dll and reaches
`GetFileVersionInfoSizeW` once its signature check passes (round 2).
kernelbase already has `GetFileVersionInfoW` and `GetFileVersionInfoSizeW`
(D181), and `api-ms-win-core-version-l1-1` is hosted by kernelbase in the
26100 schema (`api/apiset.txt`), so version.dll exports the two as
forwarders to kernelbase, at ordinals 9 and 8. On Windows version.dll has
its own entry points there (inferred); a forwarder differs only to a
program that reads version.dll's export table. The ordinals follow the
alphabetical order that gives `VerLanguageNameA/W` the 14 and 15 native run
r1 of `m9_uilang_probe` showed (D667 item 1): inferred for the others.

`VerQueryValueW(pBlock, lpSubBlock, lplpBuffer, puLen)` is new, in
kernelbase (the API set's host), and version.dll forwards it at ordinal
17. `VerQueryValue*` were `later` rows of D181's plan; this one moves to
M9 under Task 46. The rules:
- The block is the `VS_VERSIONINFO` that `GetFileVersionInfoW` copied
  (doc). Each node is `wLength`, `wValueLength`, `wType` and a
  NUL-terminated key, then its value and its children, each 4-aligned from
  the block's start (doc: the `VS_VERSIONINFO`, `StringFileInfo`,
  `StringTable`, `String`, `VarFileInfo` and `Var` pages).
- `lpSubBlock` is split at backslashes, empty parts ignored, so `\` is the
  root (doc). Keys are compared without regard to case (inferred).
- Found: `*lplpBuffer` points at the node's value inside the block and
  `*puLen` is `wValueLength`: characters for a text value (`wType` 1),
  bytes for a binary one (doc), 52 for the root's `VS_FIXEDFILEINFO`; TRUE.
  A node with no value gives a pointer at where its value would be and a
  length of 0, TRUE (inferred).
- Not found, or a node that runs past its parent or the block: FALSE,
  nothing written (doc: "zero if the specified name does not exist or the
  specified resource is not valid"); the last error is not set
  (inferred). A NULL `pBlock` or `lpSubBlock` is FALSE (inferred).
- The parser is `pe_core::resource_file::query_value`, host-tested.

### 2. kernel32: `GetPrivateProfileSectionNamesW` and `GetPrivateProfileIntW`

Notepad++'s NppConverter plugin (`plugins\NppConverter\NppConverter.dll`,
shipped with 8.9.9) imports both and reaches `GetPrivateProfileSectionNamesW`
when Notepad++ loads it (round 3). They are kernel32's own:
`api-ms-win-core-privateprofile-l1-1` is hosted by kernel32 in the 26100
schema. The profile family was `later` (`api/scope.txt`); these two move
to M9 under Task 46, the rest stays `later`.
- The file (doc): a name with no backslash, slash or colon is in the
  Windows directory (`GetWindowsDirectoryW`); NULL is `win.ini` there; any
  other name is opened as given. It is read whole at each call, shared
  for reading and writing (inferred). A file that cannot be opened has no
  sections and no keys.
- The text (inferred): UTF-16 LE after a byte-order mark, UTF-8 after a
  UTF-8 mark, else the ANSI code page.
- Lines (`rtl::profile`): trimmed of spaces and tabs; `[name]` starts a
  section (to the `]` or the line's end); `key=value` lines belong to the
  section above; names compare without regard to case (doc); the first
  section and key of a name win (inferred). No comment syntax (inferred: a
  `;x=1` line is key `;x`).
- `GetPrivateProfileSectionNamesW(buffer, nSize, file)` (doc): the names,
  each NUL-terminated, then a NUL; the count without the final NUL. When
  they do not fit, `nSize - 2`, the list cut and ending in two NULs (doc
  for the count; the cut inferred). NULL buffer: 0 (inferred).
- `GetPrivateProfileIntW(section, key, default, file)` (doc): the
  default when the key is not found; else the value (one pair of outer
  quotes removed, doc for `GetPrivateProfileString`) read as an optional
  sign and decimal digits, or hexadecimal ones after `0x`, to the first
  other character, wrapping to 32 bits (inferred). NULL section or key:
  the default (inferred).
- The registry's `IniFileMapping` is not consulted (`limit
  profile-ini-mapping`): Windows maps some system files (win.ini,
  system.ini) to the registry; a program's own file is read from disk on
  both.

### 3. kernelbase: `RegisterApplicationRestart`, `UnregisterApplicationRestart`, `GetApplicationRestartSettings`

Notepad++ imports all three and reaches `GetApplicationRestartSettings`
at start-up (round 4). They are kernelbase's (`api-ms-win-core-windowserrorreporting`
is hosted by kernelbase in the 26100 schema); kernel32 forwards them. They
were `later` rows; they move to M9 under Task 46. minwine has no Restart
Manager and no error reporting, so a registration is only kept for the
process and reported back, as `WerSetFlags` keeps its flags (D738 item 10);
nothing ever restarts a program (inferred: what Windows does with it
needs a crash, a hang or an update, none of which minwine signals).
- `RegisterApplicationRestart(line, flags)` (doc): keeps the line (NULL
  is empty) and the flags, `S_OK`; a line longer than
  `RESTART_MAX_CMD_LINE` (1024) characters is `E_INVALIDARG` (doc), and so
  are flags outside `RESTART_NO_CRASH | NO_HANG | NO_PATCH | NO_REBOOT`
  (inferred). A later call replaces the earlier one (inferred).
- `UnregisterApplicationRestart()` (doc): forgets it, `S_OK` even when
  nothing was registered (inferred).
- `GetApplicationRestartSettings(hProcess, buffer, pcchSize, pdwFlags)`
  (doc): this process's registration; not registered:
  `HRESULT_FROM_WIN32(ERROR_NOT_FOUND)` (doc); a buffer smaller than the
  line and its NUL: `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)` and
  the size needed (doc), a NULL buffer the same (inferred); a NULL
  `pcchSize` `E_INVALIDARG` (inferred). A handle that is not a process's:
  the query's error as an HRESULT; another process's registration lives
  in that process: `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)` (`limit
  restart-other-process`), as for `WerGetFlags` (D738 item 10).

### 4. shlwapi: `PathMatchSpecW`

Notepad++ imports it and reaches it at start-up (round 5). It is
shlwapi's alone on Windows (no API set holds it). It was a `later` row;
it moves to M9 under Task 46. The logic is `shell::matchspec`:
- `PathMatchSpecW(pszFile, pszSpec)` (doc: "MS-DOS wild card match"):
  TRUE when the name matches one of `pszSpec`'s patterns, separated by
  `;`, each with its leading spaces skipped (inferred, the form
  `PathMatchSpecExW`'s `PMSF_MULTIPLE` documents). `*` matches any run of
  characters, `?` one character, the rest without regard to case
  (inferred: case-insensitive as file names are).
- `*.*` matches every name, with a dot or without (inferred: the DOS
  convention). An empty pattern matches nothing (inferred). NULL is FALSE
  (inferred).

### 5. shlwapi: `AssocQueryStringW`, the command string

Notepad++ imports it and reaches it while it builds its menus (round 6):
`isAssoCommandExisting` (`MISC/Common/Common.cpp`, tag v8.9.9) asks
`AssocQueryString(ASSOCF_VERIFY | ASSOCF_INIT_IGNOREUNKNOWN,
ASSOCSTR_COMMAND, <the file's extension>, NULL, buffer, &len)` to enable
"Open in default viewer" when the extension has a command that is not
Notepad++'s. It was a `later` row; it moves to M9 under Task 46, for
`ASSOCSTR_COMMAND` only. On Windows it wraps `IQueryAssociations` (doc);
minwine reads the same registry keys directly (`HKEY_CLASSES_ROOT`, the
merged view kernelbase gives, D307), with no COM object:
- `pszAssoc` (doc's four forms, `shell::assoc`): `.ext` names the class
  in the key's default value (its ProgID), or the extension key itself
  when that is empty (inferred); `{GUID}` is `CLSID\{GUID}`; with
  `ASSOCF_OPEN_BYEXENAME`, `Applications\<name>`; anything else is a
  ProgID.
- The verb: `pszExtra` when given (doc: "typically ... a Shell verb such
  as open"); else the first verb of the class's `shell` default value (a
  comma list), else `open` (inferred).
- The command: the default value of `<class>\shell\<verb>\command`,
  `REG_EXPAND_SZ` expanded (inferred, as `RegGetValue` does).
- A missing extension key, class, verb or command:
  `HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION)` (inferred: the error the
  association functions use for an unregistered type). A fresh minwine
  prefix registers no extension, so Notepad++ leaves the item disabled, as
  on a Windows machine with no viewer for the type.
- Output (doc): NULL `pszOut` gives `S_FALSE` and the size with the NUL;
  a short buffer with `ASSOCF_NOTRUNCATE` gives `E_POINTER` and the size;
  without it the string is cut to fit, NUL-terminated, and `S_OK` with
  the count written (inferred), a zero-size buffer `E_POINTER`. NULL
  `pszAssoc` or `pcchOut`: `E_INVALIDARG` (inferred).
- `ASSOCF_VERIFY` (doc: "verify that data is accurate") is not acted on:
  the command is returned without checking that its program exists
  (`limit assoc-verify`); `ASSOCF_INIT_IGNOREUNKNOWN` needs nothing, since
  minwine never falls back to the `Unknown` class (`limit
  assoc-unknown`). Other `ASSOCSTR` values: `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)`
  (`limit assoc-strings`).

### 6. `GetStringTypeExW` (kernelbase) and `GetStringTypeExA` (kernel32)

Notepad++ imports both and reaches `GetStringTypeExW` once its window is
up and text is typed (round 7). `api-ms-win-core-string-l1-1-0` (the W
form) is hosted by kernelbase and `api-ms-win-core-localization-ansi`
(the A form) by kernel32 in the 26100 schema; kernel32 forwards the W
form. They were `later` rows; they move to M9 under Task 46.
- `GetStringTypeExW(Locale, dwInfoType, src, cch, out)`: `GetStringTypeW`'s
  answer (D206), the locale unused: Learn says the locale "is only used to
  perform string conversion to Unicode" and the types "do not vary on a
  locale basis" (doc, `GetStringTypeA`'s page).
- `GetStringTypeExA`: one type per byte (doc: `lpCharType` has `cchSrc`
  elements), each byte the type of the character it belongs to in the
  process's ANSI code page (`rtl::bytechar`): code page 1252 byte by byte,
  UTF-8 every byte of a sequence its character's, a malformed byte
  U+FFFD (inferred). minwine's locales all use the process's ANSI code
  page (D210), so the locale's code page is that one. The same buffer for
  source and types is `ERROR_INVALID_PARAMETER` (doc).

### Where the programs end

The rounds are in `docs/m9-evidence/task46-step3/README.md`.
- **Notepad++ 8.9.9** passes every functional check of its script after
  round 7: fixture A is saved as expected, `session.xml` lists A and B,
  and the second instance hands over and exits 0. The first instance
  exits 70 instead of 0. Diagnosed (round 8): its Find dialog uses an
  `msctls_trackbar32` control, which minwine's comctl32 does not register
  (D372, D440), so `CreateDialogParam` fails; Notepad++ throws, catches it
  in `wWinMain`, runs its recovery and returns the wParam of the message it
  was dispatching. The trackbar class is the next stop: comctl32 work of
  D440's kind, left for the user to place.
- **SumatraPDF 3.6.1** passes crypt32 and then ends with exit 1 in both
  runs, right after `InitCommonControlsEx`. Its source (tag 3.6.1rel) says
  why, though no diagnostic run confirmed it: the next call is
  `GdiplusStartup`, a delay-load import of `gdiplus.dll` (GDI+), which
  minwine does not ship and D735 left off the absent list; the delay-load
  failure reaches the crash handler step 3 lets it install, which ends the
  process with `TerminateProcess(..., 1)`. GDI+ is a new DLL: the user's
  decision.
- The real files verify inside minwine (`WinVerifyTrust` 0 for
  `notepad++.exe`, `updater\GUP.exe` and SumatraPDF, the evidence's
  `probe/`).

### What this rules out

Success stubs for any of these functions. A restart that minwine
performs. The registry's `IniFileMapping`, the `Unknown` class and the
association strings other than the command. The trackbar class and GDI+
in this step.
