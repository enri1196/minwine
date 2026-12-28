# Native run C12 of the typing work

Run 52171076284 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 44d7adb75 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_state_probe2` and `m11_wow64_crt_state_probe2`: ucrtbase.dll and msvcrt.dll in a process without
  standard handles; the modes of `fopen` and `_fdopen`; how `fopen_s` shares its file; wide text in text and binary
  streams; whether the end of a file is kept; unbuffered streams; the largest and smallest times; `_gcvt_s` and its
  neighbours with a buffer that is too small; `_dup2` and `_close` of the standard descriptors; a full table of
  descriptors; `_cexit` twice; `_dpoly` when the table of coefficients ends early. A pair in parentheses is what
  `errno` and `_doserrno` are after the call; 77 is what they were set to before it.
- `m11_os_twins_native`: the parts of `m11_os_twins`, each in a thread of its own. A call that faults is named on a
  line of its own, and the part goes on behind it. After a failed check of an error stand the values that Windows has.

What follows from it is in the decisions that name this run.
