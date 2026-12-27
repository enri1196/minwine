# D778. M10: what Witcher 3's native run 48516471360 observed (amends D769, D770, D771, D774)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D781, D942, D1072, D1417, D1442
- **Superseded by:** —

**Decision.** Native run 48516471360 of
`.github/workflows/m10-witcher-windows.yml` ran at 9b25bfe3 on
windows-2025 (Windows 10.0.26100). Its files are in
`docs/m10-evidence/witcher3/run-48516471360/`. `m10_witcher_imports`
exited 0, but some of its observe lines differ from minwine's answers.
minwine now gives Windows' answers for all of them except the module
base name's case, and the program checks them where the behaviour is now
known.

## KnownDLLs key (D769)

Windows lists its KnownDLLs as the values of
`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs`.
minwine had no such key. Registry seed level 13 now creates it, below
`ControlSet001`.

**Which names.** The key holds exactly the 27 names that
`docs/known-dlls.txt` flags `knowndll`, the rule the loader applies.
They are spelled and ordered as the run lists them, `*kernel32`
included. A registry test keeps the key and the file equal.

**Names left out.** The run also lists 11 WOW64 and x86-on-ARM64
emulation entries: `_wow64cpu`, `_wowarmhw`, `_xtajit`, `_xtajitf`,
`_xtajitse`, `wow64`, `wow64base`, `wow64con`, `wow64win`, `xtajit64`
and `xtajit64se`. minwine has neither emulation layer and none of their
DLLs, so they are left out.

**Names minwine does not ship.** The key does list KnownDLLs that minwine
does not ship as files, such as `clbcatq`, `coml2` and `difxapi`. The
loader's rule applies to them too: a load by bare name never takes the
application's copy.

**Value data.** Each value's data is the DLL's file name in lower case.
This is inferred: the run printed only the names.
`m10_witcher_imports` now prints each value's name, type and data, and
checks that the key lists the loader's names.

## hid (D770)

On Windows, `HidD_GetAttributes` and `HidD_GetPreparsedData` on a file's
handle fail with `ERROR_INVALID_PARAMETER`, not `ERROR_INVALID_FUNCTION`.
In minwine no handle is a HID collection, so both always fail that way.
Checked.

## powrprof (D770)

On Windows, `CallNtPowerInformation(ProcessorInformation)` succeeds.
With a 4-byte buffer it returns `STATUS_BUFFER_TOO_SMALL`. minwine
answered `STATUS_NOT_SUPPORTED`; it now answers this level and fails a
buffer that cannot hold every processor's record (both checked). Every
other level is still `STATUS_NOT_SUPPORTED`.

**The records.** There is one `PROCESSOR_POWER_INFORMATION` per
processor. `Number` is the processor's index, in D777's order, from the
same host CPUs:
- **MaxMhz:** the nominal (base) clock rate, taken from the first source
  that exists:
  - ACPI CPPC `nominal_freq`, or intel_pstate's `base_frequency`;
  - `cpuinfo_max_freq` (which includes boost);
  - `/proc/cpuinfo`'s `cpu MHz`, when there is no `cpufreq`;
  - otherwise 0, which is also what the count-only layout reports.
- **MhzLimit:** `MaxMhz`, lowered to `scaling_max_freq` when that is
  lower.
- **CurrentMhz:** `scaling_cur_freq`, read at each call and capped at
  the limit.
- **MaxIdleState:** the host's `cpuidle` states, less Linux's `POLL`.
- **CurrentIdleState:** 0.

The static values are read with D777's sysfs reading, once per process.
The mapping is inferred. `m10_witcher_imports` prints relations between
Windows' values, never the values themselves:
- `Number` is the index (this one is checked);
- `CurrentMhz` is at most `MhzLimit`;
- `MhzLimit` equals `MaxMhz`;
- `CurrentMhz` equals `MaxMhz`;
- the idle states are ordered;
- one `MaxMhz` for all processors;
- `MaxMhz` is not 0.

**No ntdll export.** Windows' powrprof calls ntdll's
`NtPowerInformation`. ntdll's power calls are wontfix (the `*Power*`
rule; D436 kept them there on the user's call). minwine's powrprof
therefore makes a private syscall, `MinwinePowerInformation` (161,
docs/abi.md), and ntdll still exports no `NtPowerInformation`.

## MMCSS (D770)

Windows' `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks`
has eight task subkeys:
- Audio, Capture, DisplayPostProcessing, Distribution;
- Games, Playback, Pro Audio, Window Manager.

These are the same names avrt's list holds, which is now observed rather
than inferred. Seed level 13 creates the eight keys, without values:
avrt reads none, and minwine has no scheduler to apply them.
`m10_witcher_imports` checks the eight keys and prints the Games task's
values for a later run.

## cfgmgr32 (D770)

**Root node.** `CM_Locate_DevNodeW` of the root succeeds on Windows.
minwine's device tree is now the root node alone: a NULL, empty or
`HTREE\ROOT\0` ID gives `CR_SUCCESS`, and any other ID gives
`CR_NO_SUCH_DEVNODE`.
- The root's `DEVINST` is 1 (inferred; observed next run).
- `CM_Get_DevNode_PropertyW`:
  - devinst 0 gives `CR_INVALID_DEVNODE` (observed);
  - the root's properties give `CR_NO_SUCH_VALUE` (inferred). This is a
    limit of minwine's: it stores no device properties.

**Error table.** `CM_MapCrToWin32Err` now uses Windows' table, observed
for every code from 0x00 to 0x3B and checked in full:

| CONFIGRET | Win32 error |
|---|---|
| 0x00 | 0 |
| 0x02 | 8 |
| 0x03 | 1784 |
| 0x04 | 1004 |
| 0x05, 0x1e, 0x2f, 0x35, 0x38 | 13 |
| 0x0d, 0x25, 0x37 | 1168 |
| 0x10 | 183 |
| 0x1a | 122 |
| 0x1c | 6 |
| 0x1d | 1015 |
| 0x2e | 2 |
| 0x30 to 0x32 | 1062 |
| 0x33 | 5 |
| 0x34 | 120 |
| any other code | the caller's default |

## psapi and ReadProcessMemory (D771)

**`GetModuleBaseNameA`.** Into 5 characters, `KERNEL32.DLL` gives 5 and
`KERN` plus a NUL. A name that does not fit now returns `nSize`
(checked).

**The base name's case, not changed.** Windows' base name for kernel32
is `KERNEL32.DLL`; minwine's loader records `kernel32.dll`. The
loader's `BaseDllName` is what every module-name answer reads, so
changing its case is loader-wide. That is left to its own decision. The
check compares without case.

**`ReadProcessMemory`.** Two observed cases:
- address 0x10: error 299 (`ERROR_PARTIAL_COPY`), with 0 bytes read;
- a read across a committed page's end into a reserved one: also 299,
  and 0 bytes.

minwine had answered `ERROR_NOACCESS`, and copied 16 bytes in the
second case. Now a range with any unreadable page copies nothing and
gives `ERROR_PARTIAL_COPY` (checked).

## dbghelp (D774)

On Windows the options before `SymSetOptions` are `SYMOPT_UNDNAME`
(0x2). minwine had `SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS`. The
default is now 0x2 (checked).

## Rules out

- Listing the emulation layers' KnownDLLs.
- Exporting ntdll's `NtPowerInformation` without the user reopening
  D436's wontfix.
- Changing the loader's base-name case in this batch.
