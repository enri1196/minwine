# D1163. M11: a 32-bit program's Vulkan commands are never deferred

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A 32-bit program's command that names a `VkDeferredOperationKHR` reaches the
driver without it, so the work is done in the call. When the program named one
and the driver answers `VK_SUCCESS`, the program gets
`VK_OPERATION_NOT_DEFERRED_KHR`. Any other result stays as it is.

## Why

The specification lets the driver read a deferred command's parameters "at any
time until the deferred operation enters the complete state". The converted
structures are in scratch memory that ends with the call, so
`vkDeferredOperationJoinKHR` would read freed memory. Keeping the memory until
the operation completes would need a table of operations and a watch on each
command that completes one. Not deferring needs neither, and the specification
allows it: an implementation may choose "not to defer any of the requested
operations".

## Consequences

- The program's operation is a real one of the driver's that no command was ever
  deferred on. "A deferred operation is created complete with an initial result
  value of VK_SUCCESS", so joining it, asking for its result and for its
  concurrency go to the driver as they are and need nothing here.
- The program cannot spread such work over its own threads: it takes longer, on
  the thread that asked for it.
- The generator finds the commands in the registry: every one with a
  `VkDeferredOperationKHR` by value that is not a command of
  `VK_KHR_deferred_host_operations` itself. It fails if a command that may answer
  `VK_OPERATION_DEFERRED_KHR` has no such parameter. There are ten today,
  `vkCreateDataGraphPipelinesARM` among them, whose result codes in the registry
  leave the deferred ones out.

64-bit programs are not affected: their structures are their own.
