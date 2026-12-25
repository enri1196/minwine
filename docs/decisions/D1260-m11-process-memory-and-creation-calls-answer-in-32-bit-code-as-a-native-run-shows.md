# D1260. M11: process, memory and creation calls answer in 32-bit code as a native run shows (amends D1110, D1112, D1113, D1156, D1157, D1199)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Where Windows Server 2025 answers 32-bit code differently from what D1110 to
D1113, D1156, D1157 and D1199 infer, minwine answers as the run does. Where the two widths
differ on Windows, each width has its own answer. The evidence is
`m11_wow64_k32_procmem_probe` of run 51756426351
(`docs/m11-evidence/wow64-games/run-51756426351`), beside the 64-bit output of run
51620172278 (`docs/m11-evidence/three-games/run-51620172278`).

## What the 32-bit run shows

| call | before | the run, and now minwine | width |
|---|---|---|---|
| `GetProcessInformation(ProcessInPrivateInfo)`, size 8 | 50 | 24, as for 4 | both |
| `GetProcessInformation(ProcessMaxOverridePrefetchParameter)`, size 4 | success | 87 | 32 |
| `SetProcessInformation(ProcessOverrideSubsequentPrefetchParameter)`, size 4 | 50 | 87 (64-bit run: 50) | 32 |
| `SetProcessDynamicEHContinuationTargets`, `SetProcessDynamicEnforcedCetCompatibleRanges` | 50 | 87 | 32 |
| `GetSystemFileCacheSize` | the 64-bit maximum, cut | 534 | 32 |
| `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` with `GetCurrentProcess()` | accepted | 6 | 32 |
| `PROC_THREAD_ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES` | accepted | 50 | 32 |
| a full attribute list and a wrong size | 24 | 31: the room is looked at first | both |
| `SetProcessMitigationPolicy(ProcessDEPPolicy)` asking for the state it has | success | 5 | 32 |
| `GetProcessDEPPolicy`, flags | 1 | 3 | both |
| `GetProcessesInVirtualizationContext`, unknown package | an error | `S_OK`, none | both |
| the same, NULL name | an error | 1780, the outputs left alone | both |
| `SetIoRateControlInformationJobObject` enabling a control | 50 | success; the query still reports none | both |

"Both" means that the two widths share the rule in minwine. Only the 32-bit run observed
those rows; that a 64-bit program gets the same is inferred.

## What is inferred

- An unknown attribute is refused as unknown before the list's room is looked at.
- A NULL output of `GetProcessesInVirtualizationContext` is 1780 like a NULL name.
- A bad pointer to `SetIoRateControlInformationJobObject` faults.
- 64-bit `SetProcessDynamic*` stay at 50; the 64-bit run ended before them.

## What stays as it was

- `ReadProcessMemory` and `WriteProcessMemory` of guard pages, and `VirtualLock` of one:
  D1156 keeps minwine's answers, and the 32-bit run repeats the 64-bit one.
- Mitigation policies are accepted and not reported back (D1110, D1157).
- `GetSystemDEPPolicy` is 3 on the runner, a server, and 2 here, a client's default.

The probe now also asks the information classes with sizes 1 and 2.

Cases `m11_k32_process`, `m11_k32_create`, `m11_setup_calls`, `m11_wow64_dep_off`,
`m11_wow64_dep_on`, `m11_wow64_setup` and the `m11_wow64_` twins of the first two.
