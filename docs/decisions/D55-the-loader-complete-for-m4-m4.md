# D55. The loader, complete for M4 (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** D1077, D1078, D1643
- **Superseded by:** —

- **Search order.** A DLL named without a path, by a static import or `LdrLoadDll`, is looked for in `C:\app`, then `C:\Windows\System32`. API set hosts come from System32 only. `LoadLibraryEx`'s search flags select those two directories; there are no user directories (`AddDllDirectory` fails closed, `SetDllDirectory` takes only the default).
- **Initialization order.** Modules are initialized in dependency order (a post-order walk of the imports), each with its TLS callbacks and then `DllMain(base, DLL_PROCESS_ATTACH, reserved)`. `reserved` is the PEB for modules loaded with the process and NULL for dynamic loads; TLS callbacks always get NULL, as on Windows and under the oracle. The exe's TLS callbacks run after the DLLs, before its entry point.
- **Failure.** A `DllMain` that returns FALSE gets `DLL_PROCESS_DETACH` at once. At process start the process exits with `STATUS_DLL_INIT_FAILED`; a dynamic load is undone and fails with that status.
- **Static TLS.** Every module with a TLS directory gets an index and a block for the main thread in the array `ThreadLocalStoragePointer` points at, including DLLs loaded later (as Windows does since Vista). M6 adds the blocks of other threads. Supersedes D29.
- **PEB lists.** Each module has an `LDR_DATA_TABLE_ENTRY` in a runtime-owned region, linked into the load, memory and initialization order lists of `PEB.Ldr` with the flags Windows sets. The runtime's table stays the authority; the lists are written, never read back.
- **Reference counts.** Modules loaded with the process are pinned. A dynamic load counts one reference for the caller and one per importer; `LdrUnloadDll` of the last reference detaches and unloads the module and the dependencies only it held. `LdrAddRefDll` can pin.
- **Shutdown** (`LdrShutdownProcess`, from `RtlExitUserProcess` or when the entry point returns) runs once: `PEB_LDR_DATA.ShutdownInProgress` is set, the DLLs get `DLL_PROCESS_DETACH` (TLS callbacks then `DllMain`, reserved non-NULL) in reverse initialization order, then the exe's TLS callbacks. Windows calls the exe's callbacks there; the pinned Wine does not, so the golden program prints only their attach. ntdll's entry is never called for detach. Since M6 the process shuts down when its last thread returns or exits, not when the entry point returns (D75).
- **Delay loads** need nothing from the loader: the program's own helper (`__delayLoadHelper2`, static code from the toolchain) calls `LoadLibrary` and `GetProcAddress`. `ResolveDelayLoadedAPI` is later.
- **Not supported:** `DONT_RESOLVE_DLL_REFERENCES` (`STATUS_NOT_SUPPORTED`), and data-file and image-resource loads until resources exist (M6/M8).
