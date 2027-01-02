# D764. M10: what DXVK 3.2.1 imports, answered from what minwine has

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M10
- **Amended by:** D767, D825, D1171, D1359, D1402, D1418, D1629, D1468, D1661
- **Superseded by:** —

**Decision.** DXVK 3.2.1's five x64 DLLs (D762) import 265 functions.
Before this decision, 42 of them had no export in minwine, and
`setupapi.dll` was an absent DLL (D735). minwine's loader refuses an
unresolved import, and an absent DLL's thunk ends the process. So each of
the 42 now has an export, plus `fgetwc` (mingw's `getwc` calls it), and
`setupapi.dll` is a guest DLL. Each follows Learn's contract where one
exists. Where it does not, the behaviour is marked inferred and
`m10_dxvk_imports` prints it as an "observe" line for the native run
(`.github/workflows/m10-dxvk-windows.yml`). What DXVK does with each call
is in `docs/m10-evidence/dxvk/README.md` (observed: DXVK's source).

## The functions

1. **ucrtbase** (from DXVK's statically linked libstdc++). minwine's
   streams are ANSI text streams only (D105): it has no Unicode stream
   modes.
   - `fputwc`, `putwc`, `getwc`, `fgetwc` and `ungetwc` convert one
     character through the locale's code page (`wctomb`, `mbtowc`). An
     unmappable character is `EILSEQ` and `WEOF`. `ungetwc` has one
     pushed-back byte, so a character of more bytes is `WEOF`.
   - `mbsrtowcs` is `mbrtowc`, character by character.
   - `strcoll` is byte order, as `wcscoll` is ordinal (D182). `strxfrm`
     is the identity, which that order needs.
   - `wcsftime` is `strftime`'s conversions one at a time, widened from
     the ANSI code page (the zone names' code page); other characters
     are copied as they are.
   - `_wfopen_s` is `_wfopen`, and every function has its `_o_` twin
     (D154).
2. **kernel32** (kernel32's own: `api-ms-win-core-processthreads` and
   `processtopology-obsolete` are hosted by kernel32).
   - `ProcessIdToSessionId` answers `SESSION_ID` for a process
     `OpenProcess` can open (Learn requires query access), and that
     call's error otherwise.
   - `SetProcessAffinityMask` makes Learn's checks: the mask is not 0
     and is a subset of the system mask, else `ERROR_INVALID_PARAMETER`.
     It then succeeds without recording the mask: minwine applies no
     affinity, just as `SetThreadAffinityMask`'s mask is recorded but
     not applied (partial). In DXVK only the mingw runtime references
     it.
3. **LUIDs.** `NtAllocateLocallyUniqueId` (and its `Zw` alias) is
   answered in ntdll, as D667's UI-language calls are: `HighPart` is
   the process id and `LowPart` a per-process counter from 1. Windows'
   counter is the kernel's, unique system-wide until restart (Learn).
   minwine has no system-wide counter, so two live processes never
   share a LUID, but a LUID of an ended process can return with its id.
   `AllocateLocallyUniqueId` is kernelbase's (`api-ms-win-security-base`
   is hosted there), with advapi32 forwarding to it. DXVK makes its DXGI
   and D3D9 adapter LUIDs this way when the Vulkan LUID is not valid,
   which it never is on Linux drivers.
4. **version.** `GetFileVersionInfoA` and `GetFileVersionInfoSizeA` were
   already kernelbase's (D181). version.dll now forwards them at
   ordinals 1 and 5, alphabetical as D740's 8, 9 and 17 (inferred).
   `VerQueryValueA` (kernelbase, `api-ms-win-core-versionansi`, ordinal
   16) converts the path and calls `VerQueryValueW`. The binary values
   (`\`, `\VarFileInfo\...`) are the same in both. Windows returns
   `\StringFileInfo` strings converted to ANSI, in room its block-size
   calculation leaves. minwine's blocks are the resource's exact size
   (D181), so such a query fails (partial). DXVK reads only `\`.
5. **user32.**
   - `EnumDisplayDevicesA` is `EnumDisplayDevicesW`'s answer in a
     `DISPLAY_DEVICEA`.
   - `GetDisplayConfigBufferSizes`, `QueryDisplayConfig` and
     `DisplayConfigGetDeviceInfo` (types 1, 2 and 4) are built from
     `EnumDisplayDevicesW` and `EnumDisplaySettingsW`.
     - Each display is one active path on `ADAPTER_LUID`, with a target
       mode and a source mode (layout in `docs/abi.md`).
     - The output technology comes from the connector name.
     - The target name has the output's name and no EDID ids or device
       path, since minwine has no monitor devices.
     - `QDC_ALL_PATHS` gives the active paths only.
     - Learn's errors (`ERROR_INVALID_PARAMETER` for the flags or the
       topology pointer, `ERROR_INSUFFICIENT_BUFFER`) are checked.
     - The ids, the mode order, and the errors for another adapter, id
       or a short packet are inferred.
   - DXVK calls these from every `EnumOutputs` (its EDID lookup). Without
     a device path it logs that and leaves HDR metadata blank, as it does
     wherever the EDID cannot be read.
6. **gdi32 D3DKMT** (19 thunks). minwine has no kernel-mode display
   driver.
   - `D3DKMTOpenAdapterFromLuid` opens `ADAPTER_LUID` only; `CloseAdapter`,
     `CreateDevice` and `DestroyDevice` work on handles of a table in
     gdi32. DXVK calls these only for a valid Vulkan LUID.
   - The shared-resource, keyed-mutex, synchronization-object,
     allocation and DC-from-memory calls name objects minwine never has.
     Those that would make one return `STATUS_NOT_SUPPORTED`; those that
     name one return `STATUS_INVALID_PARAMETER`.
   - `D3DKMTEscape` reaches no driver: `STATUS_NOT_SUPPORTED`.
   - These are `stub` rows: every DXVK caller treats a failure as "not
     available". All statuses are inferred.
7. **setupapi.dll** becomes a guest DLL (base `0x3FF8_2C00_0000`, no
   imports). It leaves `docs/absent-dlls.txt` and its `absent-setupapi`
   rule.
   - minwine has no Plug and Play tree, so `SetupDiGetClassDevsW` returns
     an empty set and `SetupDiEnumDeviceInterfaces` ends at once with
     `ERROR_NO_MORE_ITEMS`.
   - `SetupDiGetDeviceInterfaceDetailW` and `SetupDiOpenDevRegKey` cannot
     be given an element (`ERROR_INVALID_PARAMETER`, inferred).
   - `SetupDiDestroyDeviceInfoList` frees a set; DXVK never calls it.

## Bring-up (observed, 2026-12-09)

With the five DLLs staged, the self-checking cases pass under minwine on
lavapipe (llvmpipe, LLVM 23.1.5) and RADV (RX 9070 XT), headless and on
the Wayland desktop:

- `m10_dxgi_factory` checks adapters and outputs against user32.
- `m10_d3d11_triangle` and `m10_d3d11_window` check the frame pixel by
  pixel against the expected colours, the second through a swap chain.
- `m10_d3d9_triangle` does the same with the fixed-function pipeline.
- `m10_dxvk_imports` checks this decision's functions.

DXVK accepts the hand-assembled DXBC and refuses a changed checksum, as
Windows' runtime does. `m10_dxgi_factory` is a program of its own, as D762
lists. The windowed and headless D3D11 runs are one program with an
argument.

## Rules out

- **Vulkan's `deviceLUIDValid` synthesized.** DXVK would then call
  D3DKMT's adapter path and match monitors by LUID. Not needed for
  rendering, and the host driver's answer is passed through (D754).
- **An `NtAllocateLocallyUniqueId` system call** with a runtime-wide
  counter. Nothing minwine runs compares LUIDs across processes yet.
- **Fake monitor device paths or EDIDs.** A path that setupapi then
  cannot find would mislead more than an empty one.
- **Unicode stream modes** for the wide stdio functions (D105 keeps them
  out).
