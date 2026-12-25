# D1199. M11 WoW64: data pages run in a 32-bit program that is not marked NX compatible (amends D98, D861, D1110, D1139, D1154, D1157)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1260
- **Superseded by:** —

A 32-bit process whose exe lacks `IMAGE_DLLCHARACTERISTICS_NX_COMPAT` runs with data execution prevention off: code runs from every page it can read. A 32-bit exe with the flag, and every 64-bit process, keep it on.

## Why

- Documented (Learn, "Data Execution Prevention" and `DEP_SYSTEM_POLICY_TYPE`): the default policy of client Windows is OptIn, DEP is on for 32-bit programs only when they ask for it, and it is always on for 64-bit ones. `GetSystemDEPPolicy` already answers OptIn (D1112, D1154), but D1139 kept DEP on for every 32-bit program.
- BioShock's exe (2007) has no such flag, and its entry point lies in a section that is readable data. It faulted at its first instruction. Linkers have set the flag by default only since Visual Studio 2008, so older programs, and packers with code in data sections, need this.

## What it does

- The choice is made once, from the exe's header, before any guest page is mapped. After it, the host mapping of every readable page is executable too: images, private memory, stacks, heaps and views. `PAGE_NOACCESS` and guard behaviour are as before.
- Only the host's page permission changes. `VirtualQuery` and the old protection `VirtualProtect` returns are what the program set.
- When the host refuses the execute permission for a page that does not ask for it (a file on a `noexec` mount), the page is mapped without it. Such a view does not run code.
- `GetProcessDEPPolicy` and `GetProcessMitigationPolicy(ProcessDEPPolicy)` answer flags 0 in such a process.

## Inferred, and limits

- No Windows run was made: the rule is Microsoft's documentation. That a view of a file runs too, and that `Permanent` is what is written below, are inferred.
- DEP cannot be turned on later: `SetProcessDEPPolicy` stays `ERROR_ACCESS_DENIED`, where Windows accepts `PROCESS_DEP_ENABLE` in a process without DEP. `Permanent` is therefore TRUE here, where Windows is expected to answer FALSE.
- A question about another process gets this process's answer.
- Windows has a compatibility list of its own that turns DEP off for some programs with the flag. minwine has none.

## Coverage

`m11_wow64_dep_off` and `m11_wow64_dep_on` are one program linked without and with the flag. They run code from initialized data, read-only data, the stack, the heap, private memory with changing protections, memory committed again and a pagefile view.
