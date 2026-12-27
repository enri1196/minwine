# D825. Monitors are Plug and Play devices with the host's EDID, and the display card's Vulkan device reports the adapter LUID (amends D342, D754, D764, D800)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D942, D1359
- **Superseded by:** —

**Decision.** DXVK 3.2.1 could not tie minwine's monitors to its adapter,
find their EDIDs or see their refresh rates. Its log said so:

```
warn:  DXGI: Found monitors not associated with any adapter, using fallback
err:   getMonitorEdid: Failed to get monitor device path.
err:   DXGI: Failed to parse display metadata + colorimetry info, using blank.
```

minwine now answers as Windows does, from the host's DRM devices
(`/sys/class/drm`, read-only):

1. **Each monitor is a device.** A compositor output is matched to a
   connected DRM connector: by the connector's name in the output's name,
   else by the EDID's monitor name. A matched monitor has:
   - its EDID's PnP ids, in `DISPLAYCONFIG_TARGET_DEVICE_NAME`
     (`edidIdsValid`);
   - the EDID's monitor name as its friendly name
     (`friendlyNameFromEdid`);
   - a device instance id, `DISPLAY\<model>\<instance>`, and its
     `GUID_DEVINTERFACE_MONITOR` device path, in
     `monitorDevicePath` and in `EnumDisplayDevices`' `DeviceID`
     (with `EDD_GET_DEVICE_INTERFACE_NAME`);
   - an output technology from the connector (DisplayPort, HDMI, ...).
2. **setupapi lists them.** A set of monitor interfaces, of the monitor
   setup class or of all classes holds the monitors. Its interfaces'
   detail is the device path, and `SetupDiOpenDevRegKey(DIREG_DEV)` opens
   the device's `Device Parameters` key.
3. **The EDID is a registry value in memory only.** The NT layer serves
   `...\Enum\<instance id>\Device Parameters` with one value, `EDID`, the
   host's bytes. It is read-only, never written to the prefix, and never
   logged: an EDID can carry the monitor's serial number. The guest reads
   it as it would on Windows.
4. **EnumDisplaySettings lists the EDID's refresh rates.** Each rate the
   monitor lists for its native size is listed for the native size and
   for every usual size, and the EDID's other timings at their own rates
   (D342 listed the native rate only). The current mode stays the
   output's.
5. **The display card's Vulkan device has the adapter LUID.** On Windows
   the Vulkan driver reports its adapter's LUID (`deviceLUIDValid`); a
   Linux driver reports none, so DXVK made up its own and matched no
   `QueryDisplayConfig` path. minwine's `vulkan-1.dll` now writes the
   card's LUID into `VkPhysicalDeviceIDProperties` and
   `VkPhysicalDeviceVulkan11Properties` when the host left it invalid. It
   finds the card through `VK_EXT_physical_device_drm`'s primary node.
   The display card (the one driving the primary monitor, else the boot
   VGA card) has `ADAPTER_LUID`; any other card has the next LUIDs.
   gdi32's `D3DKMTOpenAdapterFromLuid` opens them all.

The layouts and numbers are in docs/abi.md, "Monitor devices and
adapter LUIDs (D825)".

## Windows' documented behaviour (Learn) and what is inferred

- **Documented:**
  - `DISPLAYCONFIG_TARGET_DEVICE_NAME` holds the EDID's manufacturer and
    product ids, the friendly name taken from the EDID and the monitor's
    device path;
  - `connectorInstance` counts from 1 only when several targets share an
    output technology, else is 0;
  - `EDD_GET_DEVICE_INTERFACE_NAME` returns the `GUID_DEVINTERFACE_MONITOR`
    interface name, which SetupAPI takes;
  - `SetupDiOpenDevRegKey` with `DIREG_DEV` opens the hardware key.
- **Inferred (published device listings, not a native run here):**
  - the `EDID` value's place, `Enum\DISPLAY\<model>\<instance>\Device
    Parameters`;
  - the instance id's form (Windows' is its bus driver's; minwine's is
    `4&<card's PCI ids>&0&UID<4352 + connector index>`);
  - `edidManufactureId` as the EDID's bytes 8 and 9 read little-endian;
  - the `monitor.inf` properties ("Generic PnP Monitor",
    `MONITOR\<model>`, `*PNP09FF`, "(Standard monitor types)");
  - `Default_Monitor` for an output without an EDID;
  - the refresh rates' rounding to whole hertz in `dmDisplayFrequency`;
  - the GPU-scaled usual sizes listed at the native rates.
- **Not observed:** the GitHub runner's single virtual monitor would only
  show the shape, and its values may not be copied (no VM values). The
  `m10_dxvk_imports` probe prints the target name and the interfaces on
  any machine it runs on.

## The refresh rate warning

`Presenter: Unable to determine display refresh rate` is not answered by
a Windows API: DXVK asks the host driver's `VK_EXT_present_timing` for
the swapchain's refresh duration, which RADV's Wayland WSI only knows
after the compositor's first presentation feedback. DXVK then logs the
rate it learnt (`Reported refresh rate: 59.9 Hz` in the user's log). It
stays.

## Rules out

- **Synthesizing EDIDs** for outputs without one, or copying a VM's
  values (D764's "fake monitor device paths or EDIDs" stands for those).
- **Writing the EDID to the prefix's registry** (D304 journals even
  volatile keys to disk).
- **Answering refresh rates the monitor does not list.**

## Amends

- **D342:** EnumDisplaySettings' rates (rule 4).
- **D754:** the LUID is no longer passed through when the host's is
  invalid (rule 5).
- **D764:** "Vulkan's `deviceLUIDValid` synthesized" was ruled out as not
  needed for rendering; it is needed to tie monitors to the adapter.
  Monitors now have device paths that setupapi finds.
- **D800:** the empty device sets. Listing monitors hands the guest the
  host's monitor ids and EDIDs, as Windows does; the user asked for it
  (2026-12-11), with the EDID kept in memory.
