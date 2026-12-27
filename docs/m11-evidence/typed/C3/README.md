# Native run C3 of the typing work

Run 52146882166 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from the head of `typed/c-crt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

The probe of C1 and C2, `m11_cxxeh_probe2`, over the exception functions of ucrtbase.dll (`m11_ucrt_eh_probe`)
and of msvcrt.dll (`m11_msvcrt_eh_probe`) too, which have copies of their own. msvcrt has no
`__current_exception`: its `current` lines say 0 always. New questions: whether the copy constructor's own
destructors ran before the process ends (`abort.destructors`), an exception out of a noexcept function (clang's
is a cleanup that calls vcruntime140's `__std_terminate`; the program's own one ends with 0x4C over the other
two DLLs), and a `throw;` of nothing.

What follows from it is in the decisions that name this run.
