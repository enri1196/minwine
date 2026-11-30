# D598. M9 Task 51: comctl32's DllGetVersion build is 10586, as 10.0.26100 answers; the assembly versions wait (amends D398)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D605
- **Superseded by:** —

**Decision.** `DllGetVersion` of minwine's `comctl32.dll` answers build
10586 for both versions it reports, 5.82 and 6.16, as native run r1 of
`m9_version_probe` (run 46490587453, `windows-2025`, 10.0.26100.33828,
`docs/m9-evidence/task51-version-r1-windows/`) shows:
`comctl-default-version hr=0x0 major=5 minor=82 build=10586 platform=2`
and `comctl-v6-version hr=0x0 major=6 minor=16 build=10586 platform=2`.
D398's build 19041 was minwine's choice, not an observation (Task 26's
runs printed the major and minor version only). The number is comctl32's
own constant, the same in both versions and unrelated to the update
revision, so it moves with the shared values (D594 rule 3).

**What waits.** The built-in Common-Controls assemblies (D316: 6.0.19041.1
and 5.82.19041.1, and the versioned class names `6.0.19041.1!<class>`)
keep their versions. r1's 6.0 identity is `6.0.26100.33648`
(`comctl-v6-context index=2 ...`), whose fourth part is a servicing
revision of the assembly, and r1 shows no 5.82 identity (the default
context's query answered error 87). They move with the update revision,
from the client run the user chose (D594), recorded then with D316
amended.

**Amends.** D398 (the build `DllGetVersion` reports).

**Rules out.** Composing an assembly version from the build and a guessed
revision.
