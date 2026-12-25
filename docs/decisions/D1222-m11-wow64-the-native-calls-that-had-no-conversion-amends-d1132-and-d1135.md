# D1222. M11 WoW64: the native calls that had no conversion (amends D1132 and D1135)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1256
- **Superseded by:** —

**Decision.** Every native call the 64-bit side serves is converted for 32-bit code, except the thread contexts of `NtGetContextThread` and `NtSetContextThread` (D1131) and the instrumentation callback of `NtSetInformationProcess`. A class that no caller is served is answered by the handler, with the status 64-bit code gets, and not by the thunk.

## How the list was made

A program asked each class of each query and set call in both widths, and the statuses were compared. Refused only for 32-bit callers were:

- the calls `NtCreateUserProcess`, `NtSetTimerEx`, `NtQueryDirectoryObject` and `NtQueryOpenSubKeysEx`;
- `NtQueryVirtualMemory`'s `MemoryRegionInformation` (3) and `NtQuerySection`'s `SectionOriginalBaseInformation` (3);
- classes past the last of those two calls, which gave `STATUS_NOT_IMPLEMENTED` instead of `STATUS_INVALID_INFO_CLASS`, and `NtNotifyChangeMultipleKeys` with more than one subordinate key, which gave it instead of `STATUS_INVALID_PARAMETER`;
- `NtSetInformationProcess`'s `ProcessInstrumentationCallback` (40).

The rest of `NtSetInformationProcess`, which D1135 lists as missing, had been converted since.

## Rules

1. The conversions are in `crates/nt-abi/src/wow64/native.rs`. A `UNICODE_STRING` within a structure is converted with it.
2. Lists whose records point to strings behind them (`NtQueryDirectoryObject`, `NtQueryOpenSubKeysEx`) are written by the handler to the thunk area, and as much of them as fits is given to the caller. A directory scan goes on after the last entry given; entries left over are `STATUS_MORE_ENTRIES`. The needed length is the x86 one.
3. `NtCreateUserProcess` takes the x86 forms of the process parameters, of `PS_CREATE_INFO` (0x48 bytes: phnt's structure laid out for x86, inferred; the native run D991 rests on was 64-bit) and of the attribute list. An image under `System32` is `SysWOW64`'s, as `CreateProcess` takes it (D1128).
4. `MemoryRegionInformation` is 28 bytes, or the documented 20 for a shorter buffer (D997's rule with x86's sizes, inferred).

## Not converted

The instrumentation callback stays refused: the runtime enters it as 64-bit code, no Microsoft document describes it, and what WoW64 does with it is not known.

What 64-bit code is refused as well is not a matter of width and stays as it was. Of the classes the thunks name, those are: process 3 and 37; system 11, 16, 21, 55, 57 and 64; object 3; thread 30; token 11 and 31; and section 2 and 4.

## Coverage

`m11_native_calls` and `m11_wow64_native_calls`, one program in both widths, and the unit tests of `wow64/native_tests.rs`, one of which fails when a new call has no conversion.
