# D47. `Ldr*` and `NtOpenFile` in the syscall table (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** D596
- **Superseded by:** —

`NtOpenFile` (14, Broker) is `NtCreateFile` with `FILE_OPEN`. `LdrLoadDll` (15), `LdrGetDllHandle` (16) and `LdrGetProcedureAddress` (17) are `Local`. The plan makes them local calls into the loader, and the dispatcher routes by the table, so they take numbers like any other call. They are not syscalls on Windows: `api-status --check` requires an `Ldr*` entry to be `Local` and an ntdll export in the reference, instead of a 10.0.19045 syscall.
