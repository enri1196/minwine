# Native run A38 of the typing work

Run 52376623178 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1428, group 4 of ntdll's files:

- **`m11_ntdll_loader`** and its 32-bit form pass all checks.
- **`m11_ntdll_loader_probe`** and its 32-bit form have one part more than in A37, `through-kernel32`: what
  `QueryActCtxW`, `QueryActCtxSettingsW` and the `FindActCtxSection…` functions answer for the questions that `two-wrongs`
  puts to ntdll. `QueryActCtxSettingsW` refuses flags and a missing name with error 87 whatever else is asked, and
  the `FindActCtxSection…` functions refuse a missing answer structure; ntdll refuses neither, so kernel32 or
  kernelbase does.
  The part `cut-files` is the one of A37, and the 64-bit program answers differently: 0 for a file that ends before its
  imports, not 0xC0000221. The 32-bit program answers 0xC0000221. Windows reads the imports behind the file's view, so the
  answer goes by what lies there. The check `verify.a-cut-file`, which passed in both runs, is one of minwine's own from
  now on.
- The last line's `failures=4` counts questions that raise.
