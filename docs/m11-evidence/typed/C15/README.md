# Native run C15 of the typing work

Run 52180783864 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit c177c4fa8 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_state_probe3` and `m11_wow64_crt_state_probe3`: C14's questions again, each part in a process of its own.
  What ended C14's is ucrtbase's `_strerror_s` with a message and one unit of room: a fast fail (0xC0000409). It ends
  the last part here too; what follows it (`_getdcwd`, `_ultoa` in radix 37) was asked again in C16.
- `m11_crt_state_probe4` and `m11_wow64_crt_state_probe4`: C14's questions again, and open ones: counts without a
  buffer, the object of `localeconv` in another thread, the years in which a month is brought into its range, and
  spellings of locale names. The short buffers of ucrtbase end with the same fast fail and were asked again in C16.
- `m11_crt_repairs` and `m11_wow64_crt_repairs`: the self-checking case of D1463's repairs. One line was wrong about
  Windows and is corrected: `american.utf8` after `.UTF-8` is the same locale and keeps its Windows name.
- `crt_locale_time_windows`: a case whose expectations C14 had changed. It passes.

What follows from it is in the decisions that name this run.
