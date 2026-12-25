# D1168. M11 32-bit games: a map costs its whole object, and video is not offered

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Two limits of Vulkan for 32-bit programs:

1. A placed map (D1167) keeps taking the whole object's size from the program's
   address space where the driver has no `memoryMapRangePlaced`, however little of
   it the program maps. What that costs is measured below, and so is a way to do
   better, which is not built.
2. A 32-bit program is not offered the extensions whose structures have no
   conversion: `VK_KHR_video_*` and `VK_VALVE_video_encode_rgb_conversion`. This
   amends the filtering of D754 for these programs.

## Maps of a part of a large object

Measured with a 32-bit program that maps 64 KiB of objects of 64, 128 and 256 MiB,
on the RX 9070 XT (RADV, placed maps) and on llvmpipe (imported memory).

| | RADV | llvmpipe |
|---|---|---|
| address space of an allocation | none | the object's size |
| of a 64 KiB map | the object's size | none |
| after `vkUnmapMemory` | all of the map's given back | - |
| after `vkFreeMemory` | nothing lost | all given back |

So the space does come back at `vkUnmapMemory`. While mapped, it is gone:

- With 64 KiB of each object mapped at the same time, `vkMapMemory` is
  `VK_ERROR_MEMORY_MAP_FAILED` at the 31st object of 64 MiB, the 15th of 128 MiB or
  the 7th of 256 MiB in a program with 2 GiB, and at the 63rd, 31st or 15th in a
  large-address-aware one with 4 GiB.
- One such map also fails when no free range is as large as the object: it did with
  50 MiB free whose largest range was 27 MiB (for 64 MiB), and with 434 MiB free
  whose largest was 200 MiB (for 256 MiB).
- On llvmpipe the allocation fails instead, at the 30th, 14th and 6th object (62nd,
  30th and 14th with 4 GiB).

Whether Windows succeeds there is not known: no Windows run shows whether its
drivers map the range asked for or the whole object.

### What would do better

Map the whole object at a high address with a placed map, then move only the pages
the program asked for to a low range with `mremap(MREMAP_MAYMOVE | MREMAP_FIXED)`.
A native probe did this on both GPUs of this machine, for every host-visible and
coherent memory type: the moved pages read and write the object, and
`vkUnmapMemory2` with `VK_MEMORY_UNMAP_RESERVE_BIT_EXT` succeeds afterwards. This
corrects the last point of D1167's "Ruled out", for these mappings.

It needs care: `MREMAP_DONTUNMAP` is `EINVAL` on them, so the move leaves a hole in
the high range, which another thread's `mmap` can take before it is filled again.
The unmap would then remove that other mapping. It also relies on the driver not
touching its mapping by address, which RADV may do for some objects. It is worth
building when a game fails with `VK_ERROR_MEMORY_MAP_FAILED`.

## Extensions without a conversion

- The rule is `vulkan::extensions::converted`: an extension that brings a structure
  the generated list (`nt_types::vulkan::x86::UNCONVERTED`, D1160) refuses for
  `Video` or `WorkGraph` is not offered, nor is any other `_video_` extension. The
  list's other reasons belong to extensions no Windows program is offered (a test
  checks that nothing on the list is).
- Not offered means: `vkEnumerateDeviceExtensionProperties` leaves it out, its
  commands are NULL from `vkGetInstanceProcAddr` and `vkGetDeviceProcAddr`, and
  enabling it is `VK_ERROR_EXTENSION_NOT_PRESENT`.
- The extensions of video that would convert (`VK_KHR_video_queue`,
  `VK_KHR_video_decode_queue` and the like) do nothing without a codec's, so they
  are hidden with them.
- Queue families keep the video bits of their `queueFlags`. A program can do
  nothing with them without the extensions, and a family that has only these bits
  would be left with none.

64-bit programs see what they saw before.
