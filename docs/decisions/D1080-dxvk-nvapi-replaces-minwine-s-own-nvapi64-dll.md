# D1080. DXVK-NVAPI replaces minwine's own nvapi64.dll

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** D1170, D1269
- **Superseded by:** —

**Decision.** The `nvapi64.dll` in `System32` is DXVK-NVAPI 0.9.3's,
unmodified, pinned by hash and staged by `cargo xtask nvapi-stage` as DXVK
(D762) and vkd3d-proton (D765) are. minwine's own `nvapi64.dll` (D848) is
removed. The user made the call on 2026-12-23. This amends D847 and D848; it
supersedes neither.

## Context

minwine's DLL had nine of NVAPI's functions and answered them from the display
class keys. Games call many more, among them the Direct3D ones, which need the
D3D11 and D3D12 devices of DXVK and vkd3d-proton. DXVK-NVAPI is written against
those two and has them; it is under the MIT licence, and Proton ships it.

## What changes in D847 and D848

- **D847.** The class key's `DriverVersion` keeps its mapping from the host's
  driver version. What NVAPI answers is no longer minwine's: DXVK-NVAPI takes
  the GPUs, names, ids, memory and driver version from DXVK and the Vulkan
  driver. The mapping back from the class key and the branch form `r565_00` are
  gone with the DLL that used them (`nvidia::version_of_windows`,
  `nvidia::branch`).
- **D848.** The section on `nvapi64.dll` no longer applies, nor its base:
  `0x3FF8_3B00_0000` stays unused. `atiadlxx.dll` and the hiding rule stand:
  `nvapi64.dll` is in `System32` only with an NVIDIA card under NVIDIA's own
  driver, and NVK (nouveau) stays without it, which the user confirmed.
- **D845, D856, D1021 and D1062** hold as they are. The class keys, gdi32's
  D3DKMT answers and `DXVK_ENABLE_NVAPI=1` do not depend on whose
  `nvapi64.dll` it is.

## Differences a program can see

- The branch string is DXVK-NVAPI's own: `r61683_v0.9.3` was observed with a
  test card, where NVIDIA's driver would say `r615_00` (inferred, D847).
- A `DriverVersion` override below
  `HKLM\SOFTWARE\minwine\DisplayDriver\VEN_10DE` (D846) no longer changes what
  NVAPI reports. DXVK-NVAPI's `DXVK_NVAPI_DRIVER_VERSION` does.
- `NvAPI_Initialize` fails with `NVAPI_NVIDIA_DEVICE_NOT_FOUND` when DXVK
  reports no NVIDIA adapter, instead of answering from the class keys.

## Observed, inferred, not tested

- **Observed** on an AMD card, with a test card in `MINWINE_TEST_GPUS` and
  DXVK-NVAPI's own overrides: the DLL loads, initialises, and serves D3D11 and
  D3D12 devices, and the process exits cleanly (with D1079).
- **Not tested:** no NVIDIA card has been available. Nothing here says that a
  game's NVAPI features work on one.

## Consequences

- `compat-tool install` checks the DLLs of all three staged components against
  their pinned hashes, so an `nvapi64.dll` of an older minwine build left in
  `target/guest/system32` is refused rather than installed.
- The package ships the DLL and its licence in `guest/licenses/dxvk-nvapi/`.
- The conformance case `m11_gpu_driver` checks that the DLL loads and that
  `NvAPI_Initialize` answers a documented status. It no longer compares NVAPI
  with the invented card, which only the class keys know.

## Rules out

- Setting `DXVK_NVAPI_ALLOW_OTHER_DRIVERS` for users: it makes DXVK-NVAPI
  accept cards that are not NVIDIA's, and is for tests only.
- Patching DXVK-NVAPI, or keeping minwine's DLL beside it.
- `nvofapi64.dll` (optical flow) for now. The archive has it; it is not
  staged until DLSS is worked on.
