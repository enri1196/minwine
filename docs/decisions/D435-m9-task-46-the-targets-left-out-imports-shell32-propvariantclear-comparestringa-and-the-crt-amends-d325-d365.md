# D435. M9 Task 46: the targets' left-out imports: shell32, PropVariantClear, CompareStringA and the CRT (amends D325, D365)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D890, D1487, D1463, D1448
- **Superseded by:** —

minwine now exports the static imports of D242's selected targets that
earlier tasks left out, each of which ended the process through its logging
thunk: shcore's `CommandLineToArgvW` (shell32 forwards to it), shell32's
`DragAcceptFiles`, `DragQueryFileW`, `DragQueryPoint` and `DragFinish`,
combase's `PropVariantClear` (ole32 forwards to it), kernelbase's
`CompareStringA` (kernel32 forwards), and ucrtbase's `_strrev`, `_strlwr`,
`_strupr`, `_ismbblead`, `__p__acmdln`, `_wrename` and `_assert`. They are
Task 46's rows in the M9 ledger (family `target-blockers`). Delivering
WM_DROPFILES from a real drop is left for later. The power functions the same
targets import are D436's.

**Context.** `x86_64-w64-mingw32-objdump -p` on the extracted targets
(`target/m9/task-22/targets/`, nothing run):

| function | imported by |
|---|---|
| CommandLineToArgvW | chocolate-doom.exe, SumatraPDF |
| DragAcceptFiles | SDL2.dll (Chocolate Doom), SumatraPDF |
| DragQueryFileW, DragFinish | SDL2.dll, Notepad++, SumatraPDF |
| DragQueryPoint | Notepad++ |
| PropVariantClear (ole32) | SDL2.dll |
| CompareStringA | SDL2.dll |
| _strlwr, _strrev, _strupr | SDL2.dll (api-ms-win-crt-string) |
| _wrename, _ismbblead, __p__acmdln, _assert | chocolate-doom.exe (api-ms-win-crt-filesystem, -multibyte, -runtime) |

D325 recorded the shell32 names as imported and not Task 22's, for Task 46
to close; D365 left `PropVariantClear` out until a target reached it; the CRT
names were M8 rows nobody owned (msvcrt's `_assert` was done under D178;
ucrtbase's was not).

**shcore and shell32: CommandLineToArgvW.**
- Windows 10 keeps it in shcore: `api-ms-win-downlevel-shell32` and
  `api-ms-win-shcore-obsolete` map there (`api/apiset.txt`). One
  implementation lives in shcore and shell32's export is a forwarder, as
  D325 did for the `Path*` helpers; whether Windows' shell32 export is a
  forwarder or a copy was not observed, and only `GetProcAddress`'s address
  could tell them apart. shcore now imports kernelbase (`LocalAlloc`,
  `GetModuleFileNameW`) and shell32 imports user32 (below); xtask's import
  directions say so.
- The splitting is `shell::argv` (host-tested). The program name is read
  without escapes: from a leading quote to the next quote (what follows the
  closing quote starts the next argument), else to the first space or tab;
  a leading blank gives an empty name (D37 quotes argv[0] only with a space
  or tab). The other arguments follow Learn's three backslash rules; inside
  quotes, a quote followed by another gives one literal quote and ends the
  quoted part. That last rule is where it differs from the CRT's splitter
  (`crt::argv`, the 2008 rule, which stays quoted): Learn's own CRT example
  `a"b"" c d` is one argument for the CRT and three here. Wine 11.22 gives
  the same results on every argument line of `shell_argv_drop` (goldens).
- An empty line gives the module's path (`GetModuleFileNameW(NULL)`) as the
  only argument (Learn). A NULL `pNumArgs` is NULL with
  ERROR_INVALID_PARAMETER (the oracle's answer). The result is one
  `LocalAlloc` block, the pointers then the strings, with `argv[argc]`
  NULL, so `LocalFree` frees it all. A NULL line is read and faults;
  Windows' answer was not observed.

**shell32: the HDROP functions** (`shell::drop` for the list walking).
- An HDROP is a global memory handle holding a DROPFILES block; the names are
  read in place, bounded by `GlobalSize`. ANSI names (`fWide` 0) are
  converted through the ANSI code page. A handle that does not lock gives 0
  (FALSE); Wine faults on a NULL handle, so no golden covers it.
- DragQueryFileW: 0xFFFFFFFF counts the names; with a NULL buffer it returns
  a name's length; else it copies at most `cch` - 1 characters and a NUL and
  returns the characters copied, as Learn says. Wine 11.22 returns the
  name's whole length there, so the short-buffer case is the self-checking
  `shell_selfcheck`, not a golden.
- DragQueryPoint copies the point and answers TRUE when `fNC` is 0.
  DragFinish frees the handle (`GlobalFree`).
- DragAcceptFiles sets or clears WS_EX_ACCEPTFILES with
  `GetWindowLongPtrW`/`SetWindowLongPtrW` (so the style messages are sent),
  and does nothing for a window that does not exist.

**Left for later: WM_DROPFILES from a real drop.** A drop onto a minwine
window reaches no program yet. It needs SDL's drop events decoded in
`sys::sdl` and carried as `WindowEvent`s, the host paths turned into Windows
paths of the prefix namespace (D97; a path outside the mapped drives has no
name yet), the target window and its WS_EX_ACCEPTFILES ancestor found at the
drop point, and the DROPFILES block allocated in guest memory on the window's
thread before WM_DROPFILES is posted, through a new private message that
user32 serves. That is several new pieces across sys, platform, the runtime
and user32, not a modest slice of this batch, so DragAcceptFiles is `partial`
(the style only) until then. OLE drag and drop (D365's DoDragDrop within a
thread) is unchanged.

**combase: PropVariantClear** (`com::propvariant` for the type rules).
- It frees what the value owns and zeroes the PROPVARIANT: BSTRs with the
  BSTR code, VT_LPSTR, VT_LPWSTR, VT_CLSID and BLOB data with CoTaskMemFree,
  interfaces (VT_UNKNOWN, VT_DISPATCH, the stream and storage types)
  released, VT_CF's CLIPDATA and VT_VERSIONED_STREAM's block and stream,
  vectors (their elements by type, then the array), and SAFEARRAYs of the
  automation types through oleaut32's `SafeArrayDestroy`, which combase
  loads at the first one (it does not import oleaut32). The elements of a
  vector of PROPVARIANTs are cleared one by one, their results not kept
  (Wine's order), at most 64 levels deep. NULL is S_OK.
- An unknown type is STG_E_INVALIDPARAMETER, the documented error, and the
  PROPVARIANT is zeroed all the same, as the oracle Wine 11.22 does
  (`com_propvariant` goldens). VT_BYREF types are cleared without freeing
  what they point to: Wine refuses VT_BYREF|VT_I4, which PROPVARIANT's
  documentation lists, so the case leaves VT_BYREF out; Windows' answer was
  not observed. VT_CF and VT_VERSIONED_STREAM are not exercised by a test.

**kernelbase: CompareStringA.** Both strings (a count is bytes, a negative
count NUL-terminated, embedded NULs of a counted string kept) are widened
through the locale's ANSI code page, or the process's with
LOCALE_USE_CP_ACP (D314), then compared by CompareStringW with its checks;
LOCALE_USE_CP_ACP is taken off the flags it passes on. Every locale minwine
has (English-US and the invariant locale) has code page 1252, so a process
whose manifest selects UTF-8 has its strings read as 1252 unless it passes
LOCALE_USE_CP_ACP; what Windows does there was not observed. A NULL string
is ERROR_INVALID_PARAMETER before anything else (Wine's order). Wine accepts
the undefined flag 0x10000000 that CompareStringW refuses with
ERROR_INVALID_FLAGS (CompareStringW's existing check, unchanged), so no
golden covers bad flags.

**ucrtbase: the CRT rows.** Logic that the host can test lives in
`crates/crt` (`classification::mbb_lead`); the rest is guest code over
existing helpers.
- `_strrev` reverses the bytes in place and does not check its argument
  (Learn names parameter validation for `_mbsrev` only). `_strlwr` and
  `_strupr` map each byte through the locale's `tolower`/`toupper`; NULL is
  the invalid-parameter path (NULL and EINVAL).
- `_ismbblead` answers 1 for a lead byte of the multibyte code page, which
  UCRT sets to the ANSI code page at startup ("Code pages", Learn), from
  D210's DBCS table; minwine has no `_setmbcp`, so it stays that. UCRT's
  type tests combine with `||`, hence 1; msvcrt and Wine return the mask
  (4). The goldens print only nonzero or not.
- `__p__acmdln` points at `_acmdln`, which holds `GetCommandLineA`'s buffer
  from the first call (UCRT sets it at startup; the value is the same).
- `_wrename` is `MoveFileExW(old, new, MOVEFILE_COPY_ALLOWED)` as in UCRT:
  it never replaces a file, and an OS error goes through Windows' errno table
  (an existing target is EEXIST).
- `_assert` writes `_wassert`'s report with its narrow strings as they are,
  then aborts; the two share one report function. A Windows-subsystem
  program's message box is not implemented, as for `_wassert` (D182).
- The UCRT `_o_` twins of these names (`_o__strlwr` and the others; D154)
  are not exported; their ledger rows now carry Task 46's owner and stay
  `missing`, as Task 40's `_o_` conio rows do.

**Ledger.** `docs/m9-scope-rules.tsv` gains five `t46-*` rules (owner T46,
family `target-blockers`) before the CRT rules, for the names above in their
DLLs and API sets; `docs/m9-api-scope.tsv` is regenerated with the
procedure in `docs/m9-ledger.awk`. `api/scope.txt` keeps these names'
targets (`later`); only D436's two move.

**Tests.** Goldens from Wine 11.22: `crt_m9_strings`, `crt_assert`,
`k32_comparestringa`, `shell_argv_drop`, `com_propvariant`, `shell_accept`
(a display profile: minwine has no message-only windows yet, D420).
Self-checking: `shell_selfcheck`. Host: `shell::argv`, `shell::drop`,
`com::propvariant`, `crt::classification`.

**Amends.** D325: shell32 now exports CommandLineToArgvW (a forwarder to
shcore) and the HDROP functions and imports user32. D365: PropVariantClear
has an owner and is provided.

**Rules out.** A DragAcceptFiles that claims drops are delivered; a second
copy of CommandLineToArgvW in shell32; the CRT's 2008 doubled-quote rule
for CommandLineToArgvW; success stubs for any of these names.
