# Native run B3 of the typing work

Run 52146704447 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 92b067a21 of `typed/b-kernel` (the workflow builds the test programs alone; that commit's own
mpr.dll does not build, which the next one repairs). The files are as the run made them, `SHA256SUMS` included.

`m11_small_edges` and `m11_wow64_small_edges`, corrected by run B2, pass: 67 and 63 checks. These are the programs
of the two conformance cases (D1442).
