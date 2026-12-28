# Native run A36 of the typing work

Run 52368174080 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1428, group 4 of ntdll's files (images, loader, resources, messages, activation contexts, debug information):

- **`m11_ntdll_loader_probe`** and its 32-bit form print what these functions answer: A35's questions and more. The parts
  `by-no-name`, `by-name-no-place`, `by-name-bad-place` and `by-mapping-no-place` end their process on Windows, each
  one of its own. The part `in-detach` shows who still finds a DLL that is being unloaded: the thread that unloads it,
  in the DLL's detach and in the notice after it. Another thread waits until the unload is over, and then the
  DLL is not there.
- **`m11_ntdll_loader`** and its 32-bit form are the tests as they were before this run. Windows does not pass two
  checks:
  - `resource.large-id`: the status is 0xC0000141, not 0xC000008A. minwine and the check now say so too.
  - `export.of-a-flat-file`: `RtlFindExportedRoutineByName` raises an access violation for a loaded module's address with
    bit 0 set. minwine answers NULL, a check of its own.
- **`m11_ntdll_pool`**, **`m11_ntdll_threads`** and their 32-bit forms pass all checks (D1427).

The probe's 32-bit form catches an exception without unwinding, so nothing that a function holds is let go there.
