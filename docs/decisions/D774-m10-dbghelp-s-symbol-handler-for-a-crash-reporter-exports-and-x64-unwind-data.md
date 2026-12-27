# D774. M10: dbghelp's symbol handler for a crash reporter, from exports and x64 unwind data

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D778, D782, D1193, D1202, D1240, D1358
- **Superseded by:** —

**Decision.** `witcher3.exe` imports dbghelp's crash-reporting set and
calls `SymSetOptions` at start-up (launch 8). minwine's dbghelp (D445)
gains `SymSetOptions`, `SymGetOptions`, `SymInitialize(W)`, `SymCleanup`,
`SymRefreshModuleList`, `SymGetModuleBase64`, `SymFunctionTableAccess64`,
`StackWalk64`, `SymFromAddr`, `SymGetLineFromAddr64` and
`EnumerateLoadedModules64`, for the calling process. It reads no PDB:
the only symbols are the modules' exports, and there are no lines.
`MiniDumpWriteDump`, also imported, is not provided yet (called only
after a crash). `STACKFRAME64`, `ADDRESS64` and `SYMBOL_INFO` are typed
in `nt_types::abi`.

## The functions

- `SymSetOptions` stores and returns the options; `SymGetOptions` returns
  them, `SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS` before any set
  (inferred).
- `SymInitialize` accepts any nonzero handle (Learn) and records it; a
  second call with a live handle succeeds; NULL is
  `ERROR_INVALID_HANDLE` (inferred). The search path is ignored.
  `SymCleanup` ends a recorded handle; another is `ERROR_INVALID_HANDLE`
  (inferred). `SymRefreshModuleList` has nothing to refresh: the module
  list is read from the loader on each call.
- `SymGetModuleBase64` is `RtlPcToFileHeader` and
  `SymFunctionTableAccess64` `RtlLookupFunctionEntry`.
- `StackWalk64`, x64 only (another machine is
  `ERROR_INVALID_PARAMETER`): the first call reports the context's own
  frame; each later call unwinds the context in place (Learn allows it)
  through `RtlVirtualUnwind`, or as a leaf when no function entry covers
  the PC. The frame's PC, return address (one more unwind on a copy),
  `AddrFrame` (RBP), `AddrStack` (RSP) and function table entry are
  filled; the walk ends when the PC is 0. The read, table and
  module-base routines are not called: the calling process's memory and
  unwind data are used directly (partial).
- `SymFromAddr` is the nearest export at or below the address in its
  module (forwarders excluded), `SYMFLAG_EXPORT` and
  `SymTagPublicSymbol`, the name cut to `MaxNameLen`; no module or no
  export below is `ERROR_MOD_NOT_FOUND` (inferred).
- `SymGetLineFromAddr64` is `ERROR_INVALID_ADDRESS` (inferred: Windows'
  answer for a module without line information).
- `EnumerateLoadedModules64` copies the module list under the loader
  lock and calls the callback with each module's full path (ANSI), base
  and size in load order, until it returns FALSE.

## Under minwine (2026-12-10)

`m10_witcher_imports` walks its own stack from `RtlCaptureContext` (5
frames, the program's among them), names `kernelbase!GetTickCount` from
its address, compares the module enumeration with `EnumProcessModules`
and checks the options, bases and function tables; all pass. The game
gets past dbghelp and stops next at
`user32!DisableProcessWindowsGhosting`.

## Rules out

- Reading PDBs or a symbol server: no target needs names beyond exports
  for its own crash log, and minwine must not reach the network for it.
