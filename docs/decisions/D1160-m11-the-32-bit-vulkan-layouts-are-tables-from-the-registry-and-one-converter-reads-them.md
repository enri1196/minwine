# D1160. M11: the 32-bit Vulkan layouts are tables from the registry, and one converter reads them

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1164
- **Superseded by:** —

`cargo xtask vk-gen` writes a second file from the pinned `vk.xml`
(`crates/nt-types/src/vulkan/layouts.rs`): for each structure, union and command
argument that differs between 32-bit Windows and x86-64, its offsets in both and
the kind of difference. One interpreter over those tables
(`crates/vulkan/src/x86/convert.rs`) converts every command. There is no
generated conversion function per structure, and no hand-written copy of an
offset.

## The layouts

- A 64-bit integer, a device address and a non-dispatchable handle take 8 bytes
  on an 8-byte boundary in both. A pointer, a `size_t`, a Win32 handle and a
  dispatchable handle take 4 bytes on x86.
- Bit-fields follow Microsoft's rule: a new unit when the type's size changes or
  the bits do not fit.
- A structure that has one layout is not in the tables, and a pointer to it
  passes as it is. So do the data of an update template and what push
  descriptors read through one: the image and buffer infos and the 64-bit handles
  in them are the same in both. The template itself has a `size_t` offset and
  stride and is converted.
- `cargo xtask vk-gen --compile <include dir>` asks clang for i686 and x86-64
  Windows for the sizes and offsets of all 1327 structures. Its answer is
  committed (`crates/nt-types/tests/data/vulkan-layouts.txt`), the headers are
  not, and a test compares the tables with it.

## The conversion

- The driver gets copies in scratch buffers. After the call only the bytes that
  the driver changed are written back, member by member, so a value it left alone
  stays the program's. A pointer that the program supplied is never written.
- A Win32 handle is sign-extended on the way in and truncated on the way out, as
  elsewhere in WoW64.
- The memory that `next` receives covers the program's addresses and the scratch
  buffers, for writes too.
- A command whose arguments are the same in both but for its first handle takes a
  short path without an allocation: `nt_types::vulkan::x86::passes(index)`, a
  `const fn`, says which. In a release build on the development machine, with a
  fake driver and handle table, `vkCmdDraw` cost 6 ns there, and
  `vkCmdPipelineBarrier2` through the converter 130 ns with one image barrier and
  380 ns with eight.

## By hand

The registry has no attribute for these, so the generator or the converter names
them:

- the pointers of `VkGraphicsPipelineCreateInfo` and `VkCommandBufferBeginInfo`
  that may be invalid when they are ignored: one that cannot be read becomes NULL;
- `VkDeviceOrHostAddressKHR`: a device address, or a pointer in the commands that
  build on the host (`vkGetAccelerationStructureBuildSizesKHR` says which in an
  argument);
- `VkLayerSettingEXT`, whose `pValues` is an array of strings for one type;
- `vkGetShaderInfoAMD`, whose statistics have a `size_t` behind a `void*` and
  whose size the program has to see as 32-bit;
- `SECURITY_ATTRIBUTES`, from `minwinbase.h`.

## Ruled out

- Generated code per structure: about 1300 functions in each direction for the
  same result, and none of it testable apart from the rest.
- Conversion in the 32-bit `vulkan-1.dll` (D1155).
