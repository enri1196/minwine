# D1202. M11 WoW64: OpenFile, dbghelp's module calls, faultrep and the notification icon (amends D774)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1240, D1241
- **Superseded by:** —

**Decision.** BioShock and Batman: Arkham City import eight functions of kernel32, dbghelp, shell32 and faultrep that minwine lacked. Each is exported in both widths and does what Microsoft documents, or fails the documented way where minwine has nothing behind it. No Windows run was made for this entry. The guest program prints the inferred answers as "observe" lines.

## OpenFile

- It covers every style Learn lists and fills the 136-byte `OFSTRUCT`.
- A bare name is searched for with `SearchPath`, whose directories are the ones Learn gives. Any other name goes through `GetFullPathName`.
- `OF_PROMPT` asks for a message box. minwine shows none: the call fails as if the user chose Cancel, and one log line says so.
- Inferred:
  - `OF_PARSE` returns 0; `OF_DELETE` and `OF_EXIST` return 1.
  - `OF_CREATE` opens for reading and writing.
  - `OF_CREATE` and `OF_PARSE` take a bare name in the current directory.
  - A full path that does not fit is ERROR_FILENAME_EXCED_RANGE.
  - The two reserved words hold the MS-DOS date and time that `OF_VERIFY` compares. A difference is ERROR_FILE_INVALID.

## dbghelp

- `SymLoadModule64` knows the modules the process has loaded, as the rest of minwine's symbol handler does (D774). It returns the module's base, or 0 with ERROR_SUCCESS for one loaded before, or when `SymInitialize` was asked to load them all. Any other file is ERROR_MOD_NOT_FOUND, because no image or symbol file is read.
- `SymSetSearchPath` succeeds and changes nothing, for the same reason.
- `SymGetModuleInfo64` answers from the image's headers and the loader list, and reports `SymExport`. It writes no more than `SizeOfStruct` bytes. A size below 584, which ends after `LoadedImageName`, is ERROR_INVALID_PARAMETER (inferred).
- `SymGetSymFromAddr64` is `SymFromAddr` in the older structure.

## faultrep.dll

A new DLL at `0x3FF8_5A00_0000` with one export. Batman: Arkham City imports `ReportFault` statically, so the DLL has to exist for the game to start. minwine has no error reporting, so the call returns `frrvErrNoDW`, "the error reporting client was unable to launch". The other names of Windows' DLL are missing.

## Shell_NotifyIcon

minwine has no notification area. Both functions check `cbSize` against the four sizes each width has, then return FALSE. A program that ignores the result, as BioShock's log window does, goes on without an icon. The error codes are inferred. ERROR_TIMEOUT is avoided on purpose: Learn tells programs to try again after it.

## Coverage

`m11_game_calls` and `m11_wow64_game_calls`, self-checking.
