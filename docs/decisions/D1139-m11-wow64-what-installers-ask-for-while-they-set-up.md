# D1139. M11 WoW64: what installers ask for while they set up

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** D1145, D1154, D1199, D1310, D1499
- **Superseded by:** —

**Decision.** minwine has the GDI, theme, shell-link and icon functions that Inno Setup's Delphi runtime needs, and its own `regsvr32.exe` in both widths. `CreateProcess` from 32-bit code follows the file system redirection. With these, WinMerge's Inno Setup installer and its uninstaller run to completion silently, as D874's first slice asks of a real Inno Setup installer. Decided while continuing the WoW64 work the user asked for on 2026-12-23, and flagged for review with it.

## Shell links

`CLSID_ShellLink` is shell32's own class, registered in both registry views by seed level 19. The object has `IShellLinkW`, `IShellLinkA`, `IPersistFile` and `IPropertyStore`.

- `shell::lnk` writes and reads MS-SHLLINK files: the ID list, the link information, the strings, the environment block and the property store. `SHAddToRecentDocs` (D748) writes through it as well.
- `IPropertyStore` holds at most 16 properties. Setup stores the taskbar's application ID there.
- `Resolve` does not search for a moved target. There is no `IShellLinkDataList`.
- `ShellExecute` on a `.lnk` file starts its target with the link's arguments, directory and show command.

The prefix's Start menu and desktop are folders in the prefix. Nothing is written to the host's application menu.

## regsvr32.exe

It loads a DLL and calls `DllRegisterServer`, `DllUnregisterServer` (`/u`) or `DllInstall` (`/i`), with the exit codes Raymond Chen documents: 1 a wrong command line, 2 `OleInitialize`, 3 the DLL does not load, 4 no such entry point, 5 the call failed. Given a DLL of the other width, it runs the other system folder's `regsvr32.exe` and returns its exit code, as Windows does. The message texts are minwine's own.

`target/guest/syswow64` therefore holds programs as well as DLLs. A program's i686 build has the image base `0x400000`.

## CreateProcess and the redirection

A program that 32-bit code starts by a path under `System32` is `SysWOW64`'s, and one under `Sysnative` is `System32`'s, unless the thread turned the redirection off (D1128). Where `SysWOW64` has no such program, `System32`'s is started. Windows would fail there, but its `SysWOW64` has a copy of `msiexec.exe` and `icacls.exe`, which minwine has only for x64.

## GDI

- `Arc`, `Chord`, `Pie`, the four region painting functions, both flood fills and `MaskBlt` draw. The part of an ellipse between two rays is a polygon that the ellipse's own pixels are cut with, so an arc's pixels are always the ellipse's.
- `GetSystemPaletteEntries` returns 0, because no display has a palette (D438).
- `AddFontResourceW` adds a font for the calling process only. `RemoveFontResourceW` is missing on purpose: the fonts it would remove are not shared.

## Themes, windows and the rest

- uxtheme has the whole documented theme API, with visual styles still off (D437). A function that takes a theme handle refuses every one with `E_HANDLE`, and `GetThemeSys*` answer from the system.
- `AnimateWindow` shows or hides at once. `ShowOwnedPopups` is the hide and show of D366.
- `ShutdownBlockReason*` keep the text with the window. No shutdown asks for it.
- `SHChangeNotify` tells nobody, because there is no `SHChangeNotifyRegister`. `GetActiveObject` finds nothing, because there is no running object table.
- `GetSystemDEPPolicy` answers AlwaysOn.
- `RegGetValue` takes a NULL size when it only looks for a value. It used to fault.

## Coverage

- Cases `m11_gdi_areas`, `m11_setup_calls`, `m11_shell_link` and `m11_regsvr32`, each with a build for x86 (`m11_wow64_gdi`, `_setup`, `_link`, `_regsvr32`), self-checking against documentation. No native run was made.
- `gdi`, `shell` and `registry` unit tests.
- By hand: WinMerge 2.16's installer with `/VERYSILENT` exits 0 after its files, shortcuts and uninstall key, and its uninstaller removes them all.

## Left out

- **Type libraries.** `LoadTypeLib` and `RegisterTypeLib` do not exist, so an ATL DLL's `DllRegisterServer` fails after it has written its class. WinMerge's Explorer extension ends that way: `regsvr32` exits with 5, which setup ignores. Nothing in minwine loads Explorer extensions.
- `SHBrowseForFolderW`, the MDI functions and `ImageList_Read` and `ImageList_Write`.

## Rules out

- Icons or menu entries on the host's desktop as a side effect of a program saving a shell link.
- `regsvr32.exe` reporting success for a registration that failed.
