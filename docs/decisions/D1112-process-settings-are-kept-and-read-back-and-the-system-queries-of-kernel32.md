# D1112. Process settings are kept and read back, and the system queries of kernel32

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1154, D1157, D1260, D1326
- **Superseded by:** —

**Decision.** What a process sets on itself through `SetProcessInformation`,
`SetProcessPriorityBoost`, `SetProcessWorkingSetSize(Ex)` and `SetProcessShutdownParameters`
is checked, kept, and read back by the matching call. The settings are hints to a
scheduler and a memory manager minwine does not have, so they change nothing else, with
one exception: the working set minimum bounds `VirtualLock` (D1111). The user agreed the
scope on 2026-12-24.

## Settings

| setting | at first | effect |
|---|---|---|
| memory priority | 5, normal | none: a hint (Learn) |
| power throttling | nothing controlled | none: a quality-of-service hint (Learn) |
| priority boost | enabled | none: Linux has no such boost |
| working set | 50 and 345 pages, soft limits (Learn) | the minimum bounds `VirtualLock`. Hard limits are recorded and **not enforced**; emptying the working set (-1, -1) does nothing |
| shutdown level | 0x280 (Learn) | none: no system shutdown reaches minwine's processes |

- A setting that would need something minwine lacks is `ERROR_NOT_SUPPORTED` rather
  than kept: leap seconds turned on, failure at memory exhaustion turned off, the
  prefetch override.
- A setting belongs to the process's object in the process that set it. What one process
  sets on another, the other does not see (`limit process-settings-other`).

## What the queries answer

| function | answer | |
|---|---|---|
| `GetProcessIoCounters` | the host process's reads and writes (`/proc/<pid>/io`), minwine's own among them; no other operations | partial |
| `GetSystemTimes` | `/proc/stat`, through `SystemProcessorPerformanceInformation` | |
| `CheckRemoteDebuggerPresent` | no debugger, from `ProcessDebugPort` | nothing attaches one |
| `IsProcessCritical` | no | |
| `GetProcessVersion` | the exe's subsystem version | |
| `GetMachineTypeAttributes` | AMD64 user and kernel; every other machine none, x86 included | minwine runs no 32-bit programs, so it does not say it does |
| `GetProcessDEPPolicy`, `SetProcessDEPPolicy` | `ERROR_NOT_SUPPORTED`, which Learn documents for 64-bit processes | |
| `GetSystemDEPPolicy` | opt-in, the default of client Windows (Learn) | |
| `GetSystemFileCacheSize` | 1 MiB to 1 TiB, no limit enabled | the sizes are a choice |
| `SetSystemFileCacheSize` | `ERROR_PRIVILEGE_NOT_HELD` | a standard user's token (D798) |
| `GetSystemRegistryQuota` | allowed 4 GiB less one byte; used: the hives in memory | the first inferred |
| `GetNumaAvailableMemoryNode(Ex)` | with one node, the available memory (Learn); with more, an equal share each | partial (`limit numa-memory-share`) |
| `GetNumaNodeNumberFromHandle` | with one node, node 0; with more, `ERROR_NOT_SUPPORTED` | partial, inferred |
| `GetNumaProximityNode(Ex)` | proximity domain 0 to n is node 0 to n | inferred |
| `SetProcessDynamicEHContinuationTargets`, `SetProcessDynamicEnforcedCetCompatibleRanges` | `ERROR_NOT_SUPPORTED`: no process has user shadow stacks | the error is inferred |
| `GetProcessesInVirtualizationContext` | `APPMODEL_ERROR_NO_PACKAGE` as an HRESULT; no Learn page was found | inferred |

`GetProcessInformation`'s and `SetProcessInformation`'s `ERROR_INVALID_PARAMETER` for a wrong
size and an unlisted class is taken from what a native run showed of
`SetThreadInformation` (D781), so it is **inferred**. The NT class numbers
of the priority boost, page priority and power throttling are phnt's.

`tests/guest-progs/m11_k32_procmem_probe.c` asks for all that is inferred or chosen here.

## What it rules out

Turning these settings into `nice` values, cgroup limits or madvise calls.

Case `m11_k32_process`.
