# Native run A35 of the typing work

Run 52353847227 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1427: **`m11_ntdll_pool`**, **`m11_ntdll_threads`** and their 32-bit forms pass all checks.

For D1428, group 4 of ntdll's files (images, loader, resources, messages, activation contexts, debug information):

- **`m11_ntdll_loader_probe`** and its 32-bit form print what these functions answer. Their part `handles` ends at
  `LdrGetDllHandleByName(NULL, NULL)`, which ends the process on Windows; A36 asks its other questions again.
- **`m11_ntdll_loader`** and its 32-bit form are the tests as they were before this run. Windows does not pass these
  checks, which is why they became checks of minwine's own or were changed:
  - `reference.handle-ex`: Windows leaves a reference behind when the answer cannot be written.
  - `notice.not-registered`: Windows keeps the function registered in that case. minwine now does too.
  - `verify.section`: 0xC0000022 for a section of these rights.
  - `delay.resolved`, `delay.slots`: the descriptor is not in the image's directory.
  - `leaves.context-stack`: Windows leaves a block behind each time.
