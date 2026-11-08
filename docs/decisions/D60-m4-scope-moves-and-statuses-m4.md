# D60. M4 scope, moves and statuses (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** —
- **Superseded by:** —

Answered by the user: the plan's list, the corpus's needs and the cheap families are done; the rest of the M4 targets moved explicitly (the "Moved out of M4" blocks in `api/scope.txt`), as for M3 (D48):

- file mappings (`CreateFileMapping`, `MapViewOfFile` and friends, the only M4 targets the corpus needs) to M8 with sections and resources; resources and message tables (`Ldr*Resource*`, `RtlFormatMessage`, `FORMAT_MESSAGE_FROM_SYSTEM`) to M8; loader-lock and per-thread calls to M6;
- the rest of the loader (DLL notifications, user directories, image-file options, delay-load resolution), ini files, atoms, toolhelp heaps, the newer file APIs (`CreateFile3`, `ReplaceFile`, ...), change notifications, the time-zone and environment extras, and `GetLogicalProcessorInformation` to later;
- transacted files, IoRing, scatter/gather, firmware variables, console-host internals and private helpers to `wontfix`.

The broad M4 rules (`Ldr*`, `Nt*Information*`) became lists of what M4 implements, so the families they swept in (thread, token, job information) fall to their own milestones. `api-status --strict` passes.

Behaviour corrected by the oracle during M4, beyond what D52 to D59 say: heap failures set `ERROR_NOT_ENOUGH_MEMORY`; a fixed-size heap (`HeapCreate` with a maximum) does not grow; the heap checks that a pointer is one of its blocks before reading its header, so `LocalFree` of a bad handle fails with `ERROR_INVALID_HANDLE`; moveable `Local`/`Global` memory keeps a lock count; `GetTempFileName` writes `<prefix><hex>.tmp` (upper-case hex, no leading zeros, lower-case extension, as Windows does, not the documented `.TMP`); thread error modes are `RTL_ERRORMODE_*` bits in ntdll and `SEM_*` in kernelbase; `VerifyVersionInfo` with an empty mask is `ERROR_BAD_ARGUMENTS`. `lstrcmp` and `lstrcmpi` compare code units until `CompareString` and its linguistic order arrive in M8, so they are `partial`.
