# Native run A30 of the typing work

Run 52300446164 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included. All of it is for D1426.

**`m11_ntdll_state`** and its 32-bit form: all checks pass but two of `search.parts`. They wanted an empty text from
`RtlDosSearchPath_U` when it finds nothing; Windows leaves the buffer as it was.

**`m11_wow64_ntdll_high_heap`**: all checks pass. Nothing is free below 2 GB, so the heaps are above it.

**`m11_b_p04_path_checks`** and its 32-bit form: one check fails, line 94. For a short buffer and the name
`C:/dir/./sub/../file.txt` Windows asks for another size than the 32 bytes that the full path needs.

**`m11_ntdll_follow_probe`** and its 32-bit form have the parts `path-rest`, `path-strings` and `directory-missing`
now, whose answers are the same in both widths:
- `RtlGetFullPathName_UEx` answers `STATUS_SUCCESS` for a short buffer too, with the bytes needed, the NUL included; the
  buffer has an empty text then, as with `RtlGetFullPathName_U`. A size without a buffer raises;
- a device in a file (`C:\Windows\win.ini\nul`) is one, a device in what is not there is none;
- a name whose full path is too long is `STATUS_OBJECT_NAME_INVALID`, a name that is too long itself
  `STATUS_NAME_TOO_LONG`. An NT path of a long name is refused with the second (this program has no manifest for long
  paths);
- `RtlDosSearchPath_Ustr` with two strings and no place to say which is `STATUS_INVALID_PARAMETER`;
- `RtlGetFullPathName_UstrEx` raises without a place for the type or for whether the name is invalid;
- `LdrAddDllDirectory`: the status that asking for the directory's attributes gives.
