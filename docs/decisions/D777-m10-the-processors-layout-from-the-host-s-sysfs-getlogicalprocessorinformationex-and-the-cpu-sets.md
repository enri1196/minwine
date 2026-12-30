# D777. M10: the processors' layout from the host's sysfs: GetLogicalProcessorInformationEx and the CPU sets

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D781, D1072, D1107, D1645
- **Superseded by:** —

**Decision.** Launch 14 of The Witcher 3 stops at
`kernel32!GetLogicalProcessorInformationEx`. `witcher3.exe` (0x142818ff0)
calls it with `RelationAll`, first with no buffer, expecting
`ERROR_INSUFFICIENT_BUFFER`. It then counts the `RelationProcessorCore`
records and the bits of each group mask to size its worker threads.

Until now minwine reported only a processor count, the host's
(`available_parallelism`, D37), and no processor layout. Now it reports
the host's real layout, read from sysfs. The batch:
- `GetLogicalProcessorInformationEx`;
- `GetSystemCpuSetInformation`;
- `SetThreadSelectedCpuSets` and `SetThreadInformation`
  (`ThreadPowerThrottling`), which `witcher3.exe` calls next to it;
- ntdll's `NtQuerySystemInformationEx` (syscall 160) under them.

## Why the host's layout

- D607: minwine reports the values bare-metal Windows would report. On
  this machine that is the host's cores, SMT siblings, caches and
  packages.
- D45's fixed 8 GiB ties memory to the sandbox's limit. It is not a rule
  that hides the CPU.
- Games size their worker pools from the core, SMT and cache records. A
  layout made up from the count alone (one core per processor, no caches)
  would make them choose wrongly.

## The layout

`sys::cpu` reads, once at start-up, the CPUs the process may run on
(`sched_getaffinity`) and, for each one, a fixed set of files:
- `topology/physical_package_id`, `die_id`, `core_id` and `cluster_id`;
- `cpu_capacity`;
- its `node<n>` link;
- each `cache/index<n>`'s level, type, size, ways, line size and
  `shared_cpu_list`;
- for a hybrid CPU, `/sys/devices/cpu_core/cpus` and `cpu_atom/cpus`.

`nt_layer::topology` turns that into Windows' records. The rules, so the
layout agrees with everything minwine already reports:
- **Processor count.** It describes exactly the `n` processors minwine
  reports elsewhere: `SystemBasicInformation`, `GetSystemInfo`,
  `GetActiveProcessorCount`, and the process, system and thread affinity
  masks `(1 << n) - 1`. When `n` is below the CPUs the process may run on
  (a cgroup quota), whole cores are taken first.
- **Numbering.** The logical processors are numbered as Windows numbers
  them: core by core in package, die and core order, with a core's SMT
  siblings adjacent. Linux numbers siblings apart: on the 8-core host,
  siblings are CPU `i` and CPU `i + 8`. minwine applies no affinity to the
  host (`SetThreadAffinityMask` is recorded, not applied), so the
  renumbering has no effect on where threads run.
- **Groups.** There is one group. minwine already reports at most 64
  processors, so every record has one `GROUP_AFFINITY` (Windows' groups
  hold at most 64).
- **Records, from Learn:**
  - each `PROCESSOR_RELATIONSHIP` is 48 bytes; a core's `Flags` is
    `LTP_PC_SMT` when it has more than one logical processor; a package's
    `Flags` and `EfficiencyClass` are 0;
  - `NUMA_NODE_RELATIONSHIP` is 48 bytes, `CACHE_RELATIONSHIP` 56 and
    `GROUP_RELATIONSHIP` 80;
  - cache types are mapped to `PROCESSOR_CACHE_TYPE`; a fully
    associative cache is `CACHE_FULLY_ASSOCIATIVE`;
  - `RelationProcessorDie`, `RelationNumaNodeEx` and
    `RelationProcessorModule` answer as well; modules are the host's
    clusters, else one per core.
- **`EfficiencyClass`.** On a hybrid CPU it is 1 for `cpu_core` and 0
  for `cpu_atom`. Otherwise distinct `cpu_capacity` values are ranked
  (higher is more performant, as Learn defines the class), else 0.
- **CPU sets.** There is one 32-byte `SYSTEM_CPU_SET_INFORMATION` per
  processor, group 0, with no flags and no allocation tag.
- **Fallback.** When sysfs does not describe `n` CPUs with a package and
  a core each, the layout is the count alone: one package, die and node,
  a core per processor, and no caches. minwine logs
  `restriction cpu-layout-count-only` at start-up.

Guest code can still read the host's CPU number directly with `rdtscp`
or `rdpid` (`TSC_AUX`), and minwine cannot intercept that; that number
uses Linux's numbering, not Windows'.

## The functions

- **`GetLogicalProcessorInformationEx`** follows Learn. `ReturnedLength`
  is the buffer's size on input. On success it is set to the bytes
  written. If the buffer is too small, the call fails with
  `ERROR_INSUFFICIENT_BUFFER` and sets it to the length needed.
- **`GetSystemCpuSetInformation`** follows Learn as well. `Flags` must be
  0. A process handle is checked, but it changes no flag, because no CPU
  set is ever allocated.
- **`SetThreadSelectedCpuSets`** checks each id against the CPU sets.
  None clears the selection.
- **`SetThreadInformation`** accepts two classes:
  - `ThreadMemoryPriority`: 4 bytes, priority 1 to 5;
  - `ThreadPowerThrottling`: 12 bytes, version 1, only
    `THREAD_POWER_THROTTLING_EXECUTION_SPEED`.

  minwine has no memory priorities, no EcoQoS and no thread placement,
  so these calls change nothing (partial).
- **`NtQuerySystemInformationEx`** carries the records under phnt's
  class numbers, 107 and 175, which are not observed (docs/abi.md).

## Inferred, observed by the native run

`m10_witcher_imports` prints these as relations only. It never prints
the runner's layout. The inferred points:
- `RelationAll` is relationships 0 to 4, in that order;
- caches come in the order of their first processor, then level, then
  data, instruction, unified;
- a NUMA record's `GroupCount` is 1;
- a CPU set's id is 0x100 plus its processor's index, and its core and
  last-level-cache indices are the first processor of that core or
  cache;
- the errors:
  - an unknown relationship: `ERROR_INVALID_PARAMETER`;
  - a CPU set id that is not one: `ERROR_INVALID_PARAMETER`;
  - a bad throttling version: `ERROR_INVALID_PARAMETER`;
  - a wrong `SetThreadInformation` size: `ERROR_BAD_LENGTH`;
  - a NULL length pointer: `ERROR_INVALID_PARAMETER`.

The checks hold on any machine:
- record sizes;
- cores disjoint and covering the group;
- packages and caches inside it;
- the SMT flag by count;
- a package's class 0;
- the count matching `GetSystemInfo` and `GetActiveProcessorCount`;
- one CPU set per processor, with core indices on its core.

## Under minwine (2026-12-10)

The checks pass. On the 8-core, 16-thread host (Linux siblings `i` and
`i + 8`), the records are:
- 8 cores, each `LTP_PC_SMT` over two adjacent processors;
- per-core L1d, L1i and L2, and one L3;
- one package, NUMA node and group.

`witcher3.exe` gets past the call. Launch 15 then ends in REDGalaxy64's
`abort()` after its libcurl finds no `secur32!InitSecurityInterfaceW`
(D779).

## Rules out

- A layout made up from the count alone, except as the fallback.
- More than one group, while minwine reports at most 64 processors.
