# Native run C11 of the typing work

Run 52165447545 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 2ad49a40a of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_crt_handler_probe2` and `m11_wow64_crt_handler_probe2`: some 400 more calls of ucrtbase.dll, of its `_o_`
  functions and of msvcrt.dll with bad arguments, on files and streams above all: the result, what `errno` and
  `_doserrno` are in the invalid-parameter handler and after the call. 77 is what they were set to before it, p a
  value that is neither small nor -1, `kept` the descriptor or stream that an earlier row opened.
- `m11_crt_state_probe` and `m11_wow64_crt_state_probe`: the names `setlocale` takes and gives, the case of every
  UTF-16 unit, `ftell`, `ungetc` and `_read` in a text file, and devices, pipes and closed handles under a
  descriptor.
- `m11_os_twins_native`: the parts of `m11_os_twins`, each in a thread of its own.
- The other programs are those of conformance cases whose expected output no native run had backed. The ones that
  need arguments ran without them.

What follows from it is in the decisions that name this run.
