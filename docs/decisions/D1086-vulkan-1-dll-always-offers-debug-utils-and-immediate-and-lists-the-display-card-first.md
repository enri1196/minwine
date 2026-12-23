# D1086. vulkan-1.dll always offers debug_utils and IMMEDIATE, and lists the display card first (amends D754, D830)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1089, D1090
- **Superseded by:** —

**Decision.** `vulkan-1.dll` answers as a Windows machine does in three places
where the host's Vulkan may not:

1. `VK_EXT_debug_utils` is always an instance extension.
2. `VK_PRESENT_MODE_IMMEDIATE_KHR` is always a mode of a Win32 surface.
3. The display's graphics card is the first physical device.

This is slice 3 of `docs/zink-plan.md`. The rules hold for every program. The
user accepted the plan on 2026-12-23.

## Why

Mesa's Zink calls `vkSetDebugUtilsObjectNameEXT` without asking whether the
extension is there, and takes the first Vulkan device. D754 hid the extension,
so `wglCreateContext` faulted; and on a machine with two graphics cards OpenGL
could run on the one that drives no display.

- **Read, the Khronos loader's source:**
  - it adds `VK_EXT_debug_utils` (version 2) to the instance extensions whatever
    the drivers have, on every platform, and answers the messenger commands only
    for an instance that enabled it;
  - on Windows it orders devices, groups and the devices of a group as DXGI's
    `EnumAdapterByGpuPreference` does with no preference.
- **Documented (Learn):** `EnumAdapters1` lists the adapter with the primary
  display first.
- **Inferred:** that no preference gives the order of `EnumAdapters1`, and that
  every Windows driver offers `IMMEDIATE`.

## 1. debug_utils

- **Names, tags and labels** go to the host when it has the extension. Without
  it they succeed and do nothing.
- **A messenger** is a handle of minwine's own that never fires. Host code never
  calls the program's callback, and `VkDebugUtilsMessengerCreateInfoEXT` stays
  out of the instance's chain, as D754 has it. `vkSubmitDebugUtilsMessageEXT`
  and `vkDestroyDebugUtilsMessengerEXT` do nothing.
- **Difference from Windows:** there `vkSubmitDebugUtilsMessageEXT` calls the
  program's messengers (read, the loader's source), and a layer's or the
  loader's messages reach them. Here a program sees none.
- **Naming a messenger** succeeds without reaching the host, which does not know
  the handle. Every other object handle is the host's own (D754), a Win32
  surface's included.
- **The commands** are answered by the procedure lookups only through an instance
  that enabled the extension.
- **Direct calls:** the six label commands are called directly (D827, D830) when
  the host has them, so D830's item 4 no longer covers labels. Without them the
  gate answers. Names and tags take the gate, which has to look at the object's
  type; programs name objects when they make them, not per frame.
- `VK_EXT_debug_report` and `VK_EXT_debug_marker` stay hidden. The loader offers
  the first on Windows too; no target needs it.

## 2. IMMEDIATE

When the host's surface has no `IMMEDIATE`, `MAILBOX` stands for it, else
`FIFO`. One function decides, `vulkan::win32::effective_present_mode`. The
stand-in is used wherever the registry has a `VkPresentModeKHR`:

| Where | What happens |
|---|---|
| the surface's modes | `IMMEDIATE` added at the end |
| `VkSurfacePresentModeCompatibilityKHR`, `VkLatencySurfaceCapabilitiesNV` | `IMMEDIATE` added where the list has the stand-in |
| `VkSurfacePresentModeKHR` | the host is asked about the stand-in |
| `VkSwapchainCreateInfoKHR`, `VkSwapchainPresentModesCreateInfoKHR` | the host gets the stand-in, once |
| `VkSwapchainPresentModeInfoKHR` | the same, on a swapchain that has a stand-in |

- The host reads copies. The program's structures are never written, and the
  rest of a `pNext` chain stays as it was. Writing the mode back made Zink
  rebuild its swapchain on every frame (observed with the plan's prototype).
- A swapchain asked for with `IMMEDIATE` does not tear on such a host. With
  `FIFO` as the stand-in it also waits for the display.
- A surface minwine did not make, and a host that has the mode, are untouched.

## 3. The display card first

- The card is the device to which D825 gives the display's adapter LUID.
  `vkEnumeratePhysicalDevices` lists it first, `vkEnumeratePhysicalDeviceGroups`
  lists its group first and the card first in it. Everything else keeps the
  host's order.
- A short array gets the start of that order, and `VK_INCOMPLETE`.
- With one device, or when no card is known, the host's order stands. No card is
  known when no device has a DRM node (lavapipe), or when a Vulkan 1.0 instance
  did not enable `VK_KHR_get_physical_device_properties2`.
- **Observed:** here a program that takes the first device ran on the integrated
  GPU before, and now runs on the RX 9070 XT that drives the display.

## Effect on DXVK 3.2.1 and vkd3d-proton 3.2

Read in their sources:

- Both enable debug_utils only when asked (`DXVK_DEBUG`,
  `dxvk.enableDebugUtils`, a capture tool; `VKD3D_CONFIG`).
- At sync interval 0 both take `IMMEDIATE` before `MAILBOX`. Where the host has
  no `IMMEDIATE`, they now name it and get what they took before. Both change
  modes on a live swapchain only between modes the compatibility list has, which
  is why that list has to agree.
- DXVK sorts adapters by type, so the order counts only between cards of one
  type. vkd3d-proton finds its device by LUID, else takes the first.

**Observed** with a throwaway Vulkan layer that hides `IMMEDIATE`, and
`MAILBOX` too: the D3D11 and D3D12 window programs pass before and after, and no
hidden mode reaches the driver. DXVK at interval 0 then reports `IMMEDIATE`
instead of `MAILBOX` or `FIFO`, and the driver gets the mode it got before.

## Cost

No gate call was added to a frame. `vkQueuePresentKHR` takes one more
uncontended read lock. 100,000 presents on RADV, six interleaved runs of each
build: the median call was 4.5 to 4.6 µs before and after on the RX 9070 XT, and
2.3 to 2.4 µs before and after on the integrated GPU. A D3D11 loop of a clear and
`Present(0)`, seven runs each, took 23.2 to 23.5 µs a frame before and 23.2 to
23.9 µs after.

## Not shown

- A host without debug_utils: every Khronos loader has it, so only the unit
  tests cover that path.
- NVIDIA and Intel drivers.
