# M10: The Witcher 3 (DX12 build) under minwine

The decisions D769 to D774 fill what the game's start-up imports. The
self-checking program `tests/guest-progs/m10_witcher_imports.c` checks
their contracts and prints what they infer as "observe" lines for
`.github/workflows/m10-witcher-windows.yml`.

## Native run 48516471360 (observed: windows-2025, 2026-12-10)

The workflow at 9b25bfe3, filed unedited in `run-48516471360/`.
`m10_witcher_imports` exited 0 on Windows. Its observe lines differ from
minwine's in these places (all to fix):

- **KnownDLLs (D769).** A bare-name load of `normaliz.dll` beside the
  program takes System32's on both. Windows' key
  `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs`
  lists its names (in the stdout); minwine has no such key.
- **hid (D770).** `HidD_GetAttributes` and `HidD_GetPreparsedData` on a
  file handle fail with error 87; minwine gives 1.
- **powrprof (D770).** `CallNtPowerInformation(ProcessorInformation)`
  succeeds, and a 4-byte buffer is `STATUS_BUFFER_TOO_SMALL`; minwine
  answers `STATUS_NOT_SUPPORTED`.
- **MMCSS (D770).** Windows' `...\Multimedia\SystemProfile\Tasks` key
  has eight tasks (Audio, Capture, DisplayPostProcessing, Distribution,
  Games, Playback, Pro Audio, Window Manager); minwine has no key.
- **cfgmgr32 (D770).** `CM_Locate_DevNodeW` of the root succeeds
  (minwine: `CR_NO_SUCH_DEVNODE`). `CM_MapCrToWin32Err` differs for
  0x10, 0x1c, 0x1d, 0x1f, 0x2f, 0x30 to 0x32, 0x37 and 0x38; the
  observed table is in the stdout.
- **psapi (D771).** `GetModuleBaseNameA` into 5 characters returns 5
  for `KERNEL32.DLL` (minwine: 4, and the name in lower case).
  `ReadProcessMemory` of address 0x10 is error 299 (minwine 998), and
  across a page's end it copies 0 bytes (minwine 16).
- **dbghelp (D774).** The options before `SymSetOptions` are 0x2
  (minwine 0x6).
- **Agrees:** the program is the first module; a short `cb` is error
  122; a stale ETW handle is error 6; `XInputGetState` of no pad is
  1167; avrt's errors; `StackWalk64`, `SymFromAddr`,
  `SymGetLineFromAddr64` and a second `SymCleanup`; the type_info hash.

D778 gives Windows' answers for all of the differences above except
`GetModuleBaseNameA`'s upper-case name. The loader records
`kernel32.dll` in lower case, and changing that is left to a decision
of its own.

## Native run 48535403403 (observed: windows-2025, 2026-12-10)

The workflow at 5501f83f (D775 to D778), filed unedited in
`run-48535403403/`. The program ended with 0xC0000005 right after
printing `GetKeyboardLayoutNameA(NULL):`: on Windows that call faults
on the NULL buffer. Every line before it was recorded, the lines after
it were not. To fix in the program (make that probe survive the fault)
and in minwine (the same fault, as Windows).

What the recorded lines settle:

- **KnownDLLs key data** is the lower-case file name, type 1 (REG_SZ),
  as D778 inferred.
- **MMCSS Games task values** (Affinity, Background Only, Clock Rate,
  GPU Priority, Priority, Scheduling Category, SFIO Priority) are in
  the stdout; minwine's task keys have no values yet.
- **powrprof, cfgmgr32, user32's device notifications, SHCreateDirectoryExW
  and the processor layout's record order** are observed as relations;
  compare each with D775 to D778 in the follow-up.

## Native run 48553838401 (observed: windows-2025, 2026-12-10)

The workflow at 8a0d4eda (D779 to D781), filed unedited in
`run-48553838401/`. The program ran to its end (exit 2, two failures);
GetKeyboardLayoutNameA(NULL)'s access violation is now caught as a check.

To fix:

- **I-sspi.** Windows' `InitSecurityInterfaceW`/`A` tables have
  `dwVersion` 1, not D779's inferred 5, and two of the functions the
  program lists are NULL. Windows has packages, Schannel among them
  (D779's stated limit).
- **I-locale.** A too-small buffer fails with error 266, not 122
  (ERROR_INSUFFICIENT_BUFFER); everything else in the check agrees.

Observed for the first time: `GetLogicalProcessorInformationEx` with a
NULL length and `RegisterDeviceNotificationW` with a NULL filter both
give error 87; `InternetGetConnectedState` gave 1 with flags 0x12 on
the runner; `CoInitializeSecurity` with no apartment gives
CO_E_NOTINITIALIZED; each relationship's processor records are
contiguous.

## Native run 48571346960 (observed: windows-2025, 2026-12-10)

The workflow at 2f2d4c3c (D782 to D785), filed unedited in
`run-48571346960/`. The program ran to its end (exit 1, one failure).

To fix:

- **I-wininet.** `InternetGetConnectedState` gave 1 with flags 0x12
  twice. 0x12 is `INTERNET_CONNECTION_LAN` (0x02) with
  `INTERNET_CONNECTION_RAS_INSTALLED` (0x10); `CONFIGURED` is 0x40.
  D784 read 0x10 as CONFIGURED, and the check requires 0x40.
- **I-sspi.** Both tables' NULL slots are 5, 23 and 27 to 31; minwine's
  are 5, 18, 19 and 23. Two of the 24 named W functions are NULL.
- **I-locale.** `GetSystemDefaultLocaleName` with 2 units fails with
  error 122, not D784's inferred 266.

Confirmed: at `DLL_THREAD_DETACH` the FLS callback has already run
(D783's order). Windows' minidump of the program has 13 streams.

## Native run 48574925835 (observed: windows-2025, 2026-12-10)

The workflow at 7a952696 (D786), filed unedited in `run-48574925835/`.
The program ran to its end with 35 checks and no failure (exit 0): D775
to D786 agree with Windows wherever the program checks them.

Observed for the first time: Windows' minidump of the program, with an
exception, lists 13 directory entries, of stream types 3 4 13 5 6 7 15
21 22 and four unused (0). minwine writes 7 3 4 5 15 6; the function
table (13), system memory information (21) and VM counters (22) streams
and the unused entries are D786's listed partial part.
