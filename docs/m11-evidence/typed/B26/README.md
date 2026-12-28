# Native run B26 of the typing work

Run 52280766861 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel`. The files are as the run made them,
`SHA256SUMS` included.

Asked: the corrected parts of `m11_kernelbase_files`, and with `m11_kernelbase_files_probe` what was open about
kernelbase's files, volumes, device names and environment (D1444).

- `X-many` holds. Windows itself has the defects of `V-next`, `V-close`, `U-grow`, `F-close`, `F-gone`, `F-wild`,
  `T-name` and most of `L-files`.
- `ExpandEnvironmentStringsA` wants room for one more than the UTF-16 units with their NUL; with less it says one byte
  more than it needs. Where that fits and the bytes do not, it says the bytes. The text is then empty.
  `ExpandEnvironmentStringsW` has no limit of 32,767 units.
- A pattern of more than 255 characters below `\\?\` is error 87.
- `GetTempFileName` of a path that is no directory is error 267, with a number too, and the path is in the buffer. More
  than 247 characters are error 111 with the buffer as it was. No path and an empty one are the root.
- A file that is only for reading moves to another volume.
- Which names the functions for volumes take, and with which errors: the lines `volumes`. `GetDiskSpaceInformationW`
  takes any directory and gives the NT status as an `HRESULT`.
- `SetFileInformationByHandle(FileRenameInfo)` reads the name to its NUL, whatever `FileNameLength` says, and faults
  without one.
- `SetEnvironmentStringsW` takes a value of 32,767 characters with its name, and refuses one of 40,000 (87).
- `GetFinalPathNameByHandleA` gives the size that it needs without the NUL, `GetFullPathNameA` with it.
- `QueryDosDeviceW`: an empty name and one with a backslash are error 6, one that begins with it 161.
- Not answered: the probe's parts `variables`, `datafile` and the end of `volumes`. The process faulted there, and
  its output was still in the buffer.
