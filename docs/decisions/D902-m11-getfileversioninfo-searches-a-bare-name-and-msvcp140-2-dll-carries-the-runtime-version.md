# D902. M11: GetFileVersionInfo searches for a bare name, and msvcp140_2.dll carries the runtime version (amends D181, D852, D855)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1446
- **Superseded by:** —

The `GetFileVersionInfo` family (`GetFileVersionInfoSize(Ex)W/A`,
`GetFileVersionInfo(Ex)W/A`) looks for a bare file name, one with no `\`,
no `/` and no `:` (so no drive), in the standard search order: the
application directory, System32, the Windows directory, the current
directory, then each directory of `PATH`. A name found in none fails with
`ERROR_FILE_NOT_FOUND` (2). Any other name, a relative path with a
directory included, is opened as it is, relative to the current directory.
`msvcp140_2.dll` becomes a minwine guest DLL with no exports whose only
content is D855's `VS_VERSIONINFO` resource at `nt_types::redist::VC_RUNTIME`
(14.52.37025.0); it leaves the absent DLLs (D735, D852).

## Context

Clair Obscur: Expedition 33's Unreal bootstrapper (`BootstrapPackagedGame`)
shows "Microsoft Visual C++ Runtime is required" under minwine. After the
runtime key (D855), it builds each of `msvcp140_2.dll` and
`vcruntime140_1.dll` with `PathCombineW(buf, NULL, name)`, which leaves the
bare name, then calls `GetFileVersionInfoSizeW`, `GetFileVersionInfoW` and
`VerQueryValueW(L"\\")`, needs a file version of at least 14.38.33130, and
loads and frees the DLL. Two things failed: kernelbase opened a bare name in
the current directory only (the game root, which has neither DLL), and
minwine's `msvcp140_2.dll` was an absent DLL (D852), which has no resources.

## Observed and inferred

Observed on Windows Server 2025 (10.0.26100), native run 49818248262
(`docs/m11-evidence/file-version-search/run-49818248262/`, probe
`tests/guest-progs/m11_file_version_search_probe.c`), for
`GetFileVersionInfoSizeW` and `GetFileVersionInfoW`:

- a bare name only in the application directory is found there; one only in
  the current directory is found there; one in both is the application
  directory's;
- `dbghelp.dll` in System32 and in the application directory: the
  application directory's;
- `msvcp140_2.dll`, `vcruntime140_1.dll` and `kernel32.dll` are found in
  System32;
- a name found nowhere fails with error 2;
- `sub\x.dll` is taken from the current directory, and a bare name only
  that sub directory has is not found (error 2);
- `GetFileVersionInfoSizeExW(FILE_VER_GET_NEUTRAL, ...)` searches the same.

Inferred from Microsoft's documentation of these functions ("If you do not
specify a full path, the function uses the search sequence specified by the
LoadLibrary function") and of the standard (safe) DLL search order, not
observed: System32 before the current directory, the Windows directory
between them, and `PATH` last. The ANSI and `Ex` forms share the wide
forms' name resolution in minwine, as they share their code; only the wide
plain and `SizeExW` forms were observed.

## How

- `rtl::path::is_bare_name` is the rule; `rtl::path::STANDARD_SEARCH_ORDER`
  the order (host-tested).
- kernelbase's `SearchPathW` body becomes `fileops::search`, which takes the
  order of directories it tries when it has no path; `SearchPathW` keeps its
  own order (`SEARCH_PATH_ORDER`, unchanged) and
  `fileops::search_standard` uses the standard one. No second search is
  written.
- `file_version::with_file` resolves a bare name through
  `search_standard` before `CreateFileW` when its caller asks for the
  search. The version functions ask (all through `resources`); `read_whole`
  does not, so `CreateActCtx` (D315) and `GetFileMUIInfo` still open the
  name as given.
- `guest-dlls/msvcp140_2` is built like D855's DLLs:
  `guest_build::vc_runtime_version("msvcp140_2.dll", ...)` in its
  `build.rs`, the same constant, the same windres path. Its preferred base
  is `0x3FF8_4500_0000` (`docs/abi.md`). It imports nothing and exports
  nothing (its `exports.def` is empty); `-Wl,--exclude-all-symbols` stops
  the MinGW linker from auto-exporting every symbol of a DLL with no
  exports. As an absent DLL did, it answers `GetProcAddress` with NULL and
  a static import of one of Microsoft's special math functions binds to the
  loader's fail-closed thunk. The redistributable's `msvcp140_2.dll` is
  14.52.37025.0 (`docs/m11-evidence/vc-redist/observation.txt`).

## The other Visual C++ runtime DLLs

minwine ships `msvcp140.dll`, `vcruntime140.dll` and `vcruntime140_1.dll`
(D855's resources) and now `msvcp140_2.dll`. It ships no `msvcp140_1.dll`
(D878 takes Microsoft's from the user's Steam redistributable, which has
its own resource), `msvcp140_atomic_wait.dll`, `msvcp140_codecvt_ids.dll`,
`concrt140.dll`, `vcruntime140_threads.dll` or `vccorlib140.dll`, so none of
those gets a resource here.

## Consequences

- A program that checks a runtime DLL by bare name finds System32's and its
  version; a program's own copy beside its exe still wins.
- Case `m11_file_version_search` (self-checking, D49) checks the bare-name
  search, the application directory over the current directory, error 2, the
  relative path, the `SizeExW` form, and the bootstrapper's floor and load
  of both runtime DLLs.

## Rules out

- A search for a name with a directory part or a drive.
- A search in `CreateActCtx`'s or `GetFileMUIInfo`'s reads of a file.
- Exporting Microsoft's `msvcp140_2` functions without an implementation.
- Version resources on DLLs minwine does not ship.
