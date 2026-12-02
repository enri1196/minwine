# D671. M9 Task 41: RtlGetFileMUIPath, from its native probe

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** ntdll's `RtlGetFileMUIPath` was the one Task 41 row still
without evidence (D670 item 4). The user chose to probe it and implement
it (2026-12-02).

**The run.** `m9_rtlmuipath_probe` calls the function through its public
phnt declaration:

```c
NTSTATUS RtlGetFileMUIPath(ULONG Flags, PCWSTR FilePath, PWSTR Language,
    PULONG LanguageLength, PWSTR FileMUIPath, PULONG FileMUIPathLength,
    PULONGLONG Enumerator)
```

Each call runs guarded, beside `GetFileMUIPath` with the same arguments.
The files are kernelbase, a file without `RT_MUI`, a missing file, and
`m9_mui_probe`'s generated language-neutral files and satellite. Each is
tried by default and under a thread list of it-IT. Run 46966528350 on
windows-2025 (10.0.26100.33828), built from 2ed56d5, exited 0 with 322
lines. Its output is filed unedited in
`docs/m9-evidence/task41-rtlmuipath-r1-windows/`.

**What it shows.** On every file and with every flag, the function returns
what `GetFileMUIPath` returns: the same languages, paths, lengths and
enumerator. Only the result differs, as NTSTATUS:
- **success:** 0, where `GetFileMUIPath` returns TRUE;
- **no more satellites, or a file without MUI data:**
  `STATUS_NO_MORE_FILES` (0x80000006), where `GetFileMUIPath` fails with 18
  (`ERROR_NO_MORE_FILES`);
- **both language forms:** `STATUS_INVALID_PARAMETER`, where
  `GetFileMUIPath` fails with 87;
- **a missing file:** `STATUS_NO_MORE_FILES`, not a file error.

A NULL language length and a short language buffer both give
`STATUS_NO_MORE_FILES` on these files, as r1's lines show.

**Implementation.** ntdll's `RtlGetFileMUIPath` holds the logic slice 3
put in kernelbase's `GetFileMUIPath` (D670 item 4). kernelbase calls it,
and maps the status to its BOOL and last error. The choices D670 item 4
records without evidence carry over unchanged. A conformance case compares
the probe's lines with r1. As D667 item 6 does elsewhere, it leaves out the
kernelbase lines, which depend on Windows' own satellite. The row becomes
`tested`.
