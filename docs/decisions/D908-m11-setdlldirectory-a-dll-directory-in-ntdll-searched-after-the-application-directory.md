# D908. M11: SetDllDirectory, a DLL directory in ntdll searched after the application directory

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D912, D1210, D1426
- **Superseded by:** —

`SetDllDirectoryW/A` set a process DLL directory that ntdll keeps
(`LdrSetDllDirectory`, `LdrGetDllDirectory`), and every `LdrLoadDll` without
a `DllPath` passes it to the runtime's loader as a search path string; the
loader searches its directories after the application directory and before
System32, for the DLL and its static imports. `GetDllDirectoryW/A` return it.
`LOAD_LIBRARY_SEARCH_USER_DIRS` and `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS` also
try it. The rules are Microsoft's documentation; Windows has not been
observed yet.

## Why

Clair Obscur (Unreal Engine 5) ended with `0xC06D007E`, the delay-load
"module not found" exception, for `libxell.dll`. Its XeLL module calls
`FPlatformProcess::PushDllDirectory(<game>\Engine\Plugins\Marketplace\XeSS\Binaries\ThirdParty\Win64)`,
which is `SetDllDirectoryW` on Windows, then calls through a delay-load
thunk that does `LoadLibraryExA("libxell.dll", NULL, 0)`. minwine's
`SetDllDirectoryW` accepted only NULL and "" (`ERROR_NOT_SUPPORTED`
otherwise) and `GetDllDirectoryW` always answered empty, so the directory
was never searched.

## Documented (Microsoft Learn: SetDllDirectoryW, GetDllDirectoryW, LoadLibraryExW)

- After `SetDllDirectory`, the standard search path is: the directory the
  application loaded from, the directory given, System32, the 16-bit system
  directory, the Windows directory, `PATH`. An empty string "removes the
  current directory from the default DLL search order"; NULL "restores the
  default search order". Each call replaces the previous directory.
- It "affects all subsequent calls to the LoadLibrary and LoadLibraryEx
  functions".
- `GetDllDirectoryW` returns the length copied without the NUL; "If the
  return value is greater than nBufferLength, it specifies the size of the
  buffer required for the path"; 0 on failure.
- `LOAD_LIBRARY_SEARCH_USER_DIRS`: "directories added using the
  AddDllDirectory or the SetDllDirectory function are searched", their
  order "unspecified". `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS` is "a combination
  of LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, and
  LOAD_LIBRARY_SEARCH_USER_DIRS". With `LOAD_LIBRARY_SEARCH_*` flags (or a
  `SetDefaultDllDirectories` set) the standard path is not used, so neither
  is the DLL directory, except through those two flags.

## Inferred, not documented or observed

- That Windows keeps the directory in ntdll and applies it to every
  `LdrLoadDll` with no `DllPath` (static imports of later DLLs, delay
  loads through `LdrResolveDelayLoadedAPI`): ntdll exports
  `LdrSetDllDirectory` and `LdrGetDllDirectory` (the 10.0.26100 export
  list, `api/reference/exports-x64.tsv`). Their prototypes are phnt's
  (`ntldr.h`); what they return beyond storing the string is chosen here:
  NULL or an empty string sets none; `LdrGetDllDirectory` writes the string
  and a NUL, or answers `STATUS_BUFFER_TOO_SMALL` with `Length` the bytes
  needed without the NUL.
- The string is kept as given (`GetDllDirectoryW` returns it so) and made
  absolute against the current directory at each load, not at the call.
- `GetDllDirectoryW` too small: the size needed with the NUL, and an empty
  string stored when the buffer has room for one unit; none set: 0 and an
  empty string, with the last error 0 (minwine's earlier answer, kept).
  `GetDllDirectoryW(0, NULL)` with none set answers 1.
- A string longer than 32766 units: `ERROR_FILENAME_EXCED_RANGE`.
- In `LoadLibraryExW`'s user-directory pass (D179) the DLL directory is
  tried after the `AddDllDirectory` slots.

## Design

- **ntdll** (`guest-dlls/ntdll/src/dlldir.rs`): the directory under a spin
  lock; `LdrLoadDll` with `DllPath` NULL passes it, completed by
  `RtlGetFullPathName_U` and NUL-terminated, as `DllPath`. A heap failure
  is `STATUS_NO_MEMORY`.
- **The `LdrLoadDll` ABI** (`docs/abi.md`): bit 0 of `DllPath` still marks
  `LOAD_LIBRARY_SEARCH_*` flags (D445); any other non-NULL value is a
  NUL-terminated `;`-separated directory list (`nt_abi::local::decode`,
  at most 32767 units), where a pointer was ignored before. Windows'
  `DllPath` is such a list too; minwine keeps its drive-absolute entries
  (`runtime::modules::parse_dll_path`) and searches them between the
  application directory and System32 rather than as the whole path.
- **The loader** (`Modules::load_dynamic_in`, `read_dll`): the directories
  last for that load, its static imports and forwarder loads included, and
  are searched only in the standard order (`Search` with the application
  directory and System32), never for API set hosts or known DLLs
  (`Search::SYSTEM32`).
- **kernelbase**: `SetDllDirectoryW/A` and `GetDllDirectoryW/A` over the
  two ntdll calls; `LoadLibraryExW` passes no `DllPath` without search
  flags, so ntdll adds the directory; `load_from_user_dirs` runs for
  `LOAD_LIBRARY_SEARCH_USER_DIRS` and `_DEFAULT_DIRS`.

## What stays different

- minwine's standard order has never had the current directory, the
  16-bit system directory, the Windows directory or `PATH` (only the
  application directory and System32, D445), so NULL and "" both set none
  and are indistinguishable here. Wine (the pinned oracle) finds a DLL in
  the current directory before and after `SetDllDirectoryW("")`; the probe
  will show Windows'. Not changed here.
- The safe-DLL-search-mode remarks have no counterpart: there is no
  `SafeDllSearchMode` value.
- The directory is not passed to child processes ("will also affect the DLL
  search order of the children processes").

## Evidence and tests

- Observation probe `tests/guest-progs/m11_dll_directory_probe.c` (with
  `m11_dlldir_tpl`, `_user`, `_dep` and `_dly` DLLs): which copy a bare-name
  load finds with no directory, one set, "", NULL, a relative one, the A
  call, a trailing backslash; the search flags; a static import of a DLL
  loaded after the call; a delay-load thunk; ntdll's `LdrLoadDll(NULL)`;
  `GetDllDirectoryW/A`'s returns. No native run yet. Under Wine its lines
  equal minwine's except the current-directory ones above and
  `GetDllDirectoryW`'s last error for none set (Wine leaves it).
- Self-checking case `m11_dll_directory` (`oracle = no`): the documented
  order for LoadLibrary, `LOAD_LIBRARY_SEARCH_USER_DIRS`/`_DEFAULT_DIRS`,
  static imports and the delay load, and `GetDllDirectoryW/A`. Wine passes
  it too, but a golden would hold only its pass line; it stays
  self-checking until a native run is filed.
- Host tests: `runtime::modules::tests` (`parse_dll_path`, the order, the
  static import, the directories lasting one load) and `nt_abi::tests`
  (the `DllPath` string decode).

This amends D179 (the user-directory pass also runs for
`LOAD_LIBRARY_SEARCH_DEFAULT_DIRS` and tries the DLL directory) and D445
(`LdrLoadDll`'s `DllPath` pointer is now read).
