# Native run C4 of the typing work

Run 52148117732 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from the head of `typed/c-crt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

- The exception probe of C1 to C3 over vcruntime140.dll (`m11_cxxeh_probe2`, `_async`), ucrtbase.dll
  (`m11_ucrt_eh_probe`) and msvcrt.dll (`m11_msvcrt_eh_probe`), with a `throw;` of nothing inside a `try` block
  too, and which destructors ran before terminate(). `m11_cxxeh_unwinds` compares minwine with these files.
- `m11_crt_text_probe2`: what C2 left open about ucrtbase.dll and msvcrt.dll: when the environment's table is
  made, whether a thread keeps the DLL loaded that its function is in, SIG_GET, SIG_SGE and SIG_ACK as handlers,
  `wcrtomb_s` and `wctomb_s` without a buffer or a size, `_cwait` of -2 and 0, `errno` after `_putenv` and
  `getenv_s`. 77 is what `errno` was set to before the call.

What follows from it is in the decisions that name this run.
