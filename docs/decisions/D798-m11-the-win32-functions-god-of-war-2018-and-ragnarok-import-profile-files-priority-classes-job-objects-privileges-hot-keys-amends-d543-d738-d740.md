# D798. M11: the Win32 functions God of War (2018) and Ragnarok import: profile files, priority classes, job objects, privileges, hot keys (amends D543, D738, D740)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D803, D828, D909, D1113, D1300, D1421, D1443, D1445
- **Superseded by:** —

**Decision.** God of War (2018) and God of War Ragnarok statically import
kernel32, advapi32, user32 and comdlg32 functions that minwine did not
export. A missing import ends the process before its first call. minwine
now exports all of them, written from Microsoft Learn's descriptions.
Wine was not consulted. No native run backs this decision. Each point
says which parts Learn documents and which are inferred; the inferred
values are listed under "Native evidence wanted".

Six new broker calls carry the token and job parts. They use Windows'
`Nt` names and the next free numbers:

| Number | Call | Class | Arguments |
|---|---|---|---|
| 165 | `NtAdjustPrivilegesToken` | Broker | 6 |
| 166 | `NtCreateJobObject` | Broker | 3 |
| 167 | `NtOpenJobObject` | Broker | 3 |
| 168 | `NtAssignProcessToJobObject` | Broker | 2 |
| 169 | `NtSetInformationJobObject` | Broker | 4 |
| 170 | `NtQueryInformationJobObject` | Broker | 5 |

ntdll exports each with its `Zw` alias (`docs/abi.md`).

## 1. Private profile files (amends D740)

D740 item 2 gave kernel32 `GetPrivateProfileSectionNamesW` and
`GetPrivateProfileIntW` over `rtl::profile`. The rest of the family joins
them, kernel32's own as on Windows (`api-ms-win-core-privateprofile` is
hosted by kernel32):

- `GetPrivateProfileStringA/W`, `GetPrivateProfileIntA`,
  `GetPrivateProfileSectionA/W`, `GetPrivateProfileSectionNamesA`;
- `WritePrivateProfileStringA/W`, `WritePrivateProfileSectionA/W`.

The file is read whole at each call. The parsing and the edits are
`rtl::profile`'s (`write_key`, `write_section`, `copy_string`,
`key_names`, `section_lines`), where the host tests them.

What Learn documents:

- **`GetPrivateProfileString`:**
  - one pair of outer quotes around a value is discarded;
  - a NULL section lists the section names, a NULL key the section's
    keys, both as double-NUL lists;
  - the default loses its trailing blanks;
  - a value cut to the buffer answers `nSize - 1`, a cut list
    `nSize - 2`.
- **`GetPrivateProfileSection`** leaves comment lines out.
- **The write functions:**
  - the file is created when missing;
  - a NULL key deletes the section, a NULL value the key;
  - every argument NULL is the flush form, which answers 0;
  - a Unicode file gets Unicode text, any other file ANSI text.

What is inferred:

- **The last error.** `ERROR_FILE_NOT_FOUND` when the default is used.
  Learn says so for a file not found; that it also applies to a missing
  key is inferred.
- **The text a write produces:**
  - a changed key keeps its line and its line break;
  - a new key goes after the section's last non-blank line;
  - a new section goes at the end of the file;
  - new lines end with CRLF;
  - a UTF-8 file with its mark stays UTF-8.
- **The rest:**
  - a NULL list in `WritePrivateProfileSection` deletes the section;
  - a NULL section alone is the flush form, with the last error untouched;
  - another writer is refused with `ERROR_SHARING_VIOLATION`: the file is
    opened shared for reading only during an edit.

Not modelled: the registry's `IniFileMapping` (`limit
profile-ini-mapping`, as D740).

## 2. Priority classes

`SetPriorityClass` and `GetPriorityClass` are kernelbase's, and kernel32
forwards to them (`api-ms-win-core-processthreads`).

- **What is accepted:** Learn's six classes, and
  `PROCESS_MODE_BACKGROUND_BEGIN`/`END` on the current process. A second
  begin is `ERROR_PROCESS_MODE_ALREADY_BACKGROUND`, an end outside the
  mode `ERROR_PROCESS_MODE_NOT_BACKGROUND` (Learn).
- **What is kept:** the class is recorded for the process and read back.
  `GetPriorityClass` does not report the background mode (inferred).
  Nothing changes in the host's scheduling (`limit
  priority-class-not-applied`).
- **Inferred:**
  - `REALTIME_PRIORITY_CLASS` is recorded as `HIGH_PRIORITY_CLASS`: the
    standard user's token has no `SeIncreaseBasePriorityPrivilege`
    (item 5);
  - another value is `ERROR_INVALID_PARAMETER`.
- **Another process:**
  - its class reads as `NORMAL_PRIORITY_CLASS` (inferred: minwine does not
    keep a child's creation class);
  - setting it is `ERROR_NOT_SUPPORTED` (`limit priority-class-other`).

## 3. DebugBreak

`DebugBreak` is kernelbase's, and kernel32 forwards to it
(`api-ms-win-core-debug`). It is an `int3`. minwine already raises
`int3` as `STATUS_BREAKPOINT`, with the exception address and the
context's `Rip` at the `int3`, as Windows does. With no handler the
process ends through the unhandled-exception path (D79).

## 4. The NUMA node mask and the ANSI image name

- **`GetNumaNodeProcessorMask`** is kernel32's own
  (`api-ms-win-core-kernel32-legacy`).
  - It answers the mask of node `Node`'s record from
    `GetLogicalProcessorInformationEx`, in group 0, so it agrees with
    `GetNumaHighestNodeNumber` (D790).
  - Learn: a node in another group than the calling thread's, or with no
    processors, has mask 0.
  - Inferred: a node above the highest, or a NULL mask, is
    `ERROR_INVALID_PARAMETER`.
- **`QueryFullProcessImageNameA`** is kernelbase's, and kernel32 forwards
  to it (`api-ms-win-core-psapi-ansi`). It answers the W form's path in
  the ANSI code page (D314), with the W form's size rules counted in
  bytes.

## 5. Privileges and impersonation (amends D543)

D543 made tokens read-only. Now the process's own token can also be
opened with `TOKEN_ADJUST_PRIVILEGES`, and `NtAdjustPrivilegesToken`
changes its privileges. The NT layer keeps them for the process
(`tokens::Privileges`).

- **Rights.** Another process's token stays query-only: asking it for
  `TOKEN_ADJUST_PRIVILEGES` is `ACCESS_DENIED` (`limit token-adjust-own`).
  `TOKEN_ADJUST_GROUPS` and `TOKEN_ADJUST_DEFAULT` stay refused.
- **The privileges a process starts with** (inferred from Windows'
  standard user rights; no native run has listed them):

  | Privilege | LUID | Attributes |
  |---|---|---|
  | `SeShutdownPrivilege` | 19 | 0 |
  | `SeChangeNotifyPrivilege` | 23 | enabled, enabled by default |
  | `SeUndockPrivilege` | 25 | 0 |
  | `SeIncreaseWorkingSetPrivilege` | 33 | 0 |
  | `SeTimeZonePrivilege` | 34 | 0 |

- **`NtAdjustPrivilegesToken`**, by Learn's rules for
  `AdjustTokenPrivileges`:
  - `DisableAllPrivileges` disables every enabled privilege;
  - otherwise `SE_PRIVILEGE_ENABLED` enables a privilege, no flag
    disables it, and `SE_PRIVILEGE_REMOVED` removes it for good;
  - `PreviousState` lists the privileges whose attributes changed, with
    their old attributes;
  - a privilege the token does not hold gives `STATUS_NOT_ALL_ASSIGNED`,
    a success;
  - `TOKEN_QUERY` is needed for a previous state.

  Inferred: a previous-state buffer too small is
  `STATUS_BUFFER_TOO_SMALL` with nothing changed, and `ReturnLength` gets
  the size in every answer.
- **`AdjustTokenPrivileges`** (kernelbase; advapi32 forwards):
  `STATUS_NOT_ALL_ASSIGNED` is TRUE with `ERROR_NOT_ALL_ASSIGNED`, a full
  success TRUE with `ERROR_SUCCESS` (Learn).
- **`ImpersonateSelf` and `RevertToSelf`** (kernelbase; advapi32
  forwards). minwine has no thread tokens: every thread acts with the
  process's token, which is the identity an impersonation of the process
  itself carries. So both answer TRUE and change nothing.
  - Inferred: a level above `SecurityDelegation` is
    `ERROR_BAD_IMPERSONATION_LEVEL`.
  - Not modelled (`limit impersonation-none`): the narrower access of
    the anonymous and identification levels, and privileges adjusted for
    one thread.
- **`LookupPrivilegeValueA/W`** are advapi32's own
  (`api-ms-win-security-lsalookup` is hosted by advapi32). They answer
  the SDK's `SE_*_PRIVILEGE` LUIDs 2 to 36 for the `SE_*_NAME` strings
  (`rtl::privilege`), with high part 0. That the local lookup answers
  exactly these is inferred from the SDK's constants. Also inferred:
  - case is ignored;
  - an unknown name is `ERROR_NO_SUCH_PRIVILEGE`;
  - `SeUnsolicitedInputPrivilege` is not a name;
  - a system name other than NULL, empty or this computer is
    `RPC_S_SERVER_UNAVAILABLE`.

  The A form takes the names byte for byte (privilege names are ASCII;
  `limit lookup-privilege-ansi`).

## 6. Job objects (amends D738)

D738 item 7's `QueryInformationJobObject` failed for every handle,
because minwine had no job objects. Jobs now exist, scoped to what the
games use one for: tying helper processes to their creator so that they
end with it.

- **The functions.** kernel32's own, as on Windows
  (`api-ms-win-core-job-l2`): `CreateJobObjectA/W`, `OpenJobObjectA/W`,
  `AssignProcessToJobObject`, `SetInformationJobObject` and
  `QueryInformationJobObject`, over ntdll's job calls. A job's name is
  mapped as kernelbase maps the other named objects' (D75, D536).
- **`CreateJobObject`** (Learn):
  - the handle has `JOB_OBJECT_ALL_ACCESS`;
  - an existing job of that name is opened, with
    `ERROR_ALREADY_EXISTS`;
  - another kind of object's name is `ERROR_INVALID_HANDLE`.
- **Names** are the process's own, like completion ports' (D267). A job
  is not visible to other processes by name and is not inherited
  (`limit job-names`).
- **Members** (`crates/nt-layer/src/jobs.rs`):
  - members are the process's children and the process itself;
  - a family member or host process is `STATUS_NOT_SUPPORTED` (`limit
    job-members`);
  - assigning needs `JOB_OBJECT_ASSIGN_PROCESS` on the job, and
    `PROCESS_SET_QUOTA` and `PROCESS_TERMINATE` on the process (Learn);
  - a process already in the job stays in it, and one that has ended is
    `STATUS_PROCESS_IS_TERMINATING` (both inferred);
  - a child created later joins its creator's job unless the job allows
    silent breakaway (Learn); `CREATE_BREAKAWAY_FROM_JOB` is not read
    (`limit job-breakaway`);
  - a process may be in several jobs (Windows 8's nesting), without the
    hierarchy's checks (`limit job-nesting`).
- **Limits:**
  - `JobObjectBasicLimitInformation` (64 bytes) and
    `JobObjectExtendedLimitInformation` (144 bytes) are stored and read
    back;
  - flags of the extended structure in the basic class are
    `STATUS_INVALID_PARAMETER` (Learn says they need the extended
    structure; the status is inferred);
  - a scheduling class above 9 is refused (Learn's range);
  - a length other than the structure's is `STATUS_INFO_LENGTH_MISMATCH`
    (inferred);
  - the extended structure's `IoInfo` and peak usages are not taken, and
    read as 0;
  - other classes Windows names are `STATUS_NOT_IMPLEMENTED` (`limit
    job-classes`), unnamed ones `STATUS_INVALID_INFO_CLASS`.
- **Kill on close.** Of the limits only
  `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` acts (`limit job-limits`). When
  the job's last handle closes, or the process holding it ends, its
  member children are terminated (Learn). The exit code given is 0
  (inferred). The process itself is not ended by its own job's close.
- **`QueryInformationJobObject(NULL, ...)`** reads the job the process is
  in. With no job it stays `ERROR_INVALID_HANDLE`, D738's inferred answer.
- **Not waitable.** A job cannot be waited on (`limit job-wait`): Windows
  signals one when a time limit ends, which minwine does not enforce.

## 7. user32

- **`GetCursorInfo`:**
  - `flags` is `CURSOR_SHOWING` while ShowCursor's count is 0 or more
    (Learn; a new cursor selector reads the count);
  - `hCursor` is GetCursor's cursor and `ptScreenPos` GetCursorPos's
    point;
  - inferred: a `cbSize` other than 24 is `ERROR_INVALID_PARAMETER`, and
    `flags` follows the count only (not a NULL cursor, nor
    `CURSOR_SUPPRESSED`, which needs touch or pen input).
- **`GetLastInputInfo`** answers the message time (the tick count) of the
  last key or pointer event the process's surfaces received. The
  runtime notes it as events arrive, before the hooks see them.
  - Learn speaks of the session's last input. minwine sees only its own
    surfaces' (`limit last-input-own-surfaces`).
  - Inferred:
    - before any event, the answer is the time of the first query;
    - gamepad input does not count;
    - a `cbSize` other than 8 is `ERROR_INVALID_PARAMETER`.
- **`LogicalToPhysicalPointForPerMonitorDPI` and
  `PhysicalToLogicalPointForPerMonitorDPI`** convert between the
  window's DPI view and physical coordinates (Learn: the window's
  transform). A bad window is `ERROR_INVALID_WINDOW_HANDLE`. Inferred:
  - the desktop window's points do not change;
  - a point outside the window converts all the same.
- **`RegisterHotKey` and `UnregisterHotKey`** record hot keys per thread
  (`nt_layer::hotkeys`). What Learn documents:
  - a keystroke already registered is `ERROR_HOTKEY_ALREADY_REGISTERED`;
  - another thread's window is `ERROR_WINDOW_OF_OTHER_THREAD`;
  - a registration with the same window and id is kept alongside.

  Inferred:
  - a modifier outside the five `MOD_*` flags is `ERROR_INVALID_FLAGS`;
  - unregistering removes the newest match, and none is
    `ERROR_HOTKEY_NOT_REGISTERED`;
  - a destroyed window's and an ended thread's hot keys go.

  The hot keys never fire (`limit hotkey-delivery`): minwine takes no
  keystroke from the desktop and posts no `WM_HOTKEY`. The registrations
  are the process's only, so another process's hot keys do not collide
  (`limit hotkey-system-wide`). A system-wide key grab would be a change
  to the user's desktop, which is the user's call (see "For the user").

## 8. GetFileTitle

`GetFileTitleA/W` (comdlg32) answer the name after the last `\`, `/` or
`:` (`commdlg::name::file_title`).

- **Learn:** 0 when the title is copied; when the buffer is too small
  (also NULL with 0), the size needed in characters, NUL included.
- **Inferred:**
  - the extension is kept: Learn keeps it as the user's display
    preference says, and minwine models a preference that shows
    extensions;
  - an illegal name (empty, ending in a separator, or holding a wildcard
    or a character no name can hold) is -1, where Learn leaves the result
    unspecified.

## For the user

Two choices are the user's, and this decision does not make them:

1. **Hot keys.** Should a registered hot key ever fire? That would need a
   global keyboard grab on the user's desktop (where the compositor
   allows one) or delivery limited to while a minwine window has the
   focus. Today they never fire.
2. **The token's privileges.** The standard user's five privileges above
   are inferred. A native run listing `TokenPrivileges` would confirm
   them, or the user may choose another set (for example an elevated
   token's).

## Native evidence wanted

None of these values has been observed. Each would be a line for a later
native probe:

- the standard user's privilege list and attributes, and the LUIDs
  `LookupPrivilegeValue` answers;
- the exit code of a process ended by a kill-on-close job;
- `GetPrivateProfileString`'s last error for a missing key;
- `GetCursorInfo`'s `flags` with a NULL cursor, and the `cbSize` check;
- `GetLastInputInfo` before any input;
- the per-monitor DPI conversion of a point outside its window;
- `GetFileTitle` with an illegal name, and with "hide extensions" on;
- `SetPriorityClass(REALTIME_PRIORITY_CLASS)` for a standard user.

## Tests

- **`tests/conformance/m11_win32_gaps`** (self-checking, no display)
  checks, in order:
  - the profile family's writes and reads: quotes, the default,
    truncation, names, sections and deletes;
  - priority classes and the background mode's errors;
  - DebugBreak raising at an `int3`;
  - the NUMA mask against the highest node and the system mask;
  - `QueryFullProcessImageNameA` and its small-buffer error;
  - named jobs, the limit classes and their errors, and a kill-on-close
    job ending a suspended-then-resumed child when its last handle
    closes;
  - `LookupPrivilegeValueA/W`, `AdjustTokenPrivileges` with
    `ERROR_NOT_ALL_ASSIGNED`, a query-only token refused,
    `ImpersonateSelf`;
  - `GetCursorInfo`, `GetLastInputInfo`, the DPI conversions and hot
    keys;
  - `GetFileTitleA/W`.
- **Host unit tests:**
  - `rtl::profile` (`keys_and_section_lines`, `writing_keys`,
    `writing_sections`) and `rtl::privilege`;
  - `nt_layer::tokens` (rights; enable, disable, remove);
  - `nt_layer::jobs` (limit checks);
  - `nt_layer::hotkeys`;
  - `commdlg::tests::file_titles`;
  - `nt_types::syscall` (the numbers 165 to 170).
