# M10 slice 4: DXVK 3.2.1

Recorded 2026-12-09. The facts behind D762 (the pin), D763 (the registry)
and D764 (what DXVK imports from minwine). Each Windows claim is marked
**observed** (a documented contract, DXVK's own source, or a run) or
**inferred**.

## The release

- `https://github.com/doitsujin/dxvk/releases/download/v3.2.1/dxvk-3.2.1.tar.gz`,
  18,671,440 bytes, SHA-256
  `18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c`,
  equal to the digest GitHub publishes for the asset. Tag `v3.2.1` is
  commit `83247ae` ("[meta] Release 3.2.1"), released 2026-12-08.
- `x64/` holds the five DLLs minwine stages:

  | DLL | bytes | SHA-256 |
  |---|---|---|
  | `d3d8.dll` | 1,560,576 | `9d9e7b65bdfc2c68f41188c5af9cdff6955bdd21ac414aa02c1f8e069b17f27c` |
  | `d3d9.dll` | 7,532,544 | `4dfa75535232d7197e20d03a04e4929883d0c8090338cd3d6a9d611d9bedb3db` |
  | `d3d10core.dll` | 122,880 | `dc901e0083cdd4e17c735c0efa15c8c94c35fd75929765604e8cfcf5f9e566e6` |
  | `d3d11.dll` | 7,671,808 | `6ddc278ea2cab3bc86ccbc82d3d71f38a8c9acc5f5068e3cce8b5ec0f7db761a` |
  | `dxgi.dll` | 5,640,192 | `eeada6e931a810333c8888dc7eea7195c7ed735ec8f7cebbbbb9ff6eac26e401` |

- Licence: zlib/libpng (the source tree's `LICENSE`; the release archive
  carries no licence file).

## What the DLLs import

`cargo xtask api-status --corpus <x64>` over the five DLLs, before this
slice: 265 distinct functions; 42 had no export in minwine:

| From | Functions |
|---|---|
| gdi32 | 20 `D3DKMT*` |
| user32 | `EnumDisplayDevicesA`, `GetDisplayConfigBufferSizes`, `QueryDisplayConfig`, `DisplayConfigGetDeviceInfo` |
| setupapi | `SetupDiGetClassDevsW`, `SetupDiEnumDeviceInterfaces`, `SetupDiGetDeviceInterfaceDetailW`, `SetupDiOpenDevRegKey` |
| version | `GetFileVersionInfoA`, `GetFileVersionInfoSizeA`, `VerQueryValueA` |
| kernel32 | `ProcessIdToSessionId`, `SetProcessAffinityMask` |
| advapi32 | `AllocateLocallyUniqueId` |
| ucrtbase | `fputwc`, `getwc`, `putwc`, `ungetwc`, `mbsrtowcs`, `strcoll`, `strxfrm`, `wcsftime`, `_wfopen_s` |

minwine's loader refuses a DLL whose import does not resolve, and
`setupapi.dll` was an absent DLL (D735), whose imports bind to thunks
that end the process when called. So each needs a real export (D764).
After D764 every import resolves. `api-status --corpus` still counts the
15 D3DKMT calls that fail by design as not usable, since they are `stub`
rows. No DXVK path that rendering takes reaches them.

## What DXVK does with them (observed: DXVK's source at the tag)

- **Vulkan.** `vulkan_loader.cpp` tries `LoadLibraryA("winevulkan.dll")`,
  then `"vulkan-1.dll"`, and takes `vkGetInstanceProcAddr` by name.
- **Required Vulkan features.** `DxvkVulkanApiVersion` is 1.3;
  `dxvk_device_info.cpp` requires `VK_KHR_load_store_op_none`,
  `VK_KHR_maintenance5`, `VK_KHR_maintenance6`, `VK_EXT_robustness2`
  (`robustBufferAccess2`, `nullDescriptor`) and `VK_EXT_depth_clip_enable`.
  The first is not in Vulkan-Headers 1.3.275 (D763).
- **D3DKMT.** On the startup path only
  `D3DKMTOpenAdapterFromLuid` (`DxvkAdapter`'s constructor) and then
  `D3DKMTCreateDevice` (`DxvkDevice`'s), and only when
  `VkPhysicalDeviceIDProperties::deviceLUIDValid` is true. Linux drivers
  report it false, and minwine passes it through (D754), so neither is
  called. The rest serve shared resources (`OpenResource2`,
  `OpenResourceFromNtHandle`, `QueryResourceInfo*`, `ShareObjects`,
  `DestroyAllocation`), keyed mutexes (`CreateKeyedMutex2`,
  `OpenKeyedMutex`, `DestroyKeyedMutex`; acquire and release are looked
  up with `GetProcAddress`), synchronization objects (`Open*`,
  `DestroySynchronizationObject`), GDI access to surfaces
  (`CreateDCFromMemory`, `DestroyDCFromMemory`), and `D3DKMTEscape` with
  two Wine-private escape types (`0x80000000` shared-resource metadata,
  `0x80000001` fullscreen present rectangle, always with adapter 0).
  Every caller treats a non-zero status as "not available" and logs or
  falls back.
- **`AllocateLocallyUniqueId`.** `util_luid.cpp`: the DXGI and D3D9
  adapter LUID when the Vulkan LUID is not valid. Called when an adapter
  is described, so at startup.
- **Display configuration.** `wsi_monitor_win32.cpp`: monitors by adapter
  LUID (`GetDisplayConfigBufferSizes`, `QueryDisplayConfig`,
  `DisplayConfigGetDeviceInfo` with `GET_SOURCE_NAME`) only when the LUID
  is valid; and `getMonitorEdid`, reached from `DxgiOutput`'s constructor
  (so from every `EnumOutputs`): `GET_SOURCE_NAME` and `GET_TARGET_NAME`
  give the monitor's device path, then setupapi lists
  `GUID_DEVINTERFACE_MONITOR` interfaces to find it and reads its `EDID`
  value. Any failure logs and leaves the HDR metadata blank.
- **`EnumDisplayDevicesA`.** `d3d9_interface.cpp`: with
  `d3d9.enumerateByDisplays` (default true) D3D9 makes one adapter per
  display device attached to the desktop. None attached means no D3D9
  adapter at all.
- **version A.** `dxgi_options.cpp`: the XeSS workaround, only when
  `libxess.dll` is loaded.
- **`ProcessIdToSessionId`.** `d3d11_resource.cpp`, `d3d11_fence.cpp`:
  named shared handles only.
- **`SetProcessAffinityMask`.** Not called by DXVK's source; it comes with
  the statically linked mingw runtime (winpthreads' affinity calls).
- **ucrtbase.** From the statically linked libstdc++ (wide streams and
  locale facets).

## What DXVK reads and writes at run time (observed: source)

- Environment, through `GetEnvironmentVariableW`: `DXVK_LOG_LEVEL`,
  `DXVK_LOG_PATH` (`none` turns the log off), `DXVK_CONFIG_FILE`,
  `DXVK_CONFIG`, `DXVK_HUD`, `DXVK_SHADER_CACHE`,
  `DXVK_SHADER_CACHE_PATH`, `DXVK_DEBUG`.
- Its log: `<exe>_<dll>.log` in the current directory, unless ntdll
  exports `__wine_dbg_output` (minwine's does not).
- `dxvk.conf` from the current directory or `DXVK_CONFIG_FILE`.
- Its shader cache under `%LOCALAPPDATA%\dxvk`.
- Windows and monitors: `EnumDisplayMonitors`, `GetMonitorInfoW`
  (`szDevice`), `MonitorFromPoint`, `EnumDisplaySettingsW` (current and
  registry modes), `GetWindowRect`, `GetClientRect`, `GetWindowLongW`,
  `IsWindow`, `GetForegroundWindow`, and for fullscreen `SetWindowPos`,
  `MoveWindow`, `ChangeDisplaySettingsExW`.

## The test applications (observed)

- DXVK's `tests/` left its tree; the programs live in
  `https://github.com/doitsujin/dxvk-tests` (zlib), last commit
  `257d9e47c1e6092df1f5da4ab36367769cb13f35` (2024-10-29).
- `d3d11-triangle` and `d3d9-triangle` compile their HLSL at run time with
  `D3DCompile` (`d3dcompiler_47.dll`, which minwine does not have) and run
  until the window is closed. `dxgi-adapters` and `d3d11-formats` need no
  compiler.
- minwine's conformance runner compares exit code, stdout and stderr; it
  has no image comparison.

So the frames are checked by minwine's own self-checking programs (D762).

## Bring-up (observed: runs under minwine, 2026-12-09)

`cargo xtask dxvk-stage`, then `cargo xtask conformance` of the five
cases, on lavapipe (`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`,
llvmpipe, LLVM 23.1.5) and on RADV (RX 9070 XT). Each of the three
no-display cases was also run without `WAYLAND_DISPLAY`. Every case
passed:

| Case | What it shows |
|---|---|
| `m10_dxvk_imports` | D764's functions, through their documented contracts |
| `m10_dxgi_factory` | DXVK's adapters (RADV: the RX 9070 XT and the iGPU) found again by LUID; output `\\.\DISPLAY1` at its monitor's rectangle; the current 3840 x 2160 in the mode list |
| `m10_d3d11_triangle` | 64 x 64, no window: 3840 compared pixels as expected (392 inside the triangle) |
| `m10_d3d11_window` | 128 x 128 flip-model swap chain: 15360 pixels as expected, five frames presented |
| `m10_d3d9_triangle` | D3D9 fixed function, 128 x 128: 15360 pixels as expected, five frames presented |

What DXVK's logs say (`<exe>_dxgi.log`, `<exe>_d3d11.log`,
`<exe>_d3d9.log` in the work directory):

- `DXGI: Found monitors not associated with any adapter, using fallback`.
  The Vulkan LUID is not valid, so DXVK gives the outputs to the first
  adapter.
- `getMonitorEdid: Failed to get monitor device path`. The target name
  has no device path (D764), so there is no HDR metadata.
- `D3D11: Shader hash validation failed`. This is the program's
  deliberately changed checksum: DXVK refuses it with `E_INVALIDARG`, as
  Windows does.
- On lavapipe, D3D9 names the adapter "AMD Radeon RX 6700 XT". That is
  DXVK's own substitute for a software Vulkan device, not minwine's.

## Native run 48496565596 (observed: windows-2025, 2026-12-10)

`.github/workflows/m10-dxvk-windows.yml` at d9a3503f, filed unedited in
`run-48496565596/`. Windows' own Direct3D ran on the runner's
"Microsoft Basic Render Driver" (feature level 11_0, no GPU).

- `m10_dxgi_factory`, `m10_d3d11_triangle`, `m10_d3d11_window` and
  `m10_d3d9_triangle` exited 0 with no FAIL lines. The expected frames
  and the hand-assembled DXBC hold on Windows as under minwine, and a
  changed checksum is `E_INVALIDARG` there too.
- `m10_dxvk_imports` exited 3. What it shows against D764:
  - **I-wchar (minwine differs).** On a binary stream (`"w+b"`),
    `fputwc` and `putwc` write each character's two UTF-16LE bytes
    (`41 00 ...`), `U+263A` included, and `getwc` reads two bytes back.
    D764 converted through the code page on every stream. Fixed by D767.
  - **I-version (minwine differs).** `GetFileVersionInfoSizeA` is 700
    bytes for this program's 348-byte resource (2n + 4), and
    `VerQueryValueA` of `\StringFileInfo\...\FileDescription` succeeds
    (17 characters). minwine answers 348 and fails the string (D764's
    partial row). Fixed by D767.
  - **I-display and I-kmt (not settled).** In the runner's session (2)
    `GetDisplayConfigBufferSizes` gave no active path, so the program
    found no adapter LUID for D3DKMT. That is the runner's session, not
    a value for minwine (no VM values); the display configuration and
    D3DKMT statuses stay inferred. An unknown LUID is
    `STATUS_INVALID_PARAMETER`, as D764 answers.
  - **Agrees with D764:** a process that does not exist is
    `ERROR_INVALID_PARAMETER` for `ProcessIdToSessionId`; the affinity
    checks; two distinct LUIDs; `mbsrtowcs`, `strcoll`/`strxfrm`,
    `wcsftime`; a wrong `cbSize` for `SetupDiEnumDeviceInterfaces` is
    `ERROR_INVALID_USER_BUFFER`.
  - **Not copied:** the session id 2 and the one Hyper-V monitor
    interface are the runner's (VM) values. minwine keeps session 1 and
    an empty Plug and Play tree.

## Native run 48503769901 (observed: windows-2025, 2026-12-10)

The same workflow at 062c6c29 (D767), filed unedited in
`run-48503769901/`. The four D3D cases exited 0 again.
`m10_dxvk_imports` exited 2, the two display-configuration lines of the
runner's session only (as in run 48496565596):

- **I-wchar and I-version now pass on Windows** with D767's
  expectations: raw UTF-16LE on a binary stream; the A size 2n + 4 and
  FileDescription answered in ANSI.
- **New: the W size equals the A size** on Windows (2n + 4, the
  resource size plus 352 for this 348-byte resource). minwine's
  `GetFileVersionInfoSizeW` still answers the resource size (D181). To
  fix.
