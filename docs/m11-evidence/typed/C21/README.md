# Native run C21 of the typing work

Run 52258090154 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from commit 0dbfd8130 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_repairs` and `m11_wow64_crt_repairs`: every line holds, those for C20's answers included.
- `m11_crt_state_probe10` and `m11_wow64_crt_state_probe10`: the units of each class, `mbsrtowcs` and `wcsrtombs` of
  characters outside the first plane, `_searchenv_s`, `_setmbcp`, `_spawnve` with a small environment, `__unDName`.
  Every part ended with 0; `_spawnve` of ucrtbase with a list of one variable faults.

What follows from it is in the decisions that name this run.
