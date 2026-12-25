# D848. M11: atiadlxx.dll and nvapi64.dll, present only for their vendor's cards

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D856, D857, D1062, D1080, D1172, D1269
- **Superseded by:** —

minwine ships two new guest DLLs:

- **`atiadlxx.dll`** (base `0x3FF8_3A00_0000`) is the AMD Display Library,
  as far as AGS 6.1 uses it.
- **`nvapi64.dll`** (base `0x3FF8_3B00_0000`) exports `nvapi_QueryInterface`.

On bare-metal Windows each DLL is present only where its vendor's driver
is installed, and minwine does the same:

- A DLL whose vendor has no card with a driver identity is hidden from
  `System32`. An AMD card always has one. An NVIDIA card has one only under
  NVIDIA's own kernel driver (`nvidia`) with a readable version, not under
  nouveau.
- A program on a host without the card sees `LoadLibrary` fail with
  `ERROR_MOD_NOT_FOUND`, as on Windows. It never gets a DLL that answers
  about a card that is not there.

## Hiding

`Vfs::hide_system32` is generic: it takes a list of file names from the
runtime (`gpu_driver::hidden_files`). For a hidden name in `System32`:

- opening it is `STATUS_OBJECT_NAME_NOT_FOUND`;
- creating it is `STATUS_ACCESS_DENIED`;
- querying its attributes is `STATUS_OBJECT_NAME_NOT_FOUND`;
- a directory listing leaves it out.

Rename and link onto a hidden name are not covered.

## atiadlxx.dll

It exports the 33 names `amd_ags_x64.dll` 6.1 looks up (from its import
strings and its function table).

- **Implemented from the class keys (D845, D846):**
  - `ADL2_Main_Control_Create` and `_Destroy`;
  - `ADL2_Adapter_NumberOfAdapters_Get`;
  - `ADL2_Adapter_AdapterInfoX2_Get` and `_AdapterInfoX4_Get`;
  - `ADL2_Adapter_MemoryInfo_Get` and `_MemoryInfo2_Get`;
  - `ADL2_Graphics_Versions_Get` and `_VersionsX2_Get`.
- **Adapters.** The AMD cards in class key order.
- **Arrays.** Each array is allocated through the program's malloc callback.
- **Primary display.** The adapter of class key `0000` names the primary
  display.
- **Errors.** The ADL SDK's codes:
  - `ADL_ERR_NOT_INIT` (-2) for an unknown context;
  - `ADL_ERR_INVALID_PARAM` (-3) for a NULL callback;
  - `ADL_ERR_INVALID_ADL_IDX` (-5) for a bad index;
  - `ADL_ERR_NULL_POINTER` (-9).
- **`ADL_ERR_NOT_SUPPORTED` (-8)** for whatever the host cannot answer
  without the amdgpu ioctl. AGS tolerates each of these:
  - ASIC family and core info (`ASICFamilyType`, `Graphic_Core_Info`,
    `GcnAsicInfo`, `ObservedGameClockInfo`);
  - Overdrive 5/6/N/8;
  - the display functions (`DisplayMapConfig`, `SLSMap*`, `Modes`,
    `SourceContentAttribute`, `DDCInfo2`, `DisplayInfo`, `FreeSync_Cap`).
- **Absent.** Every other ADL function is missing (D54).
- **No atiadlxy.dll.** AGS tries `atiadlxy.dll` only after `atiadlxx.dll`
  fails, and that name is the 32-bit library, so minwine does not provide
  it.

## nvapi64.dll

`nvapi_QueryInterface` returns functions for `Initialize`, `Unload`,
`GetInterfaceVersionString`, `SYS_GetDriverAndBranchVersion`,
`EnumPhysicalGPUs`, `EnumLogicalGPUs`, `GPU_GetFullName`,
`GPU_GetPCIIdentifiers` and `GPU_GetPhysicalFrameBufferSize`. These use
NVAPI's interface ids and status codes (`nvapi.h`,
`nvapi_interface.h`). Any other id returns NULL and is logged once through
minwine's log (D66). DXVK-NVAPI is not pinned; it remains a future option
for the rest of NVAPI.

## Documented, inferred, not observed

- **Documented:**
  - the ADL SDK's structures, codes and the `AdapterInfo` layout;
  - NVAPI's ids, codes and signatures;
  - that each vendor's DLL ships with its driver.
- **Inferred:**
  - the UDID form (`PCI_VEN_...`, without the device instance);
  - `strDriverPath` as the class key's registry path;
  - `iVendorID` 1002 in decimal (the SDK samples' `AMDVENDORID`);
  - the contents of `NvAPI_GetInterfaceVersionString`.
- **Not observed:** no native AMD or NVIDIA run.

## Open, reported to the user

- DXVK 3.2.1 sets `hideNvidiaGpu` unless `DXVK_ENABLE_NVAPI=1`, so on an
  NVIDIA host DXGI reports an AMD vendor id (0x1002). TLOU would then take
  its AMD path while `atiadlxx.dll` is hidden. That is not changed here;
  the user decides.
- Intel IGCL's `ctlCheckDriverVersion`, which `tlou-i.exe` imports, is
  out of scope.
