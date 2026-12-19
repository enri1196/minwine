# D998. ntdll exports NtRaiseHardError, which fails visibly

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

ntdll exports `NtRaiseHardError` and its alias `ZwRaiseHardError`. minwine
has no hard-error handler: on Windows, another process takes the error and
shows it. So the call writes one log line with the error status and
returns `STATUS_NOT_IMPLEMENTED`, and it does not write `Response`. It is a
guest function in ntdll, not a new system call, so `docs/abi.md`'s call
table does not change.

## Context

- **Observed under minwine (2026-12-19).** God of War Ragnarok's PS PC SDK
  packer, in `PsPcSdkAppMgr.exe`, maps clean copies of
  `\KnownDlls\ntdll.dll`, `kernel32.dll`, `kernelbase.dll`, `user32.dll`
  and `gdi32.dll`. It looks up a set of exports by name hash and reads the
  first byte of each. While `NtRaiseHardError` was missing, that read was a
  read of address 0, at `runtime.dll`'s view +0x2EC64D2 (the view is mapped
  near ntdll, D981). The packer's crash handler then started `runtime.dll`
  as a child process to write a dump (D991), and that is the process
  stops 1 and 2 of this work met (D992, D993).
- **How it was found.** Logging exports were added for all 3,434 names
  that the reference lists have and minwine's ntdll, gdi32, user32 and
  kernel32 lacked. With all of them present the read passed. A bisection
  over the 3,434 names (`target/gowr-work/ntc/bisect2.log`) left
  `NtRaiseHardError` alone. The logging export was never called in those
  runs.
- **Not observed.** What Windows answers is not probed. Neither is which
  `Response` it writes, or when the error is shown or suppressed (the hard
  error mode, `SetErrorMode`). The stub claims none of it.

## Consequences

- `api/status.txt` lists both names as `stub`.
- A program that relies on the call's answer sees
  `STATUS_NOT_IMPLEMENTED` and a log line, never a fake response.
- Making the call show a message box needs a hard-error handler. That is
  its own decision, with a native probe of the responses.
