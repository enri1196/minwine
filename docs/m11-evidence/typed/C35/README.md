# C35

Run 52317019028 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included. All programs ended with 0.

- `m11_crt_state_probe19` and `m11_wow64_crt_state_probe19` observe, in `msvcrt.dll` and `ucrtbase.dll`: where the
  characters of `tmpnam`'s names come from, scans whose field is full, `setlocale` of code pages there are not,
  `scanf_s` from the standard input, the default of `_o__get_terminate`, which `float` functions a 32-bit msvcrt has, and
  what `GetFileAttributesW` says of names that `_tempnam` asks for. The two widths differ only in the `float` functions,
  of which the 32-bit msvcrt has none (`fabsf` neither has).
- `m11_msvcrt_repairs`, `m11_crt_repairs`, `m11_msvcrt_exception`, `m11_b_p19a_names_learn`, `m11_b_p19_locale` and
  `msvcrt_selfcheck` check themselves, in both widths: Windows passes every line.

What follows from it is in the decisions that name this run.
