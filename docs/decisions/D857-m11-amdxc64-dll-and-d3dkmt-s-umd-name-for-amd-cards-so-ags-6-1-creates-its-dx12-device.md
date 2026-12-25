# D857. M11: amdxc64.dll and D3DKMT's UMD name for AMD cards, so AGS 6.1 creates its DX12 device

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1021, D1171
- **Superseded by:** —

On a host with an AMD card, minwine presents AMD's D3D12 user-mode driver
the way AMD GPU Services (AGS) 6.1 looks for it:

- gdi32's `D3DKMTQueryAdapterInfo` answers `KMTQAITYPE_UMDRIVERNAME` (type
  1, `D3DKMT_UMDFILENAMEINFO`, 524 bytes) with `Version`
  `KMTUMDVERSION_DX12` (3) on an AMD adapter. The answer is
  `<NtSystemRoot>\System32\amdxc64.dll`, NUL-terminated, with the rest of
  `UmdFileName` zeroed and `Version` kept.
- A new guest DLL, `amdxc64.dll` (base `0x3FF8_3F00_0000`), exports only
  `AmdExtD3DCreateInterface`. Every interface id gets `E_NOINTERFACE` with
  `*ppvObject` NULL, and each id is logged once through minwine's log
  (D66). A NULL `ppvObject` gets `E_POINTER`; a NULL `riid` gets
  `E_INVALIDARG`, with `*ppvObject` NULL.
- `amdxc64.dll` is one of D848's vendor DLLs (`gpu_driver::DRIVER_FILES`).
  It is hidden from `System32` unless a card is AMD.

AGS then creates the device with `D3D12CreateDevice` and reports no AMD
extension. That is what it does on Windows with an AMD driver whose
extension entry point offers none of the interfaces AGS asks for.

## Why

The Last of Us Part I asserts when `agsDriverExtensionsDX12_CreateDevice`
fails (r19, the D854 report). Its disassembly is filed in
`docs/m11-evidence/tlou-ags/ags-dx12-createdevice.txt`, and it shows the
following:

- **How AGS finds the driver.** With an adapter, AGS opens it by its DXGI
  LUID, asks `D3DKMTQueryAdapterInfo(KMTQAITYPE_UMDRIVERNAME,
  KMTUMDVERSION_DX12)` for the driver's path, and calls `LoadLibraryW` on
  that path.
- **What failed.** minwine answered that type `STATUS_NOT_SUPPORTED`. AGS
  returned `AGS_NO_AMD_DRIVER_INSTALLED` (6) and created no device.
- **When AGS still succeeds.** Once the driver DLL is loaded, AGS returns
  `AGS_SUCCESS` with a plain `D3D12CreateDevice` device in either case:
  - the DLL has no `AmdExtD3DCreateInterface`;
  - the function returns no object for the creation interface
    (`{C4200955-...}`) and for `IAmdExtD3DFactory`.

So the minimum is the type 1 answer plus a DLL whose entry point offers
nothing. No preload is needed: AGS loads the path itself. The loading is
generic. Any program that asks D3DKMT for an AMD adapter's D3D12 driver
gets the same answer, and nothing in it is specific to a game.

r21 (`target/game-analysis/tlou/runs/r21-amdxc`) confirms it:

- AGS asked the two interface ids;
- vkd3d-proton created a third device and a swapchain;
- the game went on past the AGS assert.

## Sources

- **`AmdExtD3DCreateInterface`'s signature and `IAmdExtD3DFactory`'s id**
  come from `AmdExtD3D.h` in AMD's GPUOpen-Tools/common_src_amddxext,
  commit `e63b841531997d28314cae481aa6f7de8bfea7ab` (2022-01-25, "Update
  DX extension headers"). Its licence is MIT (Copyright 2016-2018 Advanced
  Micro Devices); the licence file and the header were read before use.
- **The other ids AGS asks for** are not in AMD's public headers.
  minwine does not define those interfaces. It knows the ids only as the
  bytes a caller passes, and logs them.
- **The layouts and constants** are `d3dkmthk.h`'s:
  - `D3DKMT_UMDFILENAMEINFO`;
  - `KMTQAITYPE_UMDRIVERNAME` = 1;
  - `KMTUMDVERSION_DX12` = 3.
  AGS's own call (type 1, size 0x20c, version 3) agrees.

## Documented, inferred, not observed

- **Documented:**
  - the D3DKMT layout and constants;
  - the AMD header's signature and factory id;
  - AGS's calls, which are read from the binary.
- **Inferred**, with no AMD Windows run:
  - **The path.** Windows answers a driver-store path
    (`...\DriverStore\FileRepository\u*.inf_amd64_*\...\amdxc64.dll`).
    minwine answers `System32`, where its driver DLLs are (atiadlxx.dll,
    D848). A program that only loads the path works either way.
  - **Other UMD versions** (DX9 to DX11) and **other vendors' cards** get
    `STATUS_NOT_SUPPORTED`. Windows answers their drivers' names, but
    minwine has no such driver. A path longer than `MAX_PATH` is also
    `STATUS_NOT_SUPPORTED`.
  - **The HRESULTs for NULL arguments** follow COM's conventions.
  - **`E_NOINTERFACE` for every id.** AMD's DLL offers its interfaces.
    minwine offers none, and failing is the documented way to say so
    (invariant 5: no success stub).

## Consequences

- `docs/abi.md` gets the base and the type 1 answer.
- The tests are `gpu_driver` (unit), `m11_amdxc64` and
  `m11_amdxc64_absent` (`oracle = no`, D49). `m11_gpu_driver` now expects
  type 1 in a buffer of the wrong size to be refused with
  `STATUS_INVALID_PARAMETER`, no longer `STATUS_NOT_SUPPORTED`.
- **`agsDriverExtensionsDX12_CreateFromDevice` still returns 6.** That
  path finds the driver with `GetModuleHandleA("amdxc64.dll")` and needs it
  already in the process. On Windows the D3D12 runtime has loaded it as
  the device's UMD. vkd3d-proton (D765, unmodified) does not load it.
  Loading it for the D3D12 runtime is left to a later decision.
  TLOU does not use this path.

## Rules out

- implementing AMD's extension interfaces (shader intrinsics, UAV slot,
  markers, app registration) without their public definitions;
- answering any UMD name minwine has no DLL for;
- game-specific loading.
