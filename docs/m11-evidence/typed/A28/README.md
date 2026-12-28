# Native run A28 of the typing work

Run 52296322397 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

**`m11_ntdll_state`** and its 32-bit form, and **`m11_wow64_ntdll_full_heap`** (for D1426): all checks pass.

**`m11_ntdll_follow_probe`** and its 32-bit form (for D1426) ask again what run A27 left open; nothing in them is a
check. What they show:
- `RtlEnumProcessHeaps` in 32 bits calls the routine once a heap and answers `STATUS_SUCCESS`; in 64 bits it goes
  round once more and answers the routine's last success;
- `RtlQueryHeapInformation` of class 1 answers 1;
- `RtlCreateEnvironmentEx`: which flags go with a source and which without one;
- `RtlDosSearchPath_U` adds no extension to a name with a `.` anywhere, and an empty part before a `;` is the
  current directory;
- `C:` alone is the drive's current directory; dots and spaces before a last `.` go with it; a name that is too long
  and a device in a directory that is not there are `STATUS_OBJECT_NAME_INVALID`;
- `RtlGetFullPathName_UEx` answers a status and gives the bytes needed in its last argument;
- `LdrSetDllDirectory` refuses a `;` (`STATUS_INVALID_PARAMETER`), `LdrAddDllDirectory` a directory that is not
  there (`STATUS_OBJECT_NAME_NOT_FOUND`).

**`m11_wow64_ntdll_high_heap`** (for D1426) fails `heap.high` and `heap.high-fixed`: the test left the free region
below 4 MB, so the heaps went there. This says nothing about a heap above 2 GB.
