# Native run C13 of the typing work

Run 52175225898 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 4e8bbce25 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_state_probe3` and `m11_wow64_crt_state_probe3`: ucrtbase.dll and msvcrt.dll with more modes of `fopen` and
  `_fdopen`; streams whose descriptor the program closed; times next to the limits that C12 found; character classes,
  case and conversions in "C", in code pages 1252 and 437 and in UTF-8; locale names; radixes; `_s` functions with too
  little room. The output ends after `limit 512`: the program then gave descriptor 1 another file and closed it, and
  with it the handle that it writes its lines to. What follows there was asked again in C14.
- `m11_crt_repairs` and `m11_wow64_crt_repairs`: the self-checking case of D1463's repairs. Its output ends after 13
  lines for the same reason; the exit code 2 counts two failed lines that nobody saw.
- `m11_crt_io_races` and `m11_wow64_crt_io_races`: the races of descriptors and streams, all as they should be.
- `m11_os_twins_native`, `crt_corpus19_windows`, `crt_corpus21_windows`, `crt_files21`, `crt_files21_windows`,
  `crt_locale_time_windows` and `m11_crt_gaps`: cases of minwine whose expectations nobody had asked Windows about.

What follows from it is in the decisions that name this run.
