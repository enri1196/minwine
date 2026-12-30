# D1644. M11: kernel32's time functions and CreateProcessAsUser are code

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `CreateProcessAsUserA`, `CreateProcessAsUserW`, `timeBeginPeriod`, `timeEndPeriod`,
`timeGetDevCaps`, `timeGetSystemTime` and `timeGetTime` of `kernel32.dll` are functions of its own.
Each loads advapi32.dll or winmm.dll at its first call and calls the function there. D1641 had made
them forwarders.

**Why.** Windows' kernel32 has code for the seven, not forwarders (native run 49113584341), which
case `m11_exports` checks and D1641 had broken. A forwarder also loads the other DLL when a program
only looks the function up.

**What differs from Windows.** There the functions need no other DLL (inferred: they are code, and
kernel32 imports neither). Here one place keeps the timer periods, winmm's, and one place
decides which tokens can start a process, advapi32's.

Cases `m11_exports`, `m11_peb_ntdll` and `m11_wow64_peb_ntdll`.
