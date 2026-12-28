# Native run C23 of the typing work

Run 52261477139 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from commit e85c2a1d3 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_repairs`, `m11_wow64_crt_repairs` and `m11_crt_slice3b`: every line holds.
- `m11_crt_random_probe` and `m11_wow64_crt_random_probe`: hashes of 256 random calls of each function. The first
  `_strerror_s` whose buffer is too short for its message ended both with a fast fail, after 88 functions; run C24
  has each function in a process of its own.
