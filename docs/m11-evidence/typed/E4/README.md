# Native run E4 of the typing work

Run 52837441963 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/guest-dlls` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1436:

- **`m11_ntdll_crt_bounds`** passes in both widths: 107 checks, none fails.
- **`m11_ntdll_crt_probe`** has one more part, in both widths:
  - a counted string is not measured: what comes before a fault in it is in the buffer, in a wide function too;
  - a NULL `Buffer` with `%.3Z` gives the whole "(null)";
  - ucrtbase's and msvcrt's bounded functions end where the buffer is full as ntdll's do, and leave in the buffer what came
    before a text that cannot be read.
