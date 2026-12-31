# Native run B38 of the typing work

Run 52386937585 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit (42181f7c6). The files are as the run made them, `SHA256SUMS`
included. All of it is for D1450, the shell functions of kernelbase.

Asked with `m11_kernelbase_shell`, in both widths:

- `S-match`: `PathMatchSpecExW` and `PathMatchSpecExA` with odd flags, NULL and a list of names and patterns.
- `S-chars`: `PathGetCharTypeW` and `IsCharSpaceW` for every unit, and the A forms for every byte.
- `S-case`: which letters the searches that ignore case take for equal.
- `S-unexpand`: `PathUnExpandEnvStrings` with variables that the test sets.
- `S-qualify`: `PathSearchAndQualify`, bare names and small rooms included.
- `S-query`: `QISearch` with no object, no table and pointers to nothing.
- `S-parse`: `ParseURL`, the hashes, `PathCreateFromUrlAlloc` and the size of `StrDup`'s block.
- `S-edge`: buffers and texts that end where the memory does.

`m11_kernelbase_shell_random`, in both widths: 60 random calls of each function, one line for each. The same calls
are made with minwine's functions.

The programs' parts whose names begin with `T-` or `L-` are minwine's own and say here only what Windows does with a
text that another thread changes; `told: T-copy differs` is Windows' answer, not a failure of the run.
