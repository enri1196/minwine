# Native run C10 of the typing work

Run 52159816937 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit dc6264f84 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_os_twins_probe4` and `m11_wow64_os_twins_probe4`: the errors of `_putenv`, `_putenv_s`, `_wputenv`,
  `_wputenv_s`, `getenv_s`, `_findclose`, `wctomb_s` and `_wctomb_s_l` and of their OS-mode twins, which
  `m11_os_twins` had expected by analogy with their neighbours. Each twin fails as its plain function does, in its
  own state only: a text without a name or a `=` is `EINVAL` without the handler, `_findclose(0)` is `EINVAL`,
  `getenv_s` leaves `errno` alone when the buffer is too small, and a NULL buffer with a size is no error of
  `wctomb_s`. minwine's output is the same, byte for byte, in both widths.
- `m11_crt_io_races` and `m11_wow64_crt_io_races`, for D1463: every line holds.
