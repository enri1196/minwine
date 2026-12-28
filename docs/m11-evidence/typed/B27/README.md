# Native run B27 of the typing work

Run 52289337856 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (4f5737751). The files are as the run made them,
`SHA256SUMS` included.

Asked: what B26 left open about kernelbase's files and names (`m11_kernelbase_files_probe`, D1444), and the open
questions about its memory, waits, threads, processes, modules, namespaces and snapshots
(`m11_kernelbase_threads_probe` and its 32-bit twin, D1445), with the self-checking tests of both.

- `SetEnvironmentVariableW` keeps values and names of any length (65,540 characters tried). `SetEnvironmentStringsW`
  takes a name and a value of up to 32,767 characters each.
- An empty name and none are error 3 in most functions, `FindFirstFile`, `FindFirstStreamW` and the template of
  `CreateDirectoryExW` included; `CreateHardLinkW`, `ReplaceFileW` and `LoadLibraryExW` say 87.
- `NtFlushBuffersFile` of `NUL` is `STATUS_INVALID_DEVICE_REQUEST`.
- `GetVolumeInformationW` takes `C:` where the current directory of the drive is its root. This settles runs
  52106714478 and 52280766861, which seemed to disagree.
- `GetVolumePathNameW` keeps the name's prefix and the case of its drive.
- A thread's stack guarantee is never less than 8,192 bytes (4,096 in a 32-bit process) and never shrinks.
- A guard page is a bad pointer for the `IsBad...Ptr` functions. The page stays one when it is not touched.
- `CreateProcessW` hands on the title, the position and the colours; a line of 32,767 characters is error 206.
- `SetPriorityClass` with several classes takes one of them; `SetThreadPriority` takes -16 and 16.
- Windows itself has the defect of `W-patch` (two threads that write into one page of code), and most of `L-threads`.
- `m11_kernelbase_files` failed in `A-sizes` (the buffer of a path that does not fit), and
  `m11_wow64_kernelbase_threads` in `M-guard` and `M-odd`: there the test's own handler sees the exception first.
- The probe's parts `volumes`, `datafile-free` and `writes` ended at a wrong handle, after their last question but one.
