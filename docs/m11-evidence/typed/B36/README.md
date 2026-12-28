# Native run B36 of the typing work

Run 52363837236 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (99f55ae4e). The files are as the run made them,
`SHA256SUMS` included. Every program ended with 0. The run before it, 52363738363, was cancelled: its probe did not
compile.

Asked with `m11_kernelbase_files F-ends`, in both widths with the same answers:

- `CreateFileW` of a folder that is there, without `FILE_FLAG_BACKUP_SEMANTICS`, gives error 3 when the program's own
  text ends in a backslash, and else error 5. So `there\`, `there/\`, `.\`, `..\`, `C:\`, `\\?\C:\` and `\` give 3, and
  `there/`, `there\/`, `there\.`, `there\ `, `.`, `..`, `C:`, `C:.`, `C:/`, `C:\.`, `C:\..` and `/` give 5. The current
  directory makes no difference: the root of C:, C:\Windows and System32 were asked. `\\?\C:\Windows/` gives 123.
- The same under each disposition: `there\` gives 3 and `there` 5, with `CREATE_NEW` too.
- `\\?\C:` opens for reading: it is the volume.
- `FindFirstFileW` gives 123 for `\\?\C:`, `\\.\C:`, `//?/C:`, `\??\C:`, `\\?\Q:`, `\\?\nothing`, `\\?\` and `\\?\C:*`,
  and 2 for `C:`, `C:\`, `\\?\C:\` and `\\.\C:\`.

Asked with `m11_kernelbase_text`: what run B34 left open of the code pages (the end of `T-pages`).
