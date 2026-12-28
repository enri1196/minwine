# Native run C14 of the typing work

Run 52178675682 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 7d4be0825 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_state_probe3` and `m11_wow64_crt_state_probe3`: C13's questions again, with the lines C13 lost. The program
  ends with a fast fail (0xC0000409) in its last part, somewhere in the operating-system twins' environment; which call
  it is was asked again in C15.
- `m11_crt_state_probe4` and `m11_wow64_crt_state_probe4`: the objects of `localeconv`; counts past the largest int;
  `_mbstrnlen` in UTF-8; Windows' names of locales; secure scans without room. It ends with a fast fail in the part
  about short buffers, whose lines are lost, and what follows was asked again in C15.
- `m11_crt_repairs` and `m11_wow64_crt_repairs`: the self-checking case of D1463's repairs. Three lines were wrong
  about Windows and are corrected: `setlocale`'s handler does run while another thread cannot use the locale;
  `_mkgmtime64` leaves the month alone for a year far out of range; and which of `exit` and another thread's `_exit`
  gives the exit code is a race.
- `crt_corpus21_windows`, `crt_scanf21_windows`, `crt_selfcheck`, `crt_task21`, `m11_b_p19_time`, `m11_crt_gaps`,
  `m11_msvcp_clair_gaps` and `m11_msvcp_locale_streams`: cases whose expectations C13 had changed. All pass.
- `m11_os_twins_native`: the operating-system twins.

What follows from it is in the decisions that name this run.
