# Native run C2 of the typing work

Run 52145886854 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 3845ba95d of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

It asks again what C1 did not answer, and more about the C runtimes. All programs but `m11_crt_races`, the
self-checking test of the repaired races, only observe, in 64 and 32 bits.

- `m11_cxxeh_probe2` and `_async`: STATUS_LONGJUMP out of a catch block is a child process now (in 64 bits it
  ends with 0xC0000409 again). They also ask which exception is the current one when terminate() is called, and
  tell abort() from terminate() by a SIGABRT handler.
- `m11_crt_text_probe`: both DLLs to the end this time.
- `m11_crt_handler_probe`: for some 260 calls of ucrtbase.dll and msvcrt.dll with bad arguments, what `errno` and
  `_doserrno` are in the invalid-parameter handler and after the call. 77 is what they were set to before it, p a
  value that is neither small nor -1.

What follows from it is in the decisions that name this run.
