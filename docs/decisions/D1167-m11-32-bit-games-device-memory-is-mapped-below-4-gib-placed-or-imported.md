# D1167. M11 32-bit games: device memory is mapped below 4 GiB, placed or imported

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1168, D1179
- **Superseded by:** —

In a 32-bit process `vkMapMemory` answers an address below the program's limit
(D1124). `crates/vulkan/src/low_memory.rs` picks how when the program creates a
device, and adds the extensions it needs to the program's own:

1. **Placed**, with `VK_EXT_map_memory_placed` and its feature `memoryMapPlaced`:
   the memory is mapped with `vkMapMemory2` over a range taken from the process
   for the mapping. `vkUnmapMemory`, `vkFreeMemory` and `vkDestroyDevice` give the
   range back.
2. **Imported**, with `VK_EXT_external_memory_host` (llvmpipe has only this one):
   host-visible memory is allocated by importing pages of the process, which stay
   the memory object's until it is freed. Its map is an address in them.
3. With neither, `vkCreateDevice` is `VK_ERROR_INITIALIZATION_FAILED` and the log
   says why.

## Ranges

They are the VA manager's own allocations (`crates/runtime/src/vulkan/x86.rs`), so
nothing else is placed there, and a program that asks for the address gets
`STATUS_CONFLICTING_ADDRESSES`. `VirtualQuery` says `MEM_MAPPED`, committed,
`PAGE_READWRITE`; `VirtualFree` and `UnmapViewOfFile` refuse it. No Windows run has
shown what a driver's mapping looks like there: this is inferred.

When no range is left, a map is `VK_ERROR_MEMORY_MAP_FAILED` and an imported
allocation is `VK_ERROR_OUT_OF_HOST_MEMORY`, logged once.

## Offsets and sizes of a placed map

Vulkan has rules for a placed map that a program does not know of.

- Without `memoryMapRangePlaced` the offset must be 0 and the size all of the
  memory (VUID-VkMemoryMapInfo-flags-09571 and 09572). RADV on both of this
  machine's GPUs has no such feature, so there the whole object is mapped and the
  program gets the range's base plus its offset. A mapped object costs its whole
  size in address space.
- With it, the offset is rounded down and the end up to
  `minPlacedMemoryMapAlignment` (09573, 09574), and the program gets the address
  of its own offset.
- A map of the whole size needs an object whose size is a multiple of that
  alignment (09651). `vkAllocateMemory` rounds up the size of host-visible memory,
  except a dedicated allocation's and an import's, whose sizes are fixed.
- With `memoryUnmapReserve` the unmap leaves the range reserved until the process
  has it back. Without it, the range is unmapped in between; the VA manager still
  counts it as taken.

A program that places memory itself (`VK_MEMORY_MAP_PLACED_BIT_EXT`) keeps doing so.

## What the program sees

- The extensions enabled for it are not reported to it, and
  `vkGetDeviceProcAddr` answers NULL for their commands unless it enabled them.
- If the program passes a `VkPhysicalDeviceMapMemoryPlacedFeaturesEXT` itself, the
  features are turned on in the converted copy: a chain may hold one of each.
- An instance of Vulkan 1.0 gets `VK_KHR_get_physical_device_properties2` and
  `VK_KHR_external_memory_capabilities` when the host has them. Their commands are
  not hidden from `vkGetInstanceProcAddr`.
- With imported memory every buffer, and every image that starts undefined, is
  created with `VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT`, unless the
  program gave handle types of its own (VUID-VkBindBufferMemoryInfo-memory-02985,
  VUID-VkBindImageMemoryInfo-memory-02989). Every memory type of llvmpipe is
  host-visible, so there all device memory is in the program's 2 or 4 GiB.
- Memory exported to another API (`VkExportMemoryAllocateInfo`) cannot be imported
  from pages too. With imported memory its map fails, and the log says so.

## Ruled out

- Copying between a high mapping and a low shadow: a persistent, coherent mapping
  has no moment at which to copy.
- Moving an existing mapping with `mremap`: a driver's mapping need not be one the
  kernel moves, and the driver keeps the old address.
