# D1161. M11: a 32-bit program's dispatchable handles belong to a parent and are forgotten before the driver frees them

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1164
- **Superseded by:** —

A 32-bit program gets a 32-bit value for each dispatchable handle, from a table
behind the trait `vulkan::x86::Handles`. Each entry has a parent: a physical
device its instance, a device its physical device, a queue and a command pool
their device, a command buffer its command pool. Forgetting an entry forgets all
that descend from it.

- The converter forgets a handle **before** the call that destroys it. The driver
  may give the same address to another thread's object as soon as it is free, and
  a later removal would take the new entry (the order D761 fixed for the engine).
- It asks for a value **after** the call that made the handle, and the same handle
  keeps its value until it is forgotten: `vkGetDeviceQueue` returns the same
  number each time.
- A command pool is not dispatchable, but destroying it frees its command buffers
  without naming them. It has an entry of the kind `Dispatch::Global`, whose value
  nobody uses.
- When the table has no value left, the converter destroys what the driver just
  made (`vkDestroyInstance`, `vkDestroyDevice`, `vkFreeCommandBuffers`) and
  answers `VK_ERROR_OUT_OF_HOST_MEMORY`. A physical device or queue has nothing to
  undo; a command that cannot answer a `VkResult` fails the call.
- Handles inside other data follow the same table: arrays,
  `VkPhysicalDeviceGroupProperties`, and the 64-bit `objectHandle` of the debug
  and private-data commands, by its object type.

The main session agreed to the parents and the pool convention on 2026-12-24.
