# Native run C22 of the typing work

Run 52259299635 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from commit 21ab58e4a of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_repairs`, `m11_wow64_crt_repairs`, `m11_crt_slice3e`, `m11_b_p16_native` and `m11_b_p16_wow64_native`: every
  line holds, the expectations corrected with C20 and C21 included.
- `m11_crt_state_probe11` and `m11_wow64_crt_state_probe11`: the letters of U+0300 to U+0FFF, U+2000 to U+2FFF and
  U+A000 to U+AFFF by `iswctype` and by `GetStringTypeW`, `_searchenv_s` for each size, `_spawnve` with lists of the
  environment. Every part ended with 0; `_spawnve` of ucrtbase faults with every list.

What follows from it is in the decisions that name this run.
