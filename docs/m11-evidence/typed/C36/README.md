# C36

Run 52322736918 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included. All programs ended with 0.

- `m11_msvcrt_repairs` and `m11_crt_repairs`, in both widths, check themselves: Windows passes every line. New since run
  C35 are the names of `tmpnam`, two ends of scans, `_getmbcp` after `_setmbcp(-3)`, and what `msvcrt_stdio` no longer
  prints because Wine answers it differently.
- `msvcrt_stdio`, `crt_files21`, `m11_crt_slice3a` and `m11_crt_slice3e` print what the goldens recorded under Wine have,
  but for the standard input, which the runner redirects.

What follows from it is in the decisions that name this run.
