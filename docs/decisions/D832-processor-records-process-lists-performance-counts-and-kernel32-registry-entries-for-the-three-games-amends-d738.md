# D832. Processor records, process lists, performance counts and kernel32's registry entries for the three games (amends D738)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D1122, D1645
- **Superseded by:** —

**Decision.** minwine gains the kernel32 functions The Last of Us Part I,
Hogwarts Legacy and God of War Ragnarok import or look up and minwine
lacked (M11 three games, slice 3a), each following native run 48995863837
of `m11_sysinfo_probe` (`docs/m11-evidence/three-games/run-48995863837/`)
where the run settles it:

1. `GetLogicalProcessorInformation` is built in kernelbase over
   `GetLogicalProcessorInformationEx(RelationAll)` (D777): the Ex records
   of group 0 whose relationship is 0 to 3 (core, NUMA node, cache,
   package), in the Ex order, as 32-byte records.
2. `FlushProcessWriteBuffers` is a new `Local` NT call,
   `NtFlushProcessWriteBuffers` (syscall 171, no arguments), which the
   runtime answers with the host's
   `membarrier(MEMBARRIER_CMD_PRIVATE_EXPEDITED)` (registered once), or
   `MEMBARRIER_CMD_GLOBAL` and then a full fence where the host lacks it.
3. `NtQuerySystemInformation(SystemProcessInformation)` (class 5) answers
   in the NT layer: the idle process (pid 0, no name), `System` (pid 4),
   then the live members of the prefix's process family (D276, D655) in
   slot order, this process among them. Only this process's entry carries
   its threads, handle count and times; another member is listed with no
   threads and no handles (`limit process-list-other-threads`).
   `NtQueryInformationProcess(ProcessHandleCount)` (class 20) gives this
   process's handle-table count.
4. Toolhelp's `TH32CS_SNAPPROCESS` and `TH32CS_SNAPTHREAD` (kernel32) list
   that process list and its threads; either flag lists both. The ANSI
   `Process32First/Next` convert the name to the ANSI code page.
   `TH32CS_SNAPHEAPLIST` is accepted and empty.
5. `K32GetPerformanceInfo` reports `GlobalMemoryStatusEx`'s memory in pages
   and the process list's counts. psapi.dll is new (base
   `0x3FF8_3900_0000`): ten exports, each psapi's own label jumping
   through its import of kernelbase's `K32*` function.
6. kernel32's 39 `Reg*` exports that minwine has in kernelbase are
   kernel32's own entries (labels jumping through the kernelbase import),
   not forwarders.
7. The package functions answer an unpackaged process.

**What the run shows, and what minwine takes from it.**

- `glpi-*`: a NULL buffer with a zero length is `ERROR_INSUFFICIENT_BUFFER`
  with the length needed (a multiple of 32); a short buffer the same,
  the length set to the need, and the buffer written (`first-byte-untouched
  no`); a NULL length `ERROR_INVALID_PARAMETER`; a NULL buffer with a
  sufficient length `ERROR_NOACCESS`, the length set; success leaves the
  last error. The kinds come first-seen package, core, cache, NUMA; no
  group record; as many records as the Ex group-0 records of those kinds,
  in the Ex order. Which bytes a short buffer receives is not observed:
  minwine writes the whole records that fit (inferred).
- `flush-*`: it returns, quickly, and kernel32's is kernelbase's.
- `toolhelp-*`: `PROCESSENTRY32W` 568 bytes, `THREADENTRY32` 28; a
  `dwSize` other than the structure's (0, one less, the ANSI size, 8 more)
  is `ERROR_BAD_LENGTH` with nothing written; past the end
  `ERROR_NO_MORE_FILES`; the first entry pid 0 named `[System Process]`,
  parent 0; the second pid 4 `System`; names without paths; usage, heap,
  module and flags 0; the own entry once, `cntThreads` its thread count;
  the thread entries' `tpBasePri` the class base plus the thread's
  priority, usage, delta and flags 0; `Thread32First` on a process
  snapshot and `Process32FirstW` on a thread snapshot succeed; flags 0
  give a valid handle with the last error kept; a module snapshot of an
  unknown pid `ERROR_INVALID_PARAMETER`; a process snapshot ignores the
  pid. minwine's snapshot keeps the last error on success (it used to
  reset it through `CreateFileMappingW`).
- `perf-*`: a `cb` below 104 is `ERROR_BAD_LENGTH` with nothing written; a
  larger one fills 104 bytes and writes `cb` 104; the page counts are
  `GlobalMemoryStatusEx`'s in pages (physical total and available, commit
  limit the page file's total, commit total its used part); handles more
  than processes, threads at least as many. minwine reports the page file
  as free, so its commit total and peak are 0, and it has no system cache
  or kernel pools (0). That a process listed without threads still counts
  one thread is minwine's (inferred), so the thread count stays at least
  the process count. `perf-psapi-same-address-as-k32 no`: psapi's
  `GetPerformanceInfo` is code of psapi's own, hence the labels; that
  Windows' psapi does no more than call kernelbase's is inferred.
- `numa-*`: `GetNumaProcessorNode(0)` node 0; an unknown processor
  `ERROR_INVALID_PARAMETER` with node 0xFF; `GetNumaProcessorNodeEx` the
  same with 0xFFFF, also for group 1 or a non-zero reserved byte;
  `GetNumaNodeProcessorMaskEx(0)` the node's mask (the system affinity),
  group 0, reserved zero; an unknown node `ERROR_INVALID_PARAMETER`, the
  output untouched. A NULL output faults in all three, as in minwine.
- `psapi-*`: `K32EnumProcessModulesEx` with `LIST_MODULES_DEFAULT` or
  `_64BIT` (or `_ALL`, 0xFF) is `K32EnumProcessModules`' list;
  `LIST_MODULES_32BIT` an empty list (`cbNeeded` 0) and `_ALL`/0xFF
  `ERROR_PARTIAL_COPY` (299) set on success; bit 4 `ERROR_INVALID_PARAMETER`;
  a NULL `lpcbNeeded` `ERROR_NOACCESS`; a bad handle `ERROR_INVALID_HANDLE`;
  a handle without `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`
  `ERROR_ACCESS_DENIED`. `K32GetModuleFileNameExA` gives
  `GetModuleFileNameA`'s text; a short buffer the truncated name with a NUL
  and the count copied; size 0 `ERROR_INSUFFICIENT_BUFFER`; a bad module
  `ERROR_INVALID_HANDLE`.
- `handles-*`: `GetProcessHandleCount` follows a created and a closed
  handle; a bad handle or a thread handle `ERROR_INVALID_HANDLE`; NULL
  faults.
- `package-*`: `GetCurrentPackageId`, `GetCurrentPackageFullName`,
  `GetCurrentPackageFamilyName` and `GetPackageFamilyName` return
  `APPMODEL_ERROR_NO_PACKAGE` (15700), `GetCurrentApplicationUserModelId`
  `APPMODEL_ERROR_NO_APPLICATION` (15703); the length stays as passed; a
  NULL length `ERROR_INVALID_PARAMETER`; the last error is never set.
- `reg-*`: kernel32 exports 53 `Reg*`/`Register*` names, all code, at
  addresses other than advapi32's and kernelbase's;
  `RegOpenKeyExA`/`RegQueryValueExA`/`RegCloseKey` through kernel32 answer
  exactly as advapi32's.

**Not observed** (minwine's choices, labelled inferred where they show):
the `ProcessHandleCount` buffer sizes (4 or 8 bytes, phnt's
`PROCESS_HANDLE_INFORMATION`); the `SystemProcessInformation` buffer
protocol beyond Learn's `STATUS_INFO_LENGTH_MISMATCH` with the length;
every listed thread's state (`Waiting`, `UserRequest`); which other
processes Windows' list holds beyond idle and System (the run prints none
by design). The runner is a VM: no count, size or mask it shows is copied.

**Limits.** `limit process-list-other-threads`: another family member's
threads, handles and times are not read (they live in its own address
space). Processes outside the prefix (the host's) are not listed. The
own process's base priority is always normal (8) in the list.
`RegUnLoadKeyA/W`, kernel32 exports on Windows, are absent: minwine has
neither in kernelbase nor advapi32. psapi's other 17 exports (working-set
watches, device drivers, page files, mapped and image file names) are
absent until kernelbase has them.

**Rules out.** psapi.dll as a forwarder DLL (its functions would share
kernel32's addresses, unlike Windows); kernel32 `Reg*` forwarders; an
empty or `ERROR_NOT_SUPPORTED` process snapshot (D738 item 8's
`limit toolhelp-system` for processes and threads ends here; another
process's modules stay `ERROR_NOT_SUPPORTED`).

Tests: `tests/guest-progs/m11_sysinfo.c` with the `oracle = no` case
`tests/conformance/m11_sysinfo` (self-checking against this run, D49),
`nt_layer::tests::m11_sysinfo`, the syscall table test in `nt-types`, and
`sys::thread::tests`.
