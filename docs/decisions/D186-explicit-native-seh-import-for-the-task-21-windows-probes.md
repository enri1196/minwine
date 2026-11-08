# D186. Explicit native SEH import for the Task 21 Windows probes

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-05. Task 21 Windows Server 2025 run
[42084647629](https://github.com/enri1196/minwine/actions/runs/42084647629)
compiled all four probes but failed to link each with LNK2001 for
`__C_specific_handler`: MSVC's x64 `__try`/`__except` requires the helper,
and `/nodefaultlib` excludes its default runtime support. The earlier
llvm-mingw cross-build missed this because its Kernel32 import library
also supplies that symbol.

Build a one-symbol import library from `tests/windows-probes/task21/seh-handler.def`
with MSVC's `lib`, and link ntdll's native `__C_specific_handler` explicitly.
This preserves the probes' own entry point and absence of a linked CRT;
probed exports still resolve through `GetProcAddress`. Include the definition
file's hash in the source record and point build failures to `build-log.txt`.
Local LLVM cross-build/link checks pass for all four probes with imports
limited to Kernel32 and this ntdll helper; native MSVC execution remains to
be rerun. No runtime behaviour, API status or milestone gate changes.
