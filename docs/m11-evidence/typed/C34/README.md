# C34

Run 52312435382 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included. Both programs ended with 0, and both widths said the same.

`m11_crt_state_probe18` and `m11_wow64_crt_state_probe18` observe, in `msvcrt.dll` and `ucrtbase.dll`: the letters and
numbers of the names of `tmpnam`, `tmpnam_s`, `_wtmpnam` and `_wtmpnam_s`, what `_get_terminate` and `set_terminate` say at
the start and in a new thread, errno after the `_p` functions and after `_strtol_l` and its like, errno of `setlocale` for
one category, what `%n` stores where the input has ended, and the case of UTF-8 letters beyond U+FFFF.

What follows from it is in the decisions that name this run.
