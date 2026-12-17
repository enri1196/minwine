# D957. LOAD_WITH_ALTERED_SEARCH_PATH searches the DLL's own directory

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`LoadLibraryExW` with `LOAD_WITH_ALTERED_SEARCH_PATH` (0x8) and a name that
holds a path separator uses Learn's alternate search order for the DLL's
static imports: the directory of the DLL being loaded takes the application
directory's place, then System32. kernelbase passes the flag to `LdrLoadDll`
as a flag-tagged `DllPath` (`0x8 | 1`, D445's encoding), and the runtime's
`Search::from_flags` maps 0x8 alone to `Search::ALTERED` (`dll_dir`, no
application directory, System32). With a `LOAD_LIBRARY_SEARCH_*` bit as
well, those bits decide, as before. For a bare name the flag is ignored and
the standard order applies. Learn calls the behaviour for a relative path
undefined.

**Context (observed).** God of War Ragnarök's `PsPcSdk.dll` (PS PC SDK
4.00.00.15) loads `UnifiedTelemetry.Model.dll`, `UnifiedTelemetry.Client.dll`
and `libcurl.dll` from
`C:\ProgramData\Sony Interactive Entertainment Inc\PSPC_SDK\S22\4.00.00.15\`
with `LoadLibraryExW(path, NULL, 0x8)`. An instrumented kernelbase logged
`flags=0x8` for each. `libcurl.dll` imports `zlib1.dll`, which exists only
in that folder. minwine's kernelbase dropped the flag, so the dependency
was searched in the game folder, System32 and the current directory. The
NT trace showed `LdrLoadDll "...\4.00.00.15\libcurl.dll" -> 0xc0000135`
(`STATUS_DLL_NOT_FOUND`). The SDK then unloaded itself and reported
`scePsPcInitialize failed 0x8a80001a`. With this change the load succeeds
and start-up continues (D958). The trace runs are filed under the task's
scratch directory (`target/gowr-work/runs/pspc2` to `pspc5`), not in the
repository.

**Inferred, not observed.**
- How Windows passes the flag from kernelbase to `LdrLoadDll` is not
  observed. Windows may build a search path string instead. The encoding
  is minwine's own guest ABI (`docs/abi.md`, "M11
  LOAD_WITH_ALTERED_SEARCH_PATH").
- That the flag is ignored for a bare name, rather than failing.

**Limit.** Learn's alternate order continues after System32 with the 16-bit
system directory, the Windows directory, the current directory and `PATH`.
The flag-tagged `DllPath` carries no string, so an altered-path load's
dependencies are not searched in the current directory, the
`SetDllDirectory` directory or `PATH`. This decision accepts that until a
program needs them.

**Rules out.** Copying the SDK's DLLs into System32 or the game folder, and
treating 0x8 as `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR`. That flag excludes the
application directory and the standard directories beyond System32 in a
different way, and it refuses a relative name (D445).
