# D1166. M11 32-bit games: the values of dispatchable Vulkan handles in a 32-bit program

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A 32-bit program gets a value of minwine's for each `VkInstance`,
`VkPhysicalDevice`, `VkDevice`, `VkQueue` and `VkCommandBuffer`, because the
driver's are addresses above 4 GiB. The values come from one table for the process
(`crates/vulkan/src/handles32.rs`). Every other Vulkan handle is 64 bits wide in
both layouts and passes unchanged.

## The value

`generation << 24 | (slot + 1) << 3`, with a generation from 1 to 0x7E. So a value
is never 0, is a multiple of 8, stays below 2 GiB (a program that sign-extends it
gets the same number) and is not a small number. This looks like a pointer to a
program that checks one; that a program does is inferred.

- A lookup takes no lock. It reads the slot's tag, its handle and the tag again,
  and gives nothing when the tag is not the value or not of the kind asked for.
  Every `vkCmd*` call makes one.
- A freed slot waits until 1024 others were freed after it, and then has the next
  generation. A stale value is therefore refused until the slot has been through
  126 lives.

## The tree

An entry is found by its kind and handle and knows its parent: command buffer,
command pool, device, physical device, instance; a queue's parent is its device.
Forgetting one forgets all that came from it. A command pool is a node only: it is
a 64-bit handle in the program, so it has no value and takes no slot.

An entry leaves the table before the driver frees the object and is made after the
driver created one (D761's order), so an address the driver hands out again on
another thread never gets an old value or parent.
