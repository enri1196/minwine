# Native run E1 of the typing work

Run 52805980745 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/guest-dlls` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1436: `m11_ntdll_crt_probe`, which asks what ntdll's C runtime does at the end of memory, with NULL and in random
calls. **The run failed:** in both widths the probe ended with 0xC0000005 after 150 lines. The fault is the probe's:
`_itoa` with the base 1 writes on to the end of memory, over the probe's own variables. The 150 lines are complete as far
as they go, and E2 has them again.
