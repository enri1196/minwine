# Native run A56 of the typing work

Run 52793667787 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1432: `m11_ntdll_calls`, the test as it is now, without its part `own`. Since A55 five checks came in: `NtAllocateUuids`
writes nothing when one of its four places is bad. All 160 checks pass in both widths.
