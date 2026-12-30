# D1632. sfc.dll says that no file is protected

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine has sfc.dll, with the functions that setup programs ask
before they replace a file. The answers are true of minwine: it has no Windows File
Protection, watches no file, and puts none back.

- `SfcIsFileProtected` and `SfcIsKeyProtected` return `FALSE`.
- `SfcGetNextProtectedFile` ends at once with `ERROR_NO_MORE_FILES`, which is how
  Learn has the end of the list; `ERROR_INVALID_PARAMETER` without a buffer.
- **Windows differs**: kernel32.dll and its like are protected there. A setup
  program that would replace one of them is told here that it may. What it writes
  into System32 does not take the place of minwine's own DLLs (D859, D1215).

**Left out:** the exports by number alone (`#8`, `#9`) and `SRSetRestorePoint`, which
Microsoft's DirectX setup looks up. It goes on without them and says so in its log.
`sfc_os.dll` is not there either: no program at hand loads it.
