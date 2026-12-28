# Native run B33 of the typing work

Run 52350073506 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (d53c21823). The files are as the run made them,
`SHA256SUMS` included.

Asked: what the registry's runs B31 and B32 left open (`K-tree`), the repaired `R-strings`, the parts of
`m11_kernelbase_files` and `m11_kernelbase_threads` that minwine does not hold yet (`F-kept`, `P-rights`), and for the
first time `m11_kernelbase_text`, the functions for texts and locales. Every part that is asked of Windows holds, in both
widths, but for `T-answers` of the texts, which only prints: it wrote more than the runner takes in the 30 seconds that a
part has, so its answers for locales and formats are missing here (they are in run B34).

- `RegCopyTreeW` between two keys without a class is no error whatever the depth and the names. To a key with a class it
  is error 87 and nothing is copied; so is the test's own key, which has one, to a key without.
- `RegEnumKeyExW` whose name and class both do not fit gives 0 as the class's size and leaves the name's.
- `F-kept` holds: a file keeps HIDDEN, SYSTEM, TEMPORARY and READONLY from its making, beside ARCHIVE, and `CREATE_ALWAYS`
  over a hidden or system file without that attribute is error 5.
- `P-rights` holds: `GetProcessId` of a handle that may only wait or terminate is error 5.
- `CREATE_ALWAYS` and `OPEN_ALWAYS` of a folder's name that ends in a backslash are error 3, `CREATE_ALWAYS` of a name
  that nothing has and that ends in one is error 267.
- The `lstr` functions catch the fault of a bad pointer in 64-bit programs and give 0; in 32-bit programs they raise it.
- `lstrcmp` and `lstrcmpi` compare as `CompareString` does, word by word, not by the units.
