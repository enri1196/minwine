# Native run A37 of the typing work

Run 52372683455 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included. The 32-bit programs were not named, so only the 64-bit ones ran.

For D1428, group 4 of ntdll's files:

- **`m11_ntdll_loader`** passes all checks.
- **`m11_ntdll_loader_probe`** has five parts more than in A36, from `cut-files` on:
  - `no-ids` corrects what A36 seemed to say. The status 0xC0000141 belongs to the first look-up that finds nothing in a
    mapping, whatever is asked; every later one says 0xC000008A. It has nothing to do with an ID that is too large.
  - `two-wrongs`: `RtlQueryInformationActivationContext` looks at its flags first (0xC00000EF), then at the class, then at
    the buffer. A wrong context raises.
  - `cut-files`: a file whose headers are cut off passes with a sum of 0.
