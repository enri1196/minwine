# M10: vkd3d-proton 3.2

Recorded 2026-12-10. The facts behind D765 (the pin) and D766 (what
vkd3d-proton imports from minwine). Each Windows claim is marked
**observed** (a documented contract, vkd3d-proton's own source, or a run)
or **inferred**.

## The release

- `https://github.com/HansKristian-Work/vkd3d-proton/releases/download/v3.2/vkd3d-proton-3.2.tar.zst`,
  5,739,576 bytes, SHA-256
  `48c7bec7ce0846d045d97998a66a9d1a34bc7643ef6dae75a3cb81e810d08d9b`,
  equal to the digest GitHub publishes for the asset. Tag `v3.2` is
  commit `16ff748bd71a8662ac993fdf66f79370357608c4`, released 2026-12-04.
- `x64/` holds the two DLLs minwine stages:

  | DLL | bytes | SHA-256 |
  |---|---|---|
  | `d3d12.dll` | 151,566 | `c53ef84c0948df474b71c50c70dfd3e885101af3a5582c276a48e181e760c90b` |
  | `d3d12core.dll` | 6,721,550 | `9718e470804f3f1bd78fa2cb6af8dbecbb1b2184d2becab35b513723be8a5340` |

- The archive also holds `x86/` and `setup_vkd3d_proton.sh`, never
  staged, and no licence file.
- Licence: LGPL-2.1 or later (the source tree's `COPYING`, with the
  licence text in `LICENSE`). Both are vendored byte for byte in
  `docs/third-party/vkd3d-proton/`, with `SOURCE.txt`, the source
  pointer.
- Vulkan: `include/vkd3d.h` sets `VKD3D_MIN_API_VERSION` to Vulkan 1.3; the
  Vulkan-Headers submodule is 1.4.362, older than minwine's 1.4.363
  registry (D763). Required at device creation (observed:
  `libs/vkd3d/device.c`): `samplerMirrorClampToEdge`,
  `VK_EXT_robustness2` (`robustBufferAccess2`, `robustImageAccess2`,
  `nullDescriptor`), `shaderDrawParameters`, `VK_KHR_push_descriptor`,
  `maintenance5` and `maintenance6`. lavapipe and RADV have them all.

## What the DLLs import

`cargo xtask api-status --corpus <x64>` over the two DLLs, after D764:

- `d3d12.dll`: 90 imports, all usable.
- `d3d12core.dll`: 221 imports, 209 usable. The other 12:
  - `dxgi!CreateDXGIFactory1`: DXVK's `dxgi.dll` exports it (D762); the
    corpus check has no DXVK.
  - ten `gdi32!D3DKMT*` functions (shared fences and resources through
    the kernel-mode thunks): D764's stubs answer `D3DKMTOpenAdapterFromLuid`
    and `D3DKMTCreateDevice`; vkd3d-proton uses the rest only when the
    device was made (`d3d12_device_open_kmt`), and otherwise reports the
    D3DKMT API as unsupported.
  - `kernel32!ReplaceFileA`: absent from minwine, as was `ReplaceFileW`
    (D766).

## What vkd3d-proton does at run time (observed: source at the tag)

- **Loading.** `d3d12.dll` loads `d3d12core.dll` with
  `LoadLibraryA("d3d12core.dll")`. If that module lacks
  `CLSID_VKD3DCore` (Microsoft's core, beside a program), it frees it and
  loads `GetSystemDirectoryA() + "\d3d12core.dll"`.
- **Agility SDK.** `D3D12GetInterface(CLSID_D3D12SDKConfiguration)` is
  answered by `d3d12.dll`; `SetSDKVersion` returns `S_OK` and does
  nothing. A program's `D3D12SDKVersion` and `D3D12SDKPath` exports are
  never read. `d3d12core.dll` exports `D3D12SDKVersion` = 619.
- **Vulkan.** `d3d12core.dll` tries `winevulkan.dll`, then
  `vulkan-1.dll` (minwine's, D754).
- **Adapter.** The Vulkan physical device is chosen by the DXGI adapter's
  LUID (never valid on Linux drivers), then by PCI vendor and device id,
  then the first device.
- **Swap chain.** DXVK's `IDXGIFactory::CreateSwapChain*` on a Direct3D 12
  queue asks it for `IDXGIVkSwapChainFactory`; vkd3d-proton's swap chain
  (`libs/vkd3d/swapchain.c`) gets its `VkSurfaceKHR` from DXVK's
  `IDXGIVkSurfaceFactory` on vkd3d-proton's own instance.
- **Other calls at start.** `RegOpenKeyExA(HKCU\Software\Wine\VR)`
  (fails, so OpenXR is off), `LoadLibraryA("wineopenxr.dll")` (absent),
  `GetProcAddress` for `NtQueryTimerResolution`, `NtSetTimerResolution`,
  `NtDelayExecution`, `NtQueryInformationProcess` and
  `SetThreadDescription`, all of which minwine exports.
- **Pipeline cache.** `vkd3d-proton.cache` in the current directory (or
  `VKD3D_SHADER_CACHE_PATH`), written through `vkd3d-proton.cache.write`.
  On exit the write cache is promoted by `vkd3d_file_rename_overwrite`:
  `MoveFileA`, and on `ERROR_ALREADY_EXISTS`
  `ReplaceFileA(target, source, NULL, 0, NULL, NULL)` (D766).

## The test applications

vkd3d-proton's own tests (`tests/d3d12*.c`) and demos need its meson
build and `widl`; the demos run until their window is closed. minwine
checks the layer with its own self-checking programs instead (D765):
`m10_d3d12_device`, `m10_d3d12_triangle` (headless and "window"),
`m10_d3d12_agility` (with `m10_d3d12core_standin.dll`) and
`m10_vkd3d_imports`.

## Bring-up (observed: runs under minwine, 2026-12-10)

Staged with DXVK 3.2.1 (D762), on lavapipe (llvmpipe, LLVM 23.1.5, vendor
0x10005) and RADV (AMD Radeon RX 9070 XT, RADV GFX1201):

| | lavapipe | RADV |
|---|---|---|
| highest feature level | 11_1 | 12_2 |
| shader model | 6.0 | 6.7 |
| root signature | 1.1 | 1.1 |
| binding / tiled / conservative tier | 3 / 1 / 0 | 3 / 4 / 3 |
| UMA, cache-coherent UMA | 1, 1 | 0, 0 |

- `m10_d3d12_triangle`: 3,840 pixels compared headless (392 inside the
  triangle), 15,360 in the window (1,568 inside), five frames presented;
  no differences on either driver.
- `D3D12GetDebugInterface` is `DXGI_ERROR_SDK_COMPONENT_MISSING`; a
  minimum feature level of 10_0 is `E_INVALIDARG`; `d3d12core.dll` loads
  from the system directory.
- A changed DXBC checksum is accepted (`S_OK`): vkd3d-proton does not
  check it. Windows' runtime is expected to refuse it (inferred; the
  native run prints it).
- `m10_d3d12_agility`: with the stand-in core in `.\D3D12_0\` (the SDK
  path the program exports), it is never loaded and the device is made on
  System32's core; with it beside the executable, it is loaded, asked for
  `CLSID_VKD3DCore` (E_NOINTERFACE), freed, and the device is made on
  System32's core, which minwine's base-name-keyed loader then maps.
- `m10_vkd3d_imports`: every check passes; the creation time is the
  replacement's, as D766 records.
- DXVK's `dxgi.dll` logs an unknown `QueryInterface` for `IDXCoreAdapter`
  from `d3d12core.dll`; vkd3d-proton goes on without it.
- The device's `VkPhysicalDeviceFeatures2` chain on RADV is about 51
  structures, under the 64 that minwine's `vulkan-1.dll` copies (D754's
  `MAX_CHAIN`).

## Native run 48500326596 (observed: windows-2025, 2026-12-10)

`.github/workflows/m10-vkd3d-windows.yml` at ca66b68d, filed unedited in
`run-48500326596/`. Windows' own Direct3D 12 ran on the runner's
"Microsoft Basic Render Driver" (no GPU).

- **Frames.** `m10_d3d12_triangle` and `m10_d3d12_window` exited 0: the
  expected frames hold on Windows as under minwine. Windows refuses a
  changed DXBC checksum (`E_INVALIDARG`); vkd3d-proton accepts it
  (`S_OK`). That is vkd3d-proton's, used unmodified (D765), and no
  program minwine runs depends on it.
- **Device.** `m10_d3d12_device` exited 0. Windows' in-box
  `D3D12Core.dll` is loaded from the system directory (D765's inference
  holds) and exports `D3D12SDKVersion` 616; vkd3d-proton's is 619.
  `D3D12GetDebugInterface` succeeds on Windows; vkd3d-proton's has no
  debug layer.
- **Agility SDK.** `m10_d3d12_agility` exited 6, as expected: its checks
  describe vkd3d-proton. Windows loads the SDK path's stand-in core
  (`attach asked detach`) and then fails `D3D12CreateDevice` (facility
  0x7e code 3) instead of falling back, and never loads a stand-in
  beside the executable. Under minwine the SDK path is never searched
  (D765), so The Witcher 3 gets vkd3d-proton's core.
- **ReplaceFile.** `m10_vkd3d_imports` exited 0. D766's inferred errors
  match: a missing replacement or replaced file is error 2 with nothing
  changed, a non-NULL `lpExclude` is error 87, an existing backup file is
  replaced. Windows keeps the replaced file's creation time and its
  hidden attribute; minwine keeps neither (D766's partial rows: no
  settable creation time, no hidden attribute). The last-error value
  Windows leaves after a successful call with a backup (203) is not
  copied.
