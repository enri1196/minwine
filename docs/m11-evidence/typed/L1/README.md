# Native run L1 of the typing work

Run 52143568863 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 6ad1ada6a of `typed/guest-dlls`. The files are as the run made them, `SHA256SUMS` included.

It asks what D1420, D1440 and D1460 inferred: the programs `m11_first_dlls_probe`, `m11_small_probe` and
`m11_cxxeh_probe` only observe. `m11_first_dlls`, `m11_small_edges` and `m11_cxxeh_edges` are the self-checking
tests of the repairs; one that says `no` or `FAIL` here expects something that Windows does not do, or gives
Windows an input that it refuses. `m11_small_edges` ends early in both widths, by an access violation (exit code
-1073741819) in `IcmpSendEcho` with a closed handle, as the probe shows too.

What follows from it is in the decisions that name this run.
