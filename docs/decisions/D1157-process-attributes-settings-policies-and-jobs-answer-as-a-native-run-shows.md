# D1157. Process attributes, settings, policies and jobs answer as a native run shows (amends D1110, D1112, D1113, D1154)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1199, D1260
- **Superseded by:** —

**Decision.** The error numbers, sizes and defaults that D1110, D1112 and D1113
inferred are replaced by those of Windows Server 2025 in run 51620172278
(`docs/m11-evidence/three-games/run-51620172278`, `m11_k32_procmem_probe`).
D1110's rule stays: a policy nothing enforces is accepted and never reported as
on.

## Creation attributes

| case | before | the run, and now minwine |
|---|---|---|
| a list that is full, also for an attribute it holds | 122 or 698 | 31 |
| sizes | Learn's | UMS threads unknown (50); mitigation policy 4, 8, 16; audit policy 4 too; security capabilities of a wrong size 87; 0x20010 takes 8 bytes; 0x2001D any size but 0 |
| machine 0 | 87 | the image's own |
| another machine than the image's | 87 | 216 |
| a mitigation bit that does not exist, an audit of DEP | accepted | 87 |
| protection level, optional XState features | accepted or 50 | 87 |
| security capabilities without an AppContainer | 50 | 87 |

Inferred: that Windows checks a mitigation policy against the options mask it
reports; that DEP's and SEHOP's byte of the audit policy is what cannot be
audited (the run set bit 0); that an attribute given twice with room for more is
698; that a protection level is taken with `CREATE_PROTECTED_PROCESS`, which
minwine refuses by itself; that a 32-bit program sees the same with its own
pointer sizes and machine. An AppContainer stays `ERROR_NOT_SUPPORTED`. The
names of 0x20010 (win32k filter) and 0x2001D (trusted app) are mingw-w64's
(`winbase.h`), not the run's. The filter is accepted and not enforced, as D1110's
policies; a trusted app is refused at the start, `ERROR_NOT_SUPPORTED`.

## Mitigation policies

- A call that leaves out a flag that is on is `ERROR_ACCESS_DENIED`. The run shows
  it for ASLR and strict handle checks; for the others it is inferred.
- DEP of a 64-bit process is `ERROR_NOT_SUPPORTED`, on or off. Control flow guard and
  shadow stacks are `ERROR_ACCESS_DENIED`; the system call filter, payload
  restriction, pointer authentication and SEHOP `ERROR_INVALID_PARAMETER`.
- A NULL buffer faults: the probe's section ended with 0xC0000005 at that call.
- **Still different:** after a success Windows reports the policy as on. minwine
  reports it as off (D1110), because nothing enforces it.

## Settings and queries

| function | the run, and now minwine |
|---|---|
| `Get`/`SetProcessInformation` | a wrong size is 24, an unknown class 87, a NULL buffer 998; power throttling needs its version for the query; class 11 succeeds (its value here, 0, is a choice) |
| `SetProcessWorkingSetSizeEx` | the default-limits flag (16) is taken |
| `SetProcessShutdownParameters` | level 0x500 is taken, though Learn's list ends at 0x4FF; an unknown flag is 641 |
| `GetProcessDEPPolicy` | succeeds in a 64-bit process, against Learn; the flags it gives (on, permanent) are inferred |
| `GetSystemFileCacheSize` | 256 and 2^32 pages |
| `SetSystemFileCacheSize` without the privilege | 5 |
| `GetNumaProximityNode(Ex)` of an unknown domain | 1168 and node 0; Learn has node 0xFF |
| `CreateJobSet` | 50 whatever the arguments |
| `QueryIoRateControlInformationJobObject` | 24 for a job without a control |
| `SetIoRateControlInformationJobObject` | success for a control that is off; one that is on stays `ERROR_NOT_SUPPORTED`, not asked yet |
| `WinExec` | an empty line is 0 with 87; a file that is no program 0 with 216, against Learn's 11 |

`GetProcessesInVirtualizationContext` takes a package family name, a string. The
probe gave it a process handle, and its section ended with 0xC0000005 at that call,
as a function that reads a string through its first argument would. That is an
**inference**: mingw-w64's headers do not declare the function, no Learn page was
found (D1112), and the SDK's `appmodel.h` was not at hand to check. The answer
for a package that is not installed is inferred too. The probe asks both again.

## What stays as it was, and why

- `GetSystemDEPPolicy` was 3 (`OptOut`), the default of Windows Server. minwine
  says 2 (`OptIn`), the documented default of client Windows (D1112, D1154).
- The effective policies after a success, as above.

## What it rules out

Copying from the run what belongs to its machine: a server's DEP policy or what a
virtual machine shows.

Cases `m11_k32_create`, `m11_k32_process` and their `m11_wow64_` twins.
