# Native run C5 of the typing work

Run 52152076992 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from the head of `typed/c-crt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included. It asks whether the self-checking tests of D1460 to D1462 hold on Windows.

- `m11_crt_races`, `m11_cxxeh_unwinds` with the four probes it runs, `m11_vcrt_unload`, and their 32-bit
  forms: all exit 0.
- `m11_crt_edges` and `m11_wow64_crt_edges`: all but one line hold. msvcrt.dll does not know the variable that
  the test sets before it asks for the DLL: something of the first round, over ucrtbase.dll, had loaded it by
  then. The test was wrong and loads both at its start since; run C6 has the corrected one.
- `cxxeh_term` wants the name of a case as its argument, which this workflow does not give: its exit code 2
  says nothing about Windows.
