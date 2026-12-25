# D735. M9 Task 46: absent DLLs, generated System32 images with no exports whose imports fail closed (amends D224)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D739, D743, D744, D745, D749, D750, D752, D753, D779, D808, D818, D1087, D1215
- **Superseded by:** —

**Decision.** A reviewable list, `docs/absent-dlls.txt`, names DLLs that
minwine does not implement but that the selected programs import, so that
those programs load. For each entry `cargo xtask guest-dlls` writes a small
PE image into `target/guest/system32/` under the entry's name: a DLL with
one read-only section, no exports, no imports, no entry point and no code.
The loader, `LoadLibrary` and `GetModuleFileName` work on it as on any
other DLL, unchanged. No per-DLL code is written for an entry, and nothing
is faked as success. Decided by the user on 2026-12-07. The user also
decided that day not to pursue loading user-supplied real Windows DLLs for
these: implementing only the functions programs actually reach costs less,
and it keeps a later Steam drop-in self-contained. D444's open question
about arbitrary user-supplied DLLs stays open; this entry does not decide it.

**Why.** Under minwine all four D242 targets stop in the loader on
"X.dll not found" (Task 45's runs, `docs/m9-evidence/task45-runs/`):
Chocolate Doom on `dsound.dll`, SumatraPDF on `winspool.drv`, OpenTTD on
`opengl32.dll`, Notepad++ on `wintrust.dll`. Only a missing DLL fails a
load. A missing export of a DLL that is present binds to a named
fail-closed thunk (D54, `crates/runtime/src/modules.rs`, the
`bind_imports_with` callback). So "present with no exports" is all a
program needs in order to load and to show which function it reaches
first.

**Generated file, not a synthesized module.** The user named two designs.
This entry takes (a), the user's preference: a generated PE file in
System32. The alternative (b) was a module that the loader synthesizes
for `LoadLibrary` too, extending D54's static-import stand-in. The
reasons for (a):
- The file exists, as it does on Windows. `GetModuleFileName`,
  `GetFileAttributes`, `FindFirstFile`, `SearchPath`, `LoadLibraryEx` with
  `LOAD_LIBRARY_AS_DATAFILE` and image sections all see a real file, and a
  program that checks for the DLL before loading it is answered
  consistently. Under (b) the module's path would name a file that is not
  there.
- The loader stays as it is: static imports, delay loads, forwarders,
  reference counts and unloading take no new path. (b) would add a second
  kind of module to `LdrLoadDll`.
- The image is built by `crates/pe` (`pe::absent_dll_image`) from
  pe-core's header structures. It is checked by `pe::parse`, by goblin in
  unit tests, and by `cargo xtask check-guest-binaries`, which compares
  each System32 file byte for byte with the generator's output.

**The image.** It is a PE32+ DLL (`IMAGE_FILE_DLL`), AMD64, with
`DYNAMIC_BASE | NX_COMPAT | HIGH_ENTROPY_VA`. It has no relocation
directory and nothing to relocate, so it loads at any address.
`AddressOfEntryPoint` is 0, so no `DllMain` runs. It has one `.rdata`
section that holds the DLL's own name and nothing else. Its data
directories are all empty: no exports, no imports, no resources, no
version resource. Every entry shares one preferred base,
`0x3FF8_F000_0000`, in the guest DLL range (`docs/abi.md`); the first one
loaded gets it and the others load elsewhere. Windows would place each at
its own ASLR address, so the address is not a Windows value either way.

**Semantics** (D54's rules, applied to a present DLL with no exports):
- `LoadLibrary` of an entry succeeds and counts a reference;
  `GetModuleHandle` finds it once it is loaded; `FreeLibrary` unloads it.
- `GetProcAddress` of any name or ordinal in it returns NULL with
  `ERROR_PROC_NOT_FOUND` (127), or `ERROR_INVALID_ORDINAL` for an ordinal,
  as for any missing export. The runtime also writes one diagnostic line,
  `<dll>!<name> was looked up in an absent DLL (D735): not found`, so that
  a run's stderr shows what a program probed for. Windows logs nothing
  here; the line is minwine's diagnostic (D66), and the program sees no
  difference.
- A static import from an entry, by name or by ordinal, binds to a
  fail-closed thunk named `<dll>!<symbol>` (D54). The program loads. If it
  calls the function, the runtime logs
  `<dll>!<symbol> is not implemented: terminating with
  STATUS_NOT_IMPLEMENTED` and ends the process with that status. Run
  results are collected by matching that line on stderr.
- A delay-load import from an entry follows Windows' rules for a present
  DLL that lacks the function. These are D667's observed
  `LdrResolveDelayLoadedAPI` rules (failure hooks, no thunk), or the
  program's own `__delayLoadHelper2`, which calls `GetProcAddress`, gets
  NULL and raises its delay-load exception (`0xC06D007F`). That
  exception is logged as `unhandled exception 0xC06D007F` unless the
  program handles it, and the `GetProcAddress` line above names the
  function. A delay-load import cannot bind to a thunk without
  `GetProcAddress` returning non-NULL, which the user ruled out. The user's
  "delay-load imports bind to the thunks" therefore holds for static
  imports only. Delay loads get the named diagnostic line instead.

**D54 is unchanged.** `docs/known-dlls.txt` keeps its rule for a DLL
whose file is missing (a `--system32` directory without the generated
files, for instance). Entries on both lists (comdlg32, crypt32, iphlpapi,
secur32, setupapi, winhttp, ws2_32) now have a file, so D54's stand-in no
longer applies to them in a normal setup.

**The list.** These are the DLLs the four targets and the seven
`needs=M9` corpus programs import statically that minwine neither ships
nor implements in this step. The closure analysis is `llvm-readobj
--coff-imports` against `target/guest/system32`, recorded in Task 46's
progress note.

| entry | imported by |
|---|---|
| comdlg32.dll | Notepad++, SumatraPDF |
| crypt32.dll | Notepad++, SumatraPDF |
| dsound.dll | Chocolate Doom |
| iphlpapi.dll | Chocolate Doom |
| opengl32.dll | OpenTTD |
| secur32.dll | busybox64u, bat |
| setupapi.dll | Chocolate Doom |
| usp10.dll | OpenTTD |
| winhttp.dll | OpenTTD |
| winspool.drv | SumatraPDF |
| wintrust.dll | Notepad++ |
| ws2_32.dll | Chocolate Doom, OpenTTD, busybox64u, bat, python |

The other DLLs the analysis found are implemented instead (D737):
msimg32, sensapi, wininet (`InternetCrackUrlA/W` only), userenv
(`GetUserProfileDirectoryW`) and bcryptprimitives (`ProcessPrng`, D736).
SumatraPDF's delay-loaded gdiplus, uiautomationcore and urlmon are not
load blockers and are not listed. An entry leaves the list when minwine
implements its DLL. A DLL implemented only in part (wininet) ships as a
real guest DLL whose other exports are absent, which gives the same
result for the functions it lacks.

**Ledger** (amends D224). Each entry gets a `tier later` line in
`api/scope.txt` and a `plan <dll> * later` line, so its reference exports
become tracked rows of `docs/m9-api-scope.tsv`. Each entry also gets its
own ownership rule in `docs/m9-scope-rules.tsv`: `absent-<name>`, owner
`POST`, family `absent-dll`. Every row of an absent DLL is therefore
explicitly post-M9: the DLL loads, and none of its functions are M9
obligations. A function a run reaches is moved by a later decision, as
Task 46's slices do. The amendment adds tracked rows and changes no
existing target. ws2_32's rows were already tracked and post-M9, and only
their rule and family change.

**What this rules out.** Success stubs for any listed function. Per-DLL
code for a list entry. A second loader path for absent DLLs. Shipping or
loading Microsoft's DLLs for these names. Treating the list as scope: an
entry is a loading aid, and each function still needs its own decision
before it is implemented.
