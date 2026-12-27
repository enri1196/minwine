# D1270. Broad Windows API support: 3,954 functions move to M11 (user decision)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decided by the user on 2026-12-24.** minwine raises its support of the Windows API in general, starting from the base system, and does not rank the work by what games need. 3,954 functions of eleven DLLs that were `later` in `api/scope.txt` become M11 targets: ntdll, kernel32, ucrtbase, msvcrt, advapi32, user32, gdi32, ole32, oleaut32, shlwapi and ws2_32.

## Context

Every kernel32 and ntdll function that a milestone up to M11 planned already exists, so what programs still miss is in `later`. The work is split into 19 packages by family, built by several agents and merged as one pull request (`docs/plans/base-api-breadth.md`).

## Consequences

- `api/scope.txt` names the functions in one block ahead of the older rules.
- A function that turns out not to be reachable in this work goes back to `later`, with its reason in its package's decision. A target of M11 is a claim that the work covers it.
- A package's decision (D1271 to D1284 and D1300 to D1329) records its behaviour rules and what it left out.

## What this rules out

- A success stub added to raise the count (invariant 5). A function that cannot work here fails with the error Windows documents.
- The 2,196 functions the plan leaves out: private IPC, trace sessions, app containers, enclaves, driver entry points, COM proxy stubs and other undocumented names. They stay `later`.
- 32-bit Direct3D, `vulkan-1`, `xaudio2_9` and `msvcp140`, which are other work.
