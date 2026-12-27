# D770. M10: hid, xinput9_1_0, powrprof, avrt and cfgmgr32 as guest DLLs

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D778, D852, D940, D942, D1440, D1442
- **Superseded by:** —

**Decision.** Five DLLs that The Witcher 3's DX12 build and its
middleware import statically, and that minwine did not have, are guest
DLLs (image bases `0x3FF8_2D00_0000` to `0x3FF8_3100_0000`,
`docs/abi.md`). Each exports what is imported, following Learn's contract
over what minwine has: no HID collections, no Plug and Play device tree
(D764's empty `setupapi`), no MMCSS and no host power data. Where Learn is
silent the answer is marked inferred and `m10_witcher_imports` prints
Windows' as an "observe" line (`.github/workflows/m10-witcher-windows.yml`).
Without them the loader refused `witcher3.exe`, `xaudio2_9redist.dll`,
`XeFX_Loader.dll`, `libxell.dll` and `igxess.dll`.

## The DLLs (observed: the import tables)

1. **hid** (`witcher3.exe`, 11 functions). `HidD_GetHidGuid` writes
   `GUID_DEVINTERFACE_HID` (Learn). A program finds HID collections
   through setupapi's interfaces, of which minwine has none, so no handle
   it opens is a collection: the `HidD_` queries fail with
   `ERROR_INVALID_FUNCTION` (inferred), `HidD_FreePreparsedData` has
   nothing to free (FALSE, inferred), and `HidP_GetCaps` and
   `HidP_GetValueCaps` answer `HIDP_STATUS_INVALID_PREPARSED_DATA` (Learn's
   status for data that is not a collection's).
2. **xinput9_1_0** (`witcher3.exe`: `XInputGetState`,
   `XInputGetCapabilities`). Windows' copy exports its own code at
   ordinals 2 to 5 (task29 run r1, `export-xinput9_1_0`: DllMain 1,
   `XInputGetCapabilities` 2, `XInputGetDSoundAudioDeviceGuids` 3,
   `XInputGetState` 4, `XInputSetState` 5). minwine's has those ordinals
   and names, DllMain left out (D11): three are entries that jump through
   the import of xinput1_4's function of the same name (D452), not
   forwarders, as Windows' are not. `XInputGetDSoundAudioDeviceGuids`
   answers `GUID_NULL` twice for a connected controller (Learn: no
   headset is attached) and xinput1_4's `ERROR_DEVICE_NOT_CONNECTED`
   otherwise; a user index beyond 3 or a NULL pointer is
   `ERROR_BAD_ARGUMENTS` (inferred). `m9_xinput`'s fixture compares the
   export directory with r1 under its DIRECTORY and DLLMAIN rules, which
   now cover xinput9_1_0 as they cover xinput1_4; its NOT-SHIPPED rule
   keeps only xinputuap.
3. **powrprof** (`witcher3.exe`: `CallNtPowerInformation`). The game asks
   `ProcessorInformation` (level 11) with the processor count times 24
   bytes, and skips its average clock rate when the status is not 0
   (observed: the call site in `witcher3.exe`). minwine reads no host
   clock rates or power state yet, so every level answers
   `STATUS_NOT_SUPPORTED`: a limit of minwine's (Windows answers
   `STATUS_SUCCESS`), recorded as a `stub`. Reading the host's
   `cpufreq` through a broker call is the next step; it must report this
   machine's rates, never a fixed or virtual machine's value.
4. **avrt** (`xaudio2_9redist.dll`: `AvSetMmThreadCharacteristicsA`,
   `AvSetMmThreadPriority`, `AvRevertMmThreadCharacteristics`; the W form
   too). At Windows' ordinals (task32 run r1, `export-avrt`: 4, 14, 15,
   16). An association is a handle from a table; the thread's scheduling
   does not change (no MMCSS). The task names are the default
   `SystemProfile\Tasks` subkeys (inferred: Audio, Capture,
   DisplayPostProcessing, Distribution, Games, Playback, Pro Audio, Window
   Manager; the program prints the key), compared without case; another
   name is `ERROR_INVALID_TASK_NAME` (Learn). A priority outside
   `AVRT_PRIORITY_VERYLOW..CRITICAL` is `ERROR_INVALID_PARAMETER` and an
   unknown handle `ERROR_INVALID_HANDLE` (inferred).
5. **cfgmgr32** (Intel's XeSS and XeLL: `CM_Locate_DevNodeW`,
   `CM_Get_Device_ID_List(_Size)W`, `CM_Get_DevNode_PropertyW`,
   `CM_MapCrToWin32Err`). The device ID list is empty (size 1, one NUL);
   `CM_Locate_DevNodeW` answers `CR_NO_SUCH_DEVNODE`, for the root too (a
   limit of minwine's: Windows always has `HTREE\ROOT\0`);
   `CM_Get_DevNode_PropertyW` answers `CR_INVALID_DEVNODE`. A NULL out
   pointer is `CR_INVALID_POINTER` and an unknown flag `CR_INVALID_FLAG`
   (Learn's codes; the order of the checks is inferred).
   `CM_MapCrToWin32Err` maps the common codes from an inferred table and
   any other to the caller's default; the program prints Windows' answer
   for every code from 0 to 0x3B.

## Under minwine (2026-12-10)

`m10_witcher_imports` statically imports all five, so its loading is the
first check. Every check passes; the observed answers are
`ERROR_INVALID_FUNCTION` for a file handle's `HidD_` calls, 1167 from
`XInputGetState` (no controller), `STATUS_NOT_SUPPORTED` from
`CallNtPowerInformation`, 87 and 1550 from the avrt errors, 13 from
`CM_Locate_DevNodeW` and 5 from `CM_Get_DevNode_PropertyW`.

## Rules out

- Absent DLLs (D735) for these five: `witcher3.exe` calls hid's,
  xinput's and powrprof's at start-up, and an absent DLL's thunk ends
  the process.
- A fixed clock rate in `CallNtPowerInformation`: it would be an invented
  value (and on a test runner a virtual machine's).
