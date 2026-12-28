# C32

Run 52310217118 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included. It asks what run C31 could not.

- `m11_crt_repairs` and `m11_wow64_crt_repairs`: every line is ok.
- `m11_crt_held` and `m11_wow64_crt_held`: every line is yes. A call that a bad pointer ends leaves no lock of
  `msvcrt.dll` or `ucrtbase.dll` held.
- `m11_msvcrt_repairs` and `m11_wow64_msvcrt_repairs`: three lines are wrong on Windows, and the program with them.
  `%lln` at the end of the input stores nothing; `wcscpy` and `wcscat` may leave a text that another thread changes without
  an end.
- `m11_crt_io_races` and its 32-bit form, `msvcrt_locale_time` and `msvcrt_stdio` with theirs: ended with 0.
- `m11_crt_state_probe16` and `m11_wow64_crt_state_probe16`: observations of both DLLs: errno after `setlocale`,
  `_tempnam` and `atoi`, the texts of the `_p` and `_c` functions, `localeconv`'s objects, characters beyond 0xFFFF,
  exit functions and streams that wait.
- `m11_msvcrt_exception` and its 32-bit form: `__badioinfo.osfile` is 128, not 0.
- `m11_b_p19a_names_learn` and its 32-bit form: `_wtempnam` gives a name in the root when `TMP`'s folder and the caller's are
  both missing, not NULL; `tmpnam_s`'s name has another form than the program expects.
- `k32_collation_windows`: the keys of `wcsxfrm` are ok, those that do not fit included. Three checks of `CompareStringW`
  that say "preserved" are not what Windows answers: `NORM_IGNORECASE` for "_" and "!", for U+00DF and "ss", and
  the invariant locale for "_" and "!".

What follows from it is in the decisions that name this run.
