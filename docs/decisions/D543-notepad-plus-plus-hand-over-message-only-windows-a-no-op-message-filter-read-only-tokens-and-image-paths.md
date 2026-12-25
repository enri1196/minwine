# D543. Notepad++'s hand-over: message-only windows, a no-op message filter, read-only tokens and image paths

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M10
- **Amended by:** D544, D738, D794, D798, D1138, D1220
- **Superseded by:** —

**Decision.** The user accepted the launcher plan's Draft E on 2026-11-28.
minwine gets the four things Notepad++ 8.9.9's second-instance hand-over
uses, each in its smallest form:

1. **Message-only windows.** `CreateWindowEx` with a parent of
   `HWND_MESSAGE` makes a message-only window.
   - Its HWND is in the region's window table (D538) like any other, so
     another process can send and post to it.
   - It is never shown: `WS_VISIBLE` and `ShowWindow` have no effect, and
     it never paints or gets input.
   - `FindWindow`, `FindWindowEx` with a parent of 0 or `HWND_DESKTOP`, and
     `EnumWindows` skip it, in its own process and in others.
   - `GetParent` gives 0, and `GetAncestor(GA_PARENT)` gives 0 too (Windows
     gives its hidden message root; recorded as a difference).
   - `FindWindowEx(HWND_MESSAGE, …)` finds none (Windows finds the
     message-only windows; recorded as a difference).
2. **`ChangeWindowMessageFilterEx` and `ChangeWindowMessageFilter`.**
   - Both return TRUE and change nothing. Every process of a prefix runs at
     the same integrity level, so no message is ever filtered between them.
   - `ChangeWindowMessageFilterEx` sets `ExtStatus` to `MSGFLTINFO_NONE`
     when a `CHANGEFILTERSTRUCT` of the right size is given.
   - A handle that is not a window fails with `ERROR_INVALID_WINDOW_HANDLE`.
3. **Read-only process tokens.**
   - **Opening.** `OpenProcessToken` opens the token of the process itself
     or of any process `NtOpenProcess` can open (D278, D534). The process
     handle needs `PROCESS_QUERY_LIMITED_INFORMATION`. Only query rights
     are granted (`TOKEN_QUERY`, `TOKEN_QUERY_SOURCE`, `READ_CONTROL`); any
     other right fails with `ERROR_ACCESS_DENIED`. The NT calls are new rows
     in the syscall table: `NtOpenProcessToken`, `NtOpenProcessTokenEx`,
     `NtQueryInformationToken`.
   - **Querying.** `GetTokenInformation` answers `TokenIntegrityLevel`
     only. It gives a `TOKEN_MANDATORY_LABEL` with the medium label
     (S-1-16-8192) and the attributes `SE_GROUP_INTEGRITY` |
     `SE_GROUP_INTEGRITY_ENABLED`. Its size is 28 bytes; a smaller buffer
     fails with `ERROR_INSUFFICIENT_BUFFER` and gives the size. Other
     classes fail with `ERROR_CALL_NOT_IMPLEMENTED`.
   - **SIDs.** `GetSidSubAuthority` and `GetSidSubAuthorityCount` read a
     SID in memory, as Windows does.
4. **`QueryFullProcessImageNameW`** for the process itself and for every
   process `NtOpenProcess` can open.
   - **The route.** kernelbase calls `NtQueryInformationProcess` with
     `ProcessImageFileNameWin32` (43), which gives the path as a
     `UNICODE_STRING`. The process handle needs
     `PROCESS_QUERY_LIMITED_INFORMATION`.
   - **The path.** It is the main image's path as the guest sees it, the
     same as `GetModuleFileNameW(0)` gives in that process. A buffer too
     small fails with `ERROR_INSUFFICIENT_BUFFER`.
   - **Flags.** Only 0 is part of this entry. `PROCESS_NAME_NATIVE` fails
     with `ERROR_INVALID_PARAMETER` (recorded as a difference).
   - **Other processes.** Each member writes its image path into the
     region's member table as it joins. The region layout becomes version 4
     (magic `MWFAMLY4`) with an image-path array of 1,024 UTF-16 units per
     member, about 2 MiB more of the region file. A longer path is not
     stored, and the query on that member from another process fails with
     `ERROR_FILENAME_EXCED_RANGE` (Windows gives it whole; recorded as a
     difference).

**Context.** `m9_second_instance` reproduces Notepad++'s hand-over (launcher
plan §6.3):
- the second copy makes a message-only window and allows `WM_COPYDATA` to
  it;
- it sends three `WM_COPYDATA` with that window as wParam;
- the first copy checks the sender (its process opened by id, its integrity
  level at least medium, and its image path equal to the first's own);
- the first copy then confirms each payload with a `SendMessageTimeoutW`
  back to the sender window.

Under minwine, the nine checks from the message-only window on fail and are
listed as xfail.

**Rules that apply.**
- No token, class or flag beyond the ones listed is added by this entry.
- `AdjustTokenPrivileges`, `OpenThreadToken` and the other token classes
  wait for a target that imports them.
- The xfail ids of `m9_second_instance` are removed as their checks pass.

**Consequences.** The region's layout version changes from 3 to 4. A prefix
region of version 3 that is still live is refused as D537 refuses any other
layout. Once nothing uses it, it is recreated.

It amends **D538** (the region's layout, and message-only windows in the
window table).

Evidence: `docs/launcher-plan.md` §6.3 and §8,
`tests/guest-progs/m9_second_instance.c`.
