# Native run B19 of the typing work

Run 52178071060 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 2123136a0 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.

Asked: do the tests of kernel32's suspected defects hold on Windows (D1443)?

- `m11_kernel32_edges`, both widths, what is asked: 9 of 10 parts. `C-names` fails: `AddLocalAlternateComputerName`
  and `RemoveLocalAlternateComputerName` of several threads give errors 234 and 1168, and names stay. It is one of
  minwine's own checks now.
- An edit of an INI file that is not there and that changes nothing makes the file, and it stays.
- An INI file that another holds open is written and read when that one shares it for reading and writing, a
  writer too; error 32 otherwise.
- `WritePrivateProfileStructW` of 2 GB in a 32-bit process: FALSE, error 87.
- `WerRegisterRuntimeExceptionModule`: 16 modules, then 0x8007007A; a module that is there already is S_OK and
  counts once.
- The parts that are only told: Windows writes a resource into the file whose update got the handle of the one that
  ended (`U-handle`), faults for searches and backup contexts that are none, and keeps blocks, views and handles
  when a pointer is bad (`L-texts`, `H-views`, `G-files` in a 32-bit process). `LZCopy` of a file that is closed
  meanwhile gives -1, and the file is closed (`Z-close`).
