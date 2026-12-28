# Native run B25 of the typing work

Run 52261661644 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel`. The files are as the run made them,
`SHA256SUMS` included.

Asked: what does Windows do where kernelbase's files, searches, copies and environment have suspected defects
(D1444, `m11_kernelbase_files`)? Both widths answer alike unless said.

- Holds: `F-next`, `C-cancel` (a cancelled copy takes away its own file), `N-alias`, `U-line`, `U-utf8`.
- A pattern of 255 characters or more is not found with error 3, where the whole path is longer than MAX_PATH.
- `SetEnvironmentStringsW` looks at the whole block first: a refused or bad one changes nothing. An empty block is
  refused (87). An entry that comes twice stays twice. A name of 32,767 characters is taken, one of 65,534 refused.
- `ExpandEnvironmentStringsA` in a UTF-8 process counts bytes: 11 for a text of 10 and its NUL, 12 when asked without
  room, and an empty text when the room is too small.
- `GetTempFileNameA` refuses a name that is too long for its 260 bytes with error 234.
- `R-length` asked wrongly: Windows faults for the right length too, since the name had no NUL behind it. The "value"
  lines of `E-block` have a second entry without an equals sign. Both are asked again in the next run.
- Windows has these defects itself: `U-grow`, `F-close`, `F-gone`, `F-wild`, `T-name`, and most of `L-files`.
