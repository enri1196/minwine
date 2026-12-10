# D784. M10: what Witcher 3's native run 48553838401 observed (amends D779, D780, D781)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D786
- **Superseded by:** —

**Decision.** Native run 48553838401 of
`.github/workflows/m10-witcher-windows.yml` ran at 8a0d4eda on
windows-2025. Its files are in
`docs/m10-evidence/witcher3/run-48553838401/`. `m10_witcher_imports` ran
to its end with two failures. Both are fixed here, and the lines it
observed for the first time are checks now.

## secur32's tables (amends D779)

Windows' W and A tables have `dwVersion` 1, not D779's 5. Both of
minwine's tables now say 1. Windows left two of the program's 24 named
function slots NULL, and the run printed only the count. Which two is
not recorded, so minwine still fills every slot but the four reserved
ones (inferred). The observe line now prints each table's NULL slots by
number, for the next run to settle. Windows has security packages,
Schannel among them, and minwine has none: that is D779's stated limit
and stays.

## The small locale-name buffer (amends D780)

`GetUserDefaultLocaleName` with a buffer of 2 units failed with error 266
(`ERROR_CANNOT_COPY`), not Learn's 122. minwine now answers 266.
`GetSystemDefaultLocaleName` answers 266 too; that is inferred, and an
observe line prints Windows' answer. `LCIDToLocaleName` keeps Learn's
122: the run did not probe it. The check now wants 266.

## Answers seen for the first time

- `RegisterDeviceNotificationW` with a NULL filter: NULL and 87
  (`ERROR_INVALID_PARAMETER`). minwine gave 13, D781's inference; now 87
  (amends D781).
- `InternetGetConnectedState` answered TRUE with flags 0x12,
  `INTERNET_CONNECTION_LAN` with `INTERNET_CONNECTION_CONFIGURED`.
  minwine gave LAN alone; now both when connected. FALSE still gives no
  flags (inferred: the runner was online) (amends D780).
- `GetLogicalProcessorInformationEx` with a NULL length is 87, as minwine
  answered.
- `CoInitializeSecurity` on a thread with no apartment is
  `CO_E_NOTINITIALIZED`, as minwine answered.
- Each relationship's records come together, as minwine gives them.

The first four are checks now. The last stays a relation printed by the
observe line, since the runner's layout is never printed.

## Files

- `guest-dlls/secur32/src/lib.rs` (`VERSION` 1).
- `guest-dlls/kernelbase/src/nls.rs` (`put_name`'s too-small error,
  `ERROR_CANNOT_COPY`).
- `guest-dlls/user32/src/devnotify.rs` (a NULL filter
  `ERROR_INVALID_PARAMETER`).
- `guest-dlls/wininet/src/lib.rs` (`INTERNET_CONNECTION_CONFIGURED`).
- `api/status.txt` (the six rows), `api/STATUS.md`.
- `tests/guest-progs/m10_witcher_imports.c`, its conformance case and the
  workflow's comment.
- The `Amended by` headers of D779, D780 and D781.
