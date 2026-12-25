# D1164. M11: 32-bit Vulkan pools belong to their device, and a required pipeline state that cannot be read fails (amends D1160, D1161)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Two corrections after a review of the converter on 2026-12-24.

## Command pools

The entry of a command pool in the handle table (D1161) is keyed by a number made
from the device and the pool's handle, no longer by the handle alone. Two devices
may give their pools the same 64-bit value, and destroying one pool then forgot
the other's command buffers.

The number is a 64-bit mix of both with its top bit set
(`vulkan::x86::pool_key`). It is computed, so the converter keeps no state of its
own and the `Handles` trait stays as it is: `pool` was always a number the table
only compares. The top bit keeps it apart from the addresses of the driver's
objects. Two pools could still get the same number, with a chance of about one in
2^63 for a pair.

## Pointers that may be ignored

D1160 made any state of a graphics pipeline that could not be read NULL. Now each
pointer follows the specification's own rule for it. An ignored one is NULL for
the driver and is not read. One that is not ignored has to be readable, or the
call fails.

| pointer | ignored |
|---|---|
| `pVertexInputState` | with a mesh shader, or when vertex input is dynamic |
| `pInputAssemblyState` | with a mesh shader |
| `pTessellationState` | without a tessellation shader |
| `pViewportState`, `pMultisampleState` | when rasterization is off and not dynamic |
| `pRasterizationState` | never |
| `pDepthStencilState`, `pColorBlendState` | when rasterization is off and not dynamic |
| the shader group's two states (`VK_NV_device_generated_commands`) | by the first and third rule, for the group's stages |
| `pShadingRatePalettes` | when the palettes are dynamic |

Each state is also ignored when the pipeline does not make its part itself: the
parts are those of `VkGraphicsPipelineLibraryCreateInfoEXT`, none for a library or
a linked pipeline without that structure, and else all.

Four cases cannot be decided from the call. A pointer there that cannot be read,
or that has another `sType` than it should, is still taken for an ignored one:

- the depth and stencil state and the color blend state, which are ignored too
  when the subpass has no such attachment;
- `VkCommandBufferBeginInfo::pInheritanceInfo`, which is ignored for a primary
  command buffer;
- `pShadingRatePalettes` when the shading rate image is off, as that may be
  dynamic.

Where the specification says that a state "can be NULL" because all of it is
dynamic, a pointer that is not NULL has to be good.

The members with such rules are those the registry marks `noautovalidity`; the
generator takes the mark from there, not from a list. One without a rule in the
converter is required.
