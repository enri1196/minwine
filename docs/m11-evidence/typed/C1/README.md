# Native run C1 of the typing work

Run 52144672049 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 7f805226a of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

It asks what D1460 and crt-text left inferred. `m11_cxxeh_probe2` and its forms (32 bits, and `_async`: built
without the flag of /EHs) and `m11_crt_text_probe` only observe. `m11_crt_races` and `m11_vcrt_unload` are the
self-checking tests of the repairs.

- `m11_crt_races` says `bounded no` in both DLLs and widths: the test expected of `_strlwr_s` and `_strset_s` a
  limit that Windows does not have when another thread moves the string's end. The part is taken out of the test.
- `m11_cxxeh_probe2` and `m11_cxxeh_probe2_async` end with 0xC0000409 in 64 bits, when an exception with the code
  STATUS_LONGJUMP leaves a catch block. What comes after that is asked again in C2.
- `m11_crt_text_probe` did not get past the first functions of msvcrt.dll: it took an exception for a debugger
  (0x40010006) for a fault, and ended a thread that held a lock. Asked again in C2.

What follows from it is in the decisions that name this run.
