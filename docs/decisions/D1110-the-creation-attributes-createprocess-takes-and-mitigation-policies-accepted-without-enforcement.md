# D1110. The creation attributes CreateProcess takes, and mitigation policies accepted without enforcement (amends D278, D861)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1157, D1199, D1260
- **Superseded by:** —

**Decision.** CreateProcess carries out the attributes that say where a process belongs,
accepts the policies that restrict one without enforcing them, and refuses the rest with
a real error. `SetProcessMitigationPolicy` follows the same rule. What is not enforced is
never reported as on: `GetProcessMitigationPolicy` goes on answering D861's defaults.

The user agreed the scope (kernel32's missing and broken functions) on 2026-12-24. D278
took the handle list only, D655 added the pseudoconsole; everything else was
`ERROR_NOT_SUPPORTED`, which stops launchers and Chromium-based programs.

## Who passes what

From Chromium's sources at `main`, read on 2026-12-24:

| attribute | source |
|---|---|
| mitigation policy, handle list | `base/process/launch_win.cc` |
| child process policy (4 bytes), all application packages policy, job list, security capabilities, component filter | `sandbox/win/src/startup_information_helper.cc` |
| `SetProcessMitigationPolicy` on itself: ASLR, strict handles, system calls, extension points, dynamic code, fonts, signature, image load; a refusal ends the process | `sandbox/win/src/process_mitigations.cc` |

Which game launchers pass which attributes was not observed: none of theirs was traced.
The parent process and the hints come from Learn's list (`UpdateProcThreadAttribute`).

## The attributes

| attribute | minwine |
|---|---|
| handle list, pseudoconsole | as before (D278, D655) |
| parent process | **takes effect**: the parent the process list and the child report. The handle needs `PROCESS_CREATE_PROCESS`. With another process as the parent and inheritable handles asked for: `ERROR_NOT_SUPPORTED`, as they would have to come from that process |
| job list | **takes effect**: the child is in each job before it runs. Each handle needs `JOB_OBJECT_ASSIGN_PROCESS` |
| preferred node, group affinity, ideal processor | checked against the system's processors, then nothing: Linux schedules the child |
| machine type | AMD64 only |
| protection level | the creator's own (`PROTECTION_LEVEL_SAME`) only |
| optional XState features | none (0) only |
| mitigation policy, mitigation audit policy, child process policy, desktop app policy, all application packages policy, component filter | **accepted, not enforced** |
| security capabilities (AppContainer), another protection level or XState feature, UMS threads, anything unknown | `ERROR_NOT_SUPPORTED` |

The six accepted policies restrict or report on the child. minwine is no sandbox (D89), a
program that asks for them does not depend on them to work, and a child that asks with
`GetProcessMitigationPolicy` is told that the policy is off. An AppContainer is different: the child would run with another
identity and other folders, so it is refused.

## SetProcessMitigationPolicy

- Accepted without enforcement: ASLR, dynamic code, strict handle checks, system call
  disable, extension points, signature, fonts, image load, payload restriction, child
  process, side channel isolation, redirection trust. Undefined flags are
  `ERROR_INVALID_PARAMETER`.
- DEP is on and permanent here. Turning it on succeeds; turning it off is
  `ERROR_ACCESS_DENIED`.
- `ERROR_NOT_SUPPORTED`: control flow guard, the system call filter, shadow stacks,
  pointer authentication, SEHOP.
- The options mask is read only (Learn): `ERROR_INVALID_PARAMETER`.

## Documented and inferred

**Documented** (Learn, `UpdateProcThreadAttribute`, `CreateProcess`,
`SetProcessMitigationPolicy`): each attribute's value type, the rights of the parent and job
handles, `ERROR_BAD_LENGTH` for a size, that a policy cannot be made less restrictive.

**Inferred**, and asked by `tests/guest-progs/m11_k32_procmem_probe.c`: the errors for
a hint out of range and an unknown machine (87), for the same attribute twice
(`ERROR_OBJECT_NAME_EXISTS`, 698), for an unknown attribute (50, at the update), for a NULL
parent (6), for DEP turned off, for a NULL policy buffer and undefined flags; the success of an ASLR call
that leaves out a flag that is on.

**A known difference:** after a successful `SetProcessMitigationPolicy`, Windows reports the
policy as on; minwine reports it as off.

## What it rules out

Reporting a policy as on while nothing enforces it, and refusing a policy only because
minwine does not enforce it.

Cases `m11_k32_create`, `m9_createprocess`.
