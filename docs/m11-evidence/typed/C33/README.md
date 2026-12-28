# C33

Run 52311437957 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included. Both programs ended with 0.

`m11_crt_state_probe17` and `m11_wow64_crt_state_probe17` observe, in `msvcrt.dll` and `ucrtbase.dll`: the arguments of
`__crtLCMapStringW` (a `_locale_t`, then an LCID), the characters beyond 0xFFFF that have another case (U+10400 to U+1044F
alone, for `LCMapStringEx` too), errno after the functions that read numbers and after `setlocale`, which formats may take
one argument twice, `%n` at the end of the input, `_tempnam`'s folders, `tmpnam_s`'s names and `fopen`'s modes with an
`a` behind the first letter.

What follows from it is in the decisions that name this run.
