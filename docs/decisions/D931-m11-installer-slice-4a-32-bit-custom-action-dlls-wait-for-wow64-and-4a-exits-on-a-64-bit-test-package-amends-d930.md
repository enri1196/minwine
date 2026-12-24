# D931. M11 installer slice 4a: 32-bit custom action DLLs wait for WoW64, and 4a exits on a 64-bit test package (amends D930)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1151
- **Superseded by:** —

A DLL custom action whose DLL is 32-bit fails the install visibly, with the error `LoadLibraryExW` gives (193, `ERROR_BAD_EXE_FORMAT`), until minwine runs 32-bit code (WoW64, D875, D876). 4a's exit is changed: instead of the Visual C++ uninstall (D930), it is a synthetic test package whose Binary table holds a 64-bit custom action DLL built from our own C source, installed under `msiexec /quiet` in a conformance case, with the DLL's property writes and return codes checked. The Visual C++ uninstall without `IGNOREDEPENDENCIES=ALL` becomes an exit of the WoW64 work. The user chose this on 2026-12-16, and to go on with 4b, asking that WoW64 later need no workarounds in this code.

**The finding.** WixDepCA, the custom action DLL of `vc_runtimeMinimum_x64.msi`, is a 32-bit DLL (machine 0x14C) although the package installs the x64 runtime. On Windows, msiexec runs such a DLL in a 32-bit custom action server process. The 4a trial run under minwine logged `custom action WixDependencyCheck: WixDependencyCheck could not be called (error 193)`, which is what a 64-bit Windows process gets from loading a 32-bit DLL.

**Ordinals.** Native run 49670324904 of `m11_msi_ordinals_probe` (filed in `docs/m11-evidence/msi-ordinals/run-49670324904/`) lists msi.dll's 295 exports, all named, from ordinal 5. Every export of our msi.dll is to be at Windows' ordinal, so that a 64-bit custom action DLL that imports by ordinal binds; that lands with 4a's test package. Of WixDepCA's 16 ordinal imports, all but `MsiGetComponentStateW` (51) exist; it is added when a 64-bit target needs it.

**How WoW64 plugs in later, without workarounds.** The engine (msi-install) only calls `Machine::run_dll(path, entry, state)`, and knows nothing about how a DLL is loaded. The session API is msi.dll's handle table. When WoW64 exists, msi.dll's `run_dll` reads the DLL's machine type and gives a 32-bit DLL to what WoW64 provides (for instance a 32-bit custom action host, as Windows has), with the session's calls answered over the same handle table. Neither the engine, the session API nor the return-code mapping changes, and no code names a package or a custom action. This decision rules out any special case for WixDependencyCheck or for 32-bit DLLs (skipping them, or treating them as success).
