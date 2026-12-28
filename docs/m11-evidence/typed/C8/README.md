# Native run C8 of the typing work

Run 52158403179 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 7b544e9b2 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

Asked before ucrtbase's conversion (D1463), of ucrtbase.dll and msvcrt.dll in both widths:

- `m11_crt_exit_probe`: `exit`, `_exit` and `_cexit` called from an exit function and by a second thread, what
  `_cexit` and `_c_exit` leave for a later `exit`, the names `setlocale` takes and gives back, `_wcsupr`,
  `_wcslwr`, `towupper` and `towlower` on letters whose other case is in another code page, and whether a stream on
  `NUL` is a device;
- `m11_crt_unload`: every line holds;
- `m11_crt_io_races`: every line holds but `write` and `length`, whose check was wrong: a text-mode `_read` gives
  fewer bytes than asked for, and the program took each piece for a whole text. It reads the file as it is since then.
