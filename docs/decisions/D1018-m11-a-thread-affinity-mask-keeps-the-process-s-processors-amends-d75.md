# D1018. A thread affinity mask keeps the process's processors (amends D75)

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`NtSetInformationThread(ThreadAffinityMask)` keeps the processors of the mask that the process has and drops the rest. Only a mask with none of them fails with `STATUS_INVALID_PARAMETER`. Before this, any bit beyond the process's processors failed the call.

**Why.** God of War Ragnarök sets each new worker thread's mask to all ones (`~0`, and `0xFFFFFFFF` for one thread). minwine rejected that. The game then freed the thread's object while the thread was starting, and the thread called through the freed object (an access violation at a heap address, from `GoWR.exe+0x1BEE245`). Trimming the mask, as Wine does, removes the crash.

**What is inferred.** No native run sets a thread mask that is a superset of the processors. The one native evidence on affinity, `I-affinity` in `tests/guest-progs/m10_dxvk_imports.c` (runs 48496565596 and 48503769901), sets a process mask that is disjoint from the system's, and that still fails here. Whether Windows trims or fails a superset is not observed. The game reaches its menus under Proton, which trims.

The scheduling hints stay recorded and are not applied to the host (D75).
