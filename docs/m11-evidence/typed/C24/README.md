# Native run C24 of the typing work

Run 52262426302 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from commit 5ed78d7bc of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_repairs`: every line holds.
- `m11_crt_random_probe` and `m11_wow64_crt_random_probe`: hashes of 256 random calls in three rounds of each
  function of ucrtbase and msvcrt, each function in a process of its own. `_strerror_s` alone ends its processes
  with a fast fail. The `told` lines are not of the calls they name but of those 31 later; run C25 tells the calls
  that minwine answered differently.
