# D845. M11: one display driver identity, the display class keys served in memory

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1062
- **Superseded by:** —

minwine describes the host's graphics cards as a Windows display driver
would, in one place: each card with a driver identity (D848) gets a display
class key,
`HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\NNNN`,
which the NT layer serves in memory, read-only, beside the monitors' device
keys (D825). Nothing is written to the prefix. The guest `atiadlxx.dll` and
`nvapi64.dll` read these keys and nothing else, so the registry, ADL and
NVAPI give one answer.

## Context

The Last of Us Part I's AMD GPU Services 6.1 (`amd_ags_x64.dll`) needs
`atiadlxx.dll`; NVIDIA hosts lack `nvapi64.dll`. On bare-metal Windows both
DLLs answer from the installed driver, whose identity is also in the class
key. minwine had no such identity anywhere.

## The decision

- **Where it lives.** The vendor-specific part (value names, the AMD
  release, the NVIDIA version mapping, which DLL belongs to which vendor)
  is in a new internal crate, `crates/gpu-driver` (no_std, an `alloc`
  feature; no external dependency). The host's cards are read read-only by
  `crates/platform/src/gpu.rs` from sysfs (`/sys/class/drm/cardN/device`:
  ids, class, PCI address, bound driver, `boot_vga`, amdgpu's
  `mem_info_vram_total`), libdrm's `amdgpu.ids` for AMD names, and
  `/sys/module/nvidia/version` or `/proc/driver/nvidia/version` (D226: no
  probe changes the host). The runtime (`display_devices::set_up`) builds
  the keys and hands them to the NT layer through the generic
  `NtLayer::set_device_keys`; the NT layer and runtime hold no vendor
  logic (in the spirit of D837). Guest DLLs share a reader,
  `guest-dlls/display-class`.
- **Numbering.** `0000` upwards in the order of the adapters' LUIDs (D825),
  so the card that drives the display (`boot_vga`) is `0000`.
- **Values.** Documented for a display driver's class key (Learn,
  "Registering a Display Miniport Driver"; display INF `AddReg`):
  `DriverDesc`, `ProviderName`, `DriverVersion`, `MatchingDeviceId`,
  `HardwareInformation.qwMemorySize` (REG_QWORD, only when the host knows
  the size) and `HardwareInformation.AdapterString` (REG_BINARY UTF-16).
  minwine's copies of the device's own properties, which Windows keeps on
  the `Enum\PCI\...` key, not the class key: `HardwareID` (REG_MULTI_SZ:
  with `SUBSYS` and `REV`, with `SUBSYS`, with `CC_xxxxxx`, with `CC_xxxx`)
  and `LocationInformation` ("PCI bus B, device D, function F").
- **Read-only.** A write or a create under a class key is
  `STATUS_ACCESS_DENIED`, as for the monitors' keys.
- **Tests.** `MINWINE_TEST_GPUS` names a text file that replaces the host's
  cards (as `MINWINE_TEST_GAMEPADS` does for pads; format in
  `platform::gpu::parse_test_file`). Cases `m11_gpu_driver` and
  `m11_gpu_driver_absent` use it.

## Documented, inferred, not observed

- **Documented:** the class GUID, the key path, the six driver values and
  their types.
- **Inferred:** `MatchingDeviceId` in lowercase
  (`pci\ven_1002&dev_7550`); `HardwareInformation.AdapterString` without a
  terminating NUL; the fallback `DriverDesc` names; the order of the
  class keys (Windows numbers them in installation order, which minwine
  cannot know; LUID order is minwine's choice).
- **Not observed:** no native run read a class key. GitHub's Windows
  runners have no AMD or NVIDIA GPU.

## Consequences and what this rules out

- The parent class key is not enumerable; only direct opens of `NNNN`
  work. Enumeration is follow-up work if a program needs it.
- `EnumDisplayDevices` still names the adapter "minwine Wayland display"
  with an empty `DeviceID`; aligning it with the class key is follow-up
  work.
- No vendor code goes into the NT layer or the runtime; a prefix
  override (D846) changes values without code.
