# D786. M10: what Witcher 3's native run 48571346960 observed (amends D779, D782, D784)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D1254
- **Superseded by:** —

**Decision.** Native run 48571346960 of
`.github/workflows/m10-witcher-windows.yml` ran at 2f2d4c3c on
windows-2025. Its files are in
`docs/m10-evidence/witcher3/run-48571346960/`. `m10_witcher_imports` had
one failure, I-wininet, which was the check's own mistake. The run also
settled three of D784's open points and confirmed D783's order: at
`DLL_THREAD_DETACH` the thread's FLS callback had already run.

## InternetGetConnectedState's flags (amends D784)

D784 named 0x10 `INTERNET_CONNECTION_CONFIGURED`. That was wrong:
Learn's `INTERNET_CONNECTION_CONFIGURED` is 0x40, and 0x10 is
`INTERNET_RAS_INSTALLED`. The runner's 0x12 is `INTERNET_CONNECTION_LAN`
with `INTERNET_RAS_INSTALLED`, in both runs. RAS is part of every
Windows, so minwine now sets `INTERNET_RAS_INSTALLED` in every answer, and
`INTERNET_CONNECTION_LAN` when connected. That the flag is also there when
offline is inferred: the runner was online both times. The check wants
`INTERNET_RAS_INSTALLED`. It no longer wants `CONFIGURED`, which
minwine's answer had and Windows' did not, and that was the failure.

## secur32's NULL slots (amends D779, D784)

On Windows both tables' NULL slots, counted after `dwVersion`, are 5, 23,
27, 28, 29, 30 and 31. In Learn's layout those are:

- 5 `Reserved2` and 23 `Reserved8`;
- 27 `SetContextAttributes` (version 2), 28 `SetCredentialsAttributes`
  (version 3), 29 `ChangeAccountPassword` (version 4), 30
  `QueryContextAttributesEx` and 31 `QueryCredentialsAttributesEx`
  (version 5).

So Windows' table is a true version-1 table. It ends at
`DecryptMessage`, and the slots of later versions are NULL (or past its
end: whether Windows' storage stops there is not observed). A caller that
reads `dwVersion` 1 takes none of them. The two of the 24 named functions
that D784 counted as NULL are `SetContextAttributesW` and
`SetCredentialsAttributesW`.

minwine had 5, 18, 19 and 23. Windows fills 18 and 19, `Reserved3` and
`Reserved4`, which old headers called `SealMessage` and `UnsealMessage`.
minwine now fills them with the handle-checking function that
`EncryptMessage` and `DecryptMessage` use, which fails with
`SEC_E_INVALID_HANDLE`. What Windows' functions do is inferred. Slots 27
to 31 are now NULL, so `ChangeAccountPassword`'s function is gone. The
check now wants Windows' NULL slots in both tables.

## GetSystemDefaultLocaleName's small buffer (amends D784)

`GetSystemDefaultLocaleName` with 2 units fails with 122
(`ERROR_INSUFFICIENT_BUFFER`), not D784's inferred 266. minwine now
answers 122. `GetUserDefaultLocaleName`'s 266 stays, as observed twice.
Both are checks.

## The minidump's streams (amends D782)

Windows' dump of the program had 13 streams; minwine's had 5. Which 13
the run did not record, so the observe line now prints each stream's
type.

minwine adds the one that is cheap and documented: `MiscInfoStream`.
It is Learn's first `MINIDUMP_MISC_INFO`: `MINIDUMP_MISC1_PROCESS_ID` and
`MINIDUMP_MISC1_PROCESS_TIMES`, with the process id, its creation time
and its user and kernel times in seconds. minwine now writes 6 streams
with an exception, 5 without.

What else Windows writes is inferred: its other threads, handle data, the
unloaded modules, the later `MINIDUMP_MISC_INFO` forms, memory and
thread information, and unused directory entries. minwine has no
unloaded-module list to give. Those stay partial. The check wants the
misc stream with the process's id.

## A launch

The SSPI table and the wininet flags are read by the game (REDGalaxy's
libcurl, and its connection check). Launch 30 (headless, silent,
offline, game folder read-only, 90 s) ran its full time to the main
menu, which now lists CONTINUE for launch 29's save
(`target/witcher-work/frames/r30-t045`, `r30-t080`). No function was
missing and no crash report was written.

## Files

- `guest-dlls/wininet/src/lib.rs` (`INTERNET_RAS_INSTALLED`).
- `guest-dlls/secur32/src/lib.rs` (slots 18 and 19 filled, 27 to 31
  NULL, `change_account_password` removed).
- `guest-dlls/kernelbase/src/nls.rs` (`GetSystemDefaultLocaleName`'s
  error).
- `guest-dlls/dbghelp/src/minidump.rs` (`MiscInfoStream`),
  `src/imports.rs` (`NtQueryInformationProcess`).
- `api/status.txt` (four rows), `api/STATUS.md`.
- `tests/guest-progs/m10_witcher_imports.c`, its conformance case and the
  workflow's comment.
- The `Amended by` headers of D779, D782 and D784.
