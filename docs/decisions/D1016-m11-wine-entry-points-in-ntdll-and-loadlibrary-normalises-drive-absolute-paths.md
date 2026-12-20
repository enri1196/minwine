# D1016. Wine entry points in ntdll, and LoadLibrary normalises drive-absolute paths

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

ntdll exports `wine_get_version` (the string "11.0") and `__wine_dbg_output` (the string goes to the runtime log; the result is its length). `LoadLibraryExW` now makes a drive-absolute path with a separator absolute through `RtlGetFullPathName_U`, as it already did for a relative path, before the loader gets it.

**The Wine entry points.** The user asked on 2026-12-20 for `wine_get_version` to be exported: God of War Ragnarök's PS PC SDK takes its Wine/Proton path when the export exists. DXVK calls `__wine_dbg_output` when it is present. Neither has a Windows counterpart. Both are `stub` rows in `api/status.txt`, and `api-status` treats `wine_*` and `__wine_*` names like minwine's private `minwine_*` hooks: they are not checked against the Windows reference list. Neither is Wine code; each is a few lines written here.

**Mixed separators.** NVIDIA Streamline 2.4.15, which God of War Ragnarök ships, builds each plugin path as `directory + L"/" + name`, giving `Z:\…\God of War Ragnarok\/sl.common.dll`. Windows loads it: its DOS path normalisation treats `/` as `\` and collapses repeated separators. That much is documented path behaviour; how native LoadLibrary handles this exact path was not observed. Before this, minwine handed the path to the loader unchanged, the loader failed with `STATUS_DLL_NOT_FOUND`, `slInit` returned `eErrorNoPlugins`, and the game crashed in its own error path. A standalone program now loads `…\/sl.reflex.dll` at its base, as it loads `…\sl.reflex.dll`.

This rules out patching the game's or Streamline's files.
