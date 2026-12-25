# D1158. Files, data files, profile structures and a wait on a bad handle answer as a native run shows (amends D1119, D1120)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1261
- **Superseded by:** —

**Decision.** What D1119 and D1120 inferred about errors is replaced by what Windows
Server 2025 answered in run 51620172278
(`docs/m11-evidence/three-games/run-51620172278`, `m11_k32_files_probe`). A wait
registered on a handle that is not open raises `STATUS_THREADPOOL_HANDLE_EXCEPTION`.

## What the run shows

| call | before | the run, and now minwine |
|---|---|---|
| data file, success | the last error of the search | the last error left alone |
| image resource that is no PE file | 216 | 193, as a data file |
| `FreeLibrary` of a tagged handle again | 487 | 193 |
| `CreateFile3`, `dwSize` 7 | accepted | 87 |
| `CreateFile3`, redirects disallowed, through a link | 4395 | 160 |
| `DeleteFile2`, the same | 4395 | 4395 |
| `CreateDirectory2` with `GENERIC_READ` | accepted | 87, for a new directory and for one that exists |
| `DeleteFile2` with flag 1 of a missing file | 87 | 2 |
| `OpenFileById`, `dwSize` 5 | accepted | 87 |
| `GetFileInformationByName`, case sensitivity | not sensitive; 87 for a file | 5 for both |
| `SetSearchPathMode`, the same permanent mode again | 5 | success |
| `_lopen` with access mode 3, or sharing mode 0x50 | 87 | the file opens |
| `GetPrivateProfileStruct`, no such file or key | 2 | 24, as for another size |

The probe itself ended at `RegisterWaitForSingleObjectEx` with a handle that is not
open: exit code 0xC000070A. minwine registered such a wait before.

## What is inferred

- `CreateDirectory2` wants `SYNCHRONIZE`: Learn's example passes it, and the run asked
  without it only. What it answers with it (183 for a directory that exists, 87 for
  an undefined flag, 4395 at a link) keeps D1120's inference.
- `DeleteFile2` ignores undefined flags. The run shows only that a missing file is noticed
  first or instead.
- `_lopen`'s mode 3 reads and writes, its undefined sharing modes share everything, and
  bits beyond both are ignored.
- The exception is raised in the caller, by `TpSetWaitEx`, and for a handle that is not
  open. A handle of an object nobody can wait on, a pseudo handle and NULL keep their
  answers. The probe now asks each in a child of its own.
- Sizes above the structures' are accepted.

## What differs because of the machine

- `CreateSymbolicLink` succeeded: the runner is an administrator with developer mode, or
  either. minwine is a standard user without it (1314, D798, D833), so the probe's lines
  through its link differ. The cases turn developer mode on in their prefix and hold
  them.
- `FindResource` of string table 1 in `shell32.dll` is 1814 there and 1812 here: minwine's
  shell32 has no string table at all.

## Not observed

The probe's lines after the wait: pipe attributes, heap lists and `Beep`'s argument errors
(D1121, D1122). The probe was rewritten so that the next run reaches them.

Cases `m11_k32_files2`, `m11_k32_misc` and their `m11_wow64_` twins.
