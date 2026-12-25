# D1240. M11: OpenFile's errors, and SymInitialize of what is no process (amends D774, D1202)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Three rules that D774 and D1202 inferred are not Windows' and are replaced. Native run 51756426351 (Windows Server 2025, commit 33dc601e, `docs/m11-evidence/wow64-games/run-51756426351/m11_game_calls-stdout.txt`) shows it, with the same lines from the 32-bit program.

## OpenFile

- A file that `OF_VERIFY` finds changed is `HFILE_ERROR` with a last error of 0. It was ERROR_FILE_INVALID.
- A full path that does not fit `szPathName` is ERROR_INVALID_DATA (13). It was ERROR_FILENAME_EXCED_RANGE. The run asked with `OF_PARSE`; that the other styles give the same is inferred.
- `nErrCode` holds the same values (inferred: the run did not print it). The program had set the last error to 0 before the call, so whether Windows writes 0 or leaves the old error is open as well.

## SymInitialize

With `fInvadeProcess` the handle has to be a process. The run made a session for the value 0x1234, ended it, and asked again for the same value with `fInvadeProcess` TRUE: FALSE. Learn lets the value be anything unique, and says that `fInvadeProcess` enumerates the modules of the process. Without the flag any nonzero value still works, as the run shows.

Inferred: the error is ERROR_INVALID_HANDLE, and no session is left. minwine asks `NtQueryInformationProcess` whether the handle is a process. As before (D774), the only modules it knows are the calling process's.

## What the run confirmed

Of the answers that D1202 inferred: `OF_PARSE` returns 0, `OF_EXIST` and `OF_DELETE` return 1, `OF_CREATE` opens for writing, `SymGetModuleInfo64` refuses too small a size with ERROR_INVALID_PARAMETER and reports `SymExport` (4) for a DLL without a PDB.

## Coverage

`m11_game_calls` and `m11_wow64_game_calls`. They check the rules above, invade the process by its own handle, and print what is open.
