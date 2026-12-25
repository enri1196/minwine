# D1162. M11: what a 32-bit Vulkan call refuses, and where it differs from a 64-bit one

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

What the converter cannot convert fails the call with the name of the part, and
never reaches the driver. The list is `nt_types::vulkan::x86::UNCONVERTED`, pinned
by a test (`crates/nt-types/tests/data/vulkan-unconverted.txt`, 153 names), and
another test checks that no extension named by the pinned DXVK or by the pinned
Mesa's Zink is on it, but for Zink's Wayland and XCB surfaces, which no Windows
build uses.

| reason | what |
|---|---|
| `Platform` | commands and structures of other platforms' extensions, which no Windows program sees (D754 "Filtering") |
| `Video` | the `VkVideoDecode*` and `VkVideoEncode*` structures that point to `StdVideo` types: those are in `video.xml`, which minwine does not pin |
| `Unmapped` | `VK_NV_external_compute_queue`, whose handle minwine does not map (D763); hidden |
| `Callback` | `vkCreateDebugReportCallbackEXT`; hidden (D754 "Filtering") |
| `WorkGraph` | `VK_AMDX_shader_enqueue`, provisional |

One part of a converted structure is refused as well:
`VkAccelerationStructureGeometryInstancesDataKHR` with `arrayOfPointers` in a
build on the host, whose number of instances only the build ranges say.

## Differences from a 64-bit call

A 64-bit program's structures go to the driver as they are, except where the
engine rewrites them. A 32-bit program's are all read by minwine first, so:

- a chained structure with an `sType` the registry lacks fails the call, where the
  64-bit path leaves it to the driver. Its layout is unknown, and leaving it out
  would change what the program asked for without telling it;
- a bad pointer anywhere in the arguments fails the call as a fault before the
  driver runs, and so does a chain that loops;
- `pNext` has to be valid (or NULL) in output structures too, as the
  specification requires;
- an address from the driver above 4 GiB (`vkMapMemory`) fails the call. Placing
  mapped memory below 4 GiB is the work of what stands behind `next`.

These are minwine's choices for calls that the Vulkan specification calls
invalid; no Windows run was made for them.
