# D1179. M11 32-bit games: imported device memory has no sparse resources

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Where a 32-bit program's device memory would be imported from its own pages (D1167,
the second way), the program is offered nothing of sparse memory and gets none.
Placed memory keeps what the driver has. This amends D1167, which said nothing about
sparse memory; it also changes three details of it, below.

## Why

llvmpipe is the driver with the second way only. It binds sparse memory by mapping
the memory object's file descriptor again, and for imported pages that descriptor is
0: the writes are lost, or go to the file that is standard input
(`docs/m11-evidence/llvmpipe-sparse-import/README.md`). It reports every call as a
success, so nothing shows the program that its memory is not used. Any other driver
that comes to the second way is treated alike, as minwine cannot tell which have the
fault.

## What the program sees there

`crates/vulkan/src/low_memory/sparse.rs`, for a physical device whose way would be
the second:

- the features `sparseBinding` to `sparseResidencyAliased` are 0, from
  `vkGetPhysicalDeviceFeatures` and `vkGetPhysicalDeviceFeatures2`, and so are the
  sparse ones of the 64-bit image atomics, the two float atomics and the extended
  sparse address space structures;
- no queue family has `VK_QUEUE_SPARSE_BINDING_BIT`;
- the sparse image format queries give no format, and
  `vkGetPhysicalDeviceImageFormatProperties` and its second form are
  `VK_ERROR_FORMAT_NOT_SUPPORTED` for a sparse image;
- `vkCreateDevice` with one of those features is `VK_ERROR_FEATURE_NOT_PRESENT`,
  logged once;
- `vkCreateBuffer` and `vkCreateImage` with a sparse flag, which is invalid without
  the feature, are `VK_ERROR_UNKNOWN`, logged once: the driver would take them, and
  their binds would reach descriptor 0.

Left as the driver gives them: `shaderResourceResidency`, which is about shaders,
and properties such as `sparseAddressSpaceSize`, `sparseProperties`,
`image2DViewOf3DSparse` and `sparseDescriptorHeaps`, which mean nothing without the
features.

Each of these queries picks the way anew, from the extensions and properties. It is
not remembered: the queries are rare, and a physical device's handle can come again
with another instance.

## Details of D1167

- The size of an allocation with `VkExportMemoryAllocateInfo` is no longer rounded
  up. The program imports an opaque handle with the size it knows, and the two must
  be equal. As with a dedicated allocation, the range of its map is still whole pages.
- When `vkUnmapMemory2` cannot leave the range reserved, the memory is still mapped.
  It is then unmapped with `vkUnmapMemory`, which cannot fail, before the range goes
  back to the process.
- A map whose address cannot be written to the program's `ppData` is undone on every
  way.

## Ruled out

- Offering sparse memory with memory the driver allocates itself: llvmpipe can map
  that only above 4 GiB, and a program may map any host-visible memory it binds.
- Checking for llvmpipe by name: the next driver with only the second way may bind in
  the same way, and a program that finds no sparse memory uses none.
