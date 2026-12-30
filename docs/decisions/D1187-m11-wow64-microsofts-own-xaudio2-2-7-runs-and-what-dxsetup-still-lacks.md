# D1187. M11 WoW64: Microsoft's own XAudio2 2.7 runs, and what DXSETUP still lacks

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1189, D1629
- **Superseded by:** —

**Decision.** 32-bit games that use XAudio2 2.7 or older get Microsoft's DLLs
from the DirectX redistributable they ship with. minwine provides no
`xaudio2_7.dll`, `xapofx1_5.dll` or `x3daudio1_7.dll` of its own, and provides
what those DLLs import instead. `DXSETUP.exe` does not install them yet: it
stops at `advpack.dll`, and what it needs after that is listed below as open
work, not hidden behind a success answer.

## What Microsoft's DLLs needed

The June 2010 `XAudio2_7.dll`, `XAPOFX1_5.dll` and February 2010
`X3DAudio1_7.dll` import `msvcrt`, `ole32`, `rpcrt4`, `advapi32`, `winmm`,
`user32` and `kernel32`, and create `MMDeviceEnumerator` for output. Only
`msvcrt.dll` lacked names. The 32-bit one gains `_vsnwprintf`, by
`_vsnprintf`'s rules, and forwards `sin`, `cos`, `sqrt`, `ceil`, `floor`,
`_aligned_malloc` and `_aligned_free` to ucrtbase. The 64-bit `msvcrt.dll` still
lacks them, so Microsoft's 64-bit XAudio2 2.7 would stop there.

With them, `regsvr32 /s XAudio2_7.dll` registers its classes, and
`tests/guest-progs/m11_wow64_xaudio2_7.c` creates the 2.7 engine through
`CoCreateInstance` and plays a stereo buffer: the private null sink recorded
440 Hz on the left and 660 Hz on the right, whole and without a gap. X3DAudio
and XAPOFX's `CreateFX` work too
(`docs/m11-evidence/wow64-sound/observation.txt`). No conformance case runs that
program, since the DLLs are Microsoft's and are not in this repository.

## DXSETUP

`DXSETUP.exe /silent` loads, now that user32 has `CharLowerA` (new with
`CharUpperA`, `CharLowerBuffA` and `CharUpperBuffA`, in both widths). It then
loads `advpack.dll` for `IsNTAdmin`, finds none, logs that the user is no
administrator and ends with -15 (`DSETUPERR_NOTADMIN`), having installed
nothing. After `advpack.dll` it, `dsetup32.dll` and `dxupdate.dll` look up, by
name, these setupapi functions that minwine lacks: `SetupOpenInfFileA`,
`SetupCloseInfFile`, `SetupFindFirstLineA`, `SetupFindNextLine`,
`SetupGetLineTextA`, `SetupGetInfInformationA`, `SetupInstallFromInfSectionA`,
`SetupOpenFileQueue`, `SetupCloseFileQueue`, `SetupDefaultQueueCallbackA`,
`SetupIterateCabinetA`, `SetupCopyOEMInfA`, `SetupQueryRegisteredOsComponent`,
`SetupRegisterOsComponent` and `SetupUnRegisterOsComponent`; and in the
property sheet that only the interactive run shows, `PropertySheetA`,
`CreatePropertySheetPageA` and `CreateFontIndirectA`. That is an INF installer
and a cabinet reader: work of its own.

## The rest

A letter whose other case takes another number of bytes in the process code
page stays as it is in the A functions, since they convert in place. That is
**inferred**: no Windows run asked.

## Rules out

- An `advpack.dll` whose `IsNTAdmin` only says yes, without the INF functions
  behind it: DXSETUP would then fail later, after changing the prefix.
