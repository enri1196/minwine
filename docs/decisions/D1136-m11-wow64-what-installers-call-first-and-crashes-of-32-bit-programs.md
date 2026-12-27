# D1136. M11 WoW64: what installers call first, and crashes of 32-bit programs

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** D1279, D1418
- **Superseded by:** —

**Decision.** The functions the Notepad++ 8.9.9 (NSIS) and WinMerge 2.16.44 (Inno Setup) installers import and minwine lacked are added in both widths. Three loader and exception rules change with them:
- `kernel32.dll` may export more to 32-bit programs than to 64-bit ones: `guest-dlls/kernel32/exports32.def` lists the extra names.
- A DLL named by its path under `System32` is loaded from `SysWOW64` in a 32-bit process.
- An unhandled exception in a 32-bit thread reaches the thread's last handler and ends the process with the exception's code.

Decided while continuing the WoW64 work the user asked for on 2026-12-23, and flagged for review with it.

## The functions

- **shell32 `SHFileOperationA/W`:** the work is `shell::fileop`, over a disk the tests can replace. Copies, moves, renames and deletes, with wildcards and `FOF_MULTIDESTFILES`. minwine has no Recycle Bin. `FOF_ALLOWUNDO` therefore deletes for good, which is what Windows does on a drive without one, and asks first unless `FOF_NOCONFIRMATION`. There is no progress window, no error box and no name-mapping handle.
- **shell32 `SHGetFileInfoA/W`:** display name, type name and attributes. A request for an icon, for the system image list or for `SHGFI_EXETYPE` returns 0, the documented failure.
- **user32 `CharNextA/W/ExA`, `CharPrevA/W/ExA`:** the ANSI code page has no lead bytes, so a character is one byte.
- **user32 `ExitWindowsEx`:** FALSE with `ERROR_PRIVILEGE_NOT_HELD`. minwine has no session to end and never shuts the host down.
- **gdi32 `CreateBrushIndirect`; kernelbase and kernel32 `GetUserDefaultLangID`, `GetSystemDefaultLangID`, `EnumCalendarInfoW/ExW`.**
- **`shfolder.dll`:** `SHGetFolderPathA/W`, entries that jump to shell32's (D860's mechanism). An NSIS stub takes `SHGetFolderPathW` from it and calls the result without a check.
- **kernel32, x86 only:** `InterlockedIncrement`, `InterlockedDecrement`, `InterlockedExchange`, `InterlockedExchangeAdd`, `InterlockedCompareExchange`, `InterlockedCompareExchange64`. 64-bit Windows has them as compiler intrinsics only. The reference list is of 64-bit exports, so `api/status.txt` does not list them. `check-guest-binaries` checks them against `exports32.def`.

## System32 by path

The loader opens DLLs by name for itself, past the redirection D1128 gave 32-bit file calls. A search of `System32` already used `SysWOW64`, but a full path did not. NSIS loads every DLL as `GetSystemDirectory() + "\name.dll"`. `Modules::open_dll` now applies `nt_abi::wow64::redirect_system32` to every candidate. The recorded name stays the `System32` one (D1132).

## The last handler

`RtlUserThreadStart` and `RtlUserFiberStart` for x86 pushed the memory at the handler's symbol, not its address. Each unhandled exception then called a garbage address and raised another one, until the stack overflowed: exit code `0xC00000FD` for every crash.

## Coverage

- Case `m11_shell_files` (x64) and the same program as x86, `m11_wow64_shell`, which also checks the Interlocked exports, `SHFOLDER.dll` by path, and that a 32-bit child that calls NULL exits with `0xC0000005`. Both are self-checking against documentation. No native run was made, so SHFileOperation's error codes and the type names are inferred.
- `shell::fileop` unit tests.
- By hand: the Notepad++ installer with `/S` exits 0, writes `C:\Program Files (x86)\Notepad++` and its registry entries, and leaves nothing in `Temp`. It creates no Start menu shortcuts yet.
- WinMerge's installer unpacks and starts its second program, which stops at `msimg32.dll`.

## Rules out

- Exporting the Interlocked functions from the 64-bit kernel32, where a program that probes for them would find what Windows does not have.
- A Recycle Bin that pretends: a deletion reported as undoable that is not.
