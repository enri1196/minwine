# D1151. M11 the last installer DLLs for i686, and a custom action server of the other width (amends D930, D931, D1129, D1132)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1185
- **Superseded by:** —

The 32-bit set gets avrt, tbs, ntdsapi, hid, the five xinput DLLs, dinput,
dinput8, dsound, msi and `msiexec.exe`, from the same sources as the 64-bit
ones. A DLL custom action whose DLL is of the other width than the installing
process runs in the `msiexec.exe` of its own width. With that, D931's exit is
met: Microsoft's `vc_runtimeMinimum_x64.msi` installs and uninstalls without
`IGNOREDEPENDENCIES=ALL`, its 32-bit `WixDependencyCheck` included
(`docs/m11-evidence/msi-engine/`).

## Custom actions of the other width

- The installing process finds the DLL's machine when it does not load
  (`ERROR_BAD_EXE_FORMAT`), and starts the other `msiexec.exe` with
  `/MinwineCustomAction <read> <write>`, two inherited pipe handles.
- The server loads the DLL and calls the entry point with a session handle of
  its own. What the DLL asks of the session (properties, mode, language,
  formatted text, conditions, feature and component states, log lines) goes
  back over the pipes. The install's state stays in one process.
- The server opens the package itself for `MsiGetActiveDatabase`. The engine
  reads packages only (D924), so both see the same rows.
- An action that ends its process fails as one that returned an error.
- The option and msi.dll's export `minwine_custom_action` (ordinal 1000, past
  Windows' last) are minwine's own. Windows has a server of its own kind, for
  actions of both widths; ours is used for the other width only, and a DLL of
  the installing process's width still runs in it (D930).

## A 32-bit installing process

- The install thread runs with System32 redirection off, so a 64-bit package's
  `System64Folder` is the real System32 and `SystemFolder` is SysWOW64. The
  program's own thread, and a custom action DLL of the process's width, keep it
  on.
- `MsiGetFeatureState` and `MsiGetComponentState` are new in both widths
  (`WixDependencyCheck` calls the second). An unknown name is 1606 or 1607.
  Both answer that before `CostFinalize` too, which is inferred.

## The registry's 32-bit view

nt-abi adds `KEY_WOW64_32KEY` for 32-bit code that names no view only where the
key's name is absolute. A name relative to an open key keeps that key's view.
Before, a 32-bit program that opened a key with `KEY_WOW64_64KEY` got the
32-bit view for the keys below it. That Windows does the same is inferred from
Microsoft's pages on `KEY_WOW64_64KEY`; no native run has checked it.

## What else 32-bit code found

- The delay-load resolver (D667) reads 4-byte thunks and a 4-byte module slot
  in a 32-bit process.
- Version and other resources are read from PE32 files as from PE32+ ones, by
  programs of either width. Before, a 32-bit file had no version for anyone, so
  an installer's file versioning rules saw every 32-bit DLL as unversioned.
- Registry seed level 21 adds DirectInput's four classes to the 32-bit view.
- `MinwineWindow`'s `DINPUT` operation always writes the x64 form of a device
  object record; the 32-bit dinput-core converts it for the program.
- `check-guest-binaries` follows imports by ordinal between 32-bit DLLs.

## Ruled out

- Loading a DLL of the other width into the installing process. A process has
  one ntdll and one loader database per width, and a 64-bit process has none
  for the other.
- Running every DLL action in a server. It costs a process start per action
  and changes D930's results for nothing a package was seen to need.
- 32-bit `msvcp140.dll` (D1150), `xaudio2_9.dll`, whose callbacks run inside
  the host's mixing pass on 64-bit frames, and `vulkan-1.dll` (D1149).

Cases: `m11_wow64_msi_database`, `m11_wow64_msi_install`,
`m11_wow64_msi_custom_action`, `m11_msi_custom_action_dll32`,
`m11_wow64_msi_custom_action_dll64`, `m11_wow64_dinput_scripted`,
`m11_wow64_xinput_scripted`, `m11_wow64_xinput_redist`,
`m11_wow64_hid_scripted`, `m11_wow64_tbs_ntdsapi`, `m11_wow64_dsound`,
`m11_wow64_dsound_nodevice` and `m11_wow64_delayload`. `m11_dsound` and
`m11_dsound_nodevice` are the 64-bit DirectSound cases D818 lacked.
