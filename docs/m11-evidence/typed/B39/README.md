# Native run B39 of the typing work

Run 52911270050 of `m11-three-games-windows.yml`, 2026-12-31, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit. The files are as the run made them, `SHA256SUMS` included. It is for
D1450, the shell functions of kernelbase.

`m11_kernelbase_shell_more` makes 300 other random calls of each function that `m11_kernelbase_shell_random` calls,
one line for each: the rules read from run B38 are checked with them, and what B38 had too few calls for is read here.
