# Native run A27 of the typing work

Run 52290304004 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

**`m11_ntdll_state`** and its 32-bit form (for D1426), all checks.

**`m11_ntdll_values_probe`** and its 32-bit form (for D1426 and D1430) observe what ntdll answers; nothing in them
is a check. The answers are the same in both widths but for `RtlEnumProcessHeaps`, sizes and offsets:
- the process heap is of kind 2 (low fragmentation) from the start, a new growable heap of kind 0 until it is set to
  2, a heap without a lock or of fixed size always (`STATUS_INVALID_PARAMETER`); another kind is
  `STATUS_UNSUCCESSFUL`;
- `RtlEnumProcessHeaps` ends at a status that is no success, `STATUS_BUFFER_OVERFLOW` too, and answers it. In 64
  bits it answers the last success of the routine as well, in 32 bits `STATUS_SUCCESS`;
- `RtlQueryEnvironmentVariable_U` wants room for the NUL, and leaves an empty text when there is too little;
- an expansion that does not fit leaves what goes before the first value that does not;
- a value with a NUL in it is refused; a variable that is set again keeps its name as it was written first;
- `RtlCreateEnvironmentEx` refuses the flags 2, 5 and 8 (`STATUS_INVALID_PARAMETER_3`) and 4
  (`STATUS_INVALID_PARAMETER_MIX`) when it has a source;
- `RtlGetFullPathName_UstrEx`: no prefix on a failure, no type for a device, an empty name or one of spaces, and
  without a string the size needed has no NUL in it;
- `RtlDosSearchPath_Ustr` takes `.\` and `..\` names against the current directory with flag 2;
  `RtlDosSearchPath_U` takes an empty path as the current directory;
- `RtlNtPathNameToDosPathName` keeps a NULL part, and refuses `\??\` alone when its part is asked for;
- an API set's name with `.dll` is `STATUS_INVALID_PARAMETER`; `COM` with a superscript digit is a device;
- the results of `_stricmp`, `strncmp`, `memcmp` and their like, and the widths of `%ls`, are what minwine's ntdll
  gives.

The parts `heap-statuses` and `dll-directory` ended with an access violation in Windows' own code, so what comes
after it in them was not observed; run A28 asks again.

**`m11_wow64_ntdll_high_heap`** (for D1426): 256 KB or more stay free below 2 GB there, and the heaps go in it, so
`heap.high` and `heap.high-fixed` fail and the others show nothing about a heap above 2 GB.
