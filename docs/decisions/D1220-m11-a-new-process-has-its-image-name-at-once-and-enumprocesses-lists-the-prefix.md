# D1220. M11: a new process has its image name at once, and EnumProcesses lists the prefix (amends D543, D771, D1201)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The creator of a process writes the child's image path into the child's slot of the prefix region before the child runs. `EnumProcesses` lists the processes toolhelp lists.

## What was wrong

D543 left it to each process to record its own path, which it did after mapping its DLLs. For the 80 to 100 ms before that, `QueryFullProcessImageNameW` failed with `ERROR_GEN_FAILURE`, `GetProcessImageFileNameW` and `GetProcessVersion` failed too, and toolhelp gave an entry without a name. A child made with `CREATE_SUSPENDED` had no name until it was resumed. The id, exit code, times, basic information and WoW64 state were right from the start.

## What changed

- `launch_image` records the path it starts, in both widths. The child still records its own later: it is the same string.
- `K32EnumProcesses`, and psapi's `EnumProcesses` through it, gave the calling process only (D771). They now give the ids of `SystemProcessInformation` (D832): the idle process, the system process and the prefix's processes. The host's processes stay out, as D771 rules.
- `WaitForInputIdle` no longer retries for the name (D1201).
- A 64-bit program that starts a prefix session in a slot a 32-bit process had left no longer looks like a 32-bit process to the others: the slot's mark is cleared.

## Not observed

What Windows answers for the name of a process that has ended is an `observe` line of the program; here the name stays as long as its slot does.

## Coverage

`m11_new_process` and `m11_wow64_new_process`, self-checking: one new process per question, running and suspended. Unit tests `a_reserved_members_image_path_is_known_before_it_runs` and `a_roots_slot_does_not_keep_the_last_members_32_bit_mark`.
