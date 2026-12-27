# Native run C19 of the typing work

Run 52188555799 of `m11-three-games-windows.yml`, 2026-12-27 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from commit d8c00f9ee of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_repairs` and `m11_wow64_crt_repairs`: the self-checking case of D1463's repairs, with the lines for what
  C17 and C18 answered. Every line holds.
- `m11_b_p01_ucrt_learn` and `m11_b_p01_wow64_ucrt_learn`: the three lines corrected after C17 hold. In 64 bits the two
  about forwarders fail, which are about our own DLLs.
- `m11_crt_state_probe8` and `m11_wow64_crt_state_probe8`: sizes before the floating conversions and sets of a scan, the
  ends of buffers without a place, `wcstombs_s` with a count. Every part ended with 0.

What follows from it is in the decisions that name this run.
