# D938. Vulkan's Win32 external handles over the host's file descriptors, as shared GPU objects in the handle table (amends D754)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1661
- **Superseded by:** —

`vulkan-1.dll` offers `VK_KHR_external_memory_win32`,
`VK_KHR_external_semaphore_win32` and `VK_KHR_external_fence_win32` on a
device whose host driver has `VK_KHR_external_memory_fd`,
`VK_KHR_external_semaphore_fd` or `VK_KHR_external_fence_fd`, and serves
them over it. Every Win32 handle type that a Windows driver shares through
one payload is the host's `OPAQUE_FD`. An NT handle is a new handle-table
object, a shared GPU object that owns the host descriptor; a KMT handle is
a per-process value. D754 hid every platform extension and every fd
extension. This decision serves the three Win32 ones; the fd ones, dma-buf,
`SYNC_FD` and `VK_EXT_full_screen_exclusive` stay hidden.

## Why

vkd3d-proton 3.2's `d3d12core.dll` crashed at `d3d12core+0xD7026`, a call
through a NULL `vkGetMemoryWin32HandleKHR`. The disassembly shows the
following (observed; the meaning of each field is inferred):

- **The allocation function** (near `0x36840`) handles heaps with the
  shared flag (bit 0).
  - Without an import handle (0 or -1) it chains
    `VkExportMemoryAllocateInfo` with `OPAQUE_WIN32`.
  - With one it chains `VkImportMemoryWin32HandleInfoKHR`, whose type is
    `OPAQUE_WIN32_KMT` when the handle has bit 30 or 31 set, else
    `OPAQUE_WIN32`.
- **The function at `0xD6F30`** then calls `vkGetMemoryWin32HandleKHR`
  with `OPAQUE_WIN32`. Before the call it checks only a device field at
  `+0x2870`, inferred to be the D3DKMT device handle from
  `D3DKMTCreateDevice`, which minwine's gdi32 gives.
- **The function at `0xD6E50`** does the same for
  `vkGetSemaphoreWin32HandleKHR` with `D3D12_FENCE`, then calls
  `D3DKMTOpenSyncObjectFromNtHandle` and `CloseHandle`.

**vkd3d-proton does not check whether the Vulkan extension is enabled.**
The D3DKMT device gates the call, and the procedure address it loaded is
NULL. Its import strings name `VK_KHR_external_memory_win32`,
`VK_KHR_external_semaphore_win32` and the four commands of those
extensions, but not `VK_KHR_external_fence_win32`. DXVK uses the same
memory and semaphore commands for D3D11 shared resources and fences.

## The rules

**Offering.** Each Win32 extension is listed after the host's visible
extensions, with spec version 1 (the registry's), when the host lists its
fd counterpart. `vkCreateDevice` enables the fd extension in its place. A
guest that names an fd extension gets `VK_ERROR_EXTENSION_NOT_PRESENT`,
as before. The commands of the Win32 extensions have their own route
(`Route::Win32Handles`). `vkGet{Instance,Device}ProcAddr` answers them
when the host answers the fd command they stand on.

**Handle-type mapping** (`vulkan::external::Class`). Wine's mapping was
read for behaviour from Proton 9's `winevulkan`.

- **Memory.** `OPAQUE_WIN32`, `OPAQUE_WIN32_KMT`, `D3D11_TEXTURE`,
  `D3D11_TEXTURE_KMT`, `D3D12_HEAP` and `D3D12_RESOURCE` map to
  `OPAQUE_FD`; `HOST_ALLOCATION` and `HOST_MAPPED_FOREIGN_MEMORY` pass
  through. Proton serves only the first four over the fd and refuses
  imports of the D3D12 types. minwine serves the D3D12 types too: they
  name the same payload, and vkd3d-proton's heaps and resources are
  shared through them (inferred from the specification's description of
  the types, which says they are opaque handles to the same allocation).
- **Semaphores.** `OPAQUE_WIN32`, `OPAQUE_WIN32_KMT` and `D3D12_FENCE` map
  to `OPAQUE_FD`.
- **Fences.** `OPAQUE_WIN32` and `OPAQUE_WIN32_KMT` map to `OPAQUE_FD`.
- **Answers.** In properties answers, `OPAQUE_FD` stands for every type
  served over it, and any other host-only type is dropped.
- **Unoffered types.** A type the guest was not offered gets zero
  properties, or `VK_ERROR_FORMAT_NOT_SUPPORTED` for an image format
  (doc: the specification's answer for an unsupported type).

**Rewritten structures.**

- The handle types are rewritten in:
  - `VkExportMemoryAllocateInfo`;
  - `VkExternalMemory{Buffer,Image}CreateInfo`, also inside
    `VkDevice{Buffer,Image}MemoryRequirements`;
  - `VkExport{Semaphore,Fence}CreateInfo`;
  - `VkPhysicalDeviceExternal{Buffer,Semaphore,Fence}Info`;
  - `VkPhysicalDeviceExternalImageFormatInfo`.
- `VkExport*Win32HandleInfoKHR` is recorded and taken out of the chain.
- `VkImportMemoryWin32HandleInfoKHR` becomes `VkImportMemoryFdInfoKHR`
  with a copy of the object's descriptor. On failure the engine closes the
  copy; on success the driver owns it (doc).
- `VkD3D12FenceSubmitInfoKHR` becomes `VkTimelineSemaphoreSubmitInfo`,
  which has the same layout.
- A semaphore exported as a D3D12 fence is made a timeline semaphore, as
  Proton makes it. It is a plain host timeline, without Proton's
  shared-memory emulation of D3D12 fences. The copies go to scratch
  memory, and the guest's own chain is never written.

**Handles** (inferred, minwine's).

- **NT handles.** The first `vkGet*Win32HandleKHR` exports the object
  through the host's `vkGet*FdKHR`. The host keeps that descriptor in a
  shared GPU object, and every request returns a new handle to that
  object.
  - The object types are `DxgkSharedResource` and `DxgkSharedSyncObject`.
    These names are recalled, not observed by a native run.
  - The access is the requested `dwAccess`, or `GENERIC_ALL` when none is
    given. `bInheritHandle` comes from `SECURITY_ATTRIBUTES`.
  - The name is the Win32 name under `\BaseNamedObjects\` for `Global\`,
    otherwise under the session's directory, as an event's name is.
  - The object lives while a handle refers to it or while the exporting
    Vulkan object lives; the engine keeps it until `vkFree*` or
    `vkDestroy*`.
  - Closing the last handle closes the descriptor, `NtDuplicateObject`
    gives another handle, and opening by name finds it. It cannot be
    waited on.
  - It does not cross into a child process: an inheritable one fails
    child creation, as a job's handle does (D282), and a duplicate of it
    for a child is NULL.
- **KMT handles** are `0x4000_0000 + 4n`, one per exported object, held in
  the engine's table until the object is freed. Bit 30 is set so that
  vkd3d-proton reads them as KMT handles, as it does above.
- **Scope.** Sharing stays within the process. There is no cross-process
  sharing, and the D3DKMT functions that open shared objects (gdi32's
  `D3DKMTOpenResourceFromNtHandle` and
  `D3DKMTOpenSyncObjectFromNtHandle`) are unchanged.

**Result codes** (inferred).

| Case | Result |
|---|---|
| a `Get` of a type that was not exported, or of an object that was not exported | `VK_ERROR_UNKNOWN` (Proton's) |
| an import of a handle or name that names no object of the class | `VK_ERROR_INVALID_EXTERNAL_HANDLE` |
| a name already in use at the first `Get` | `VK_ERROR_OUT_OF_HOST_MEMORY` |

**Gate and direct calls (amends D754 and D827's published set).**

- The new commands are served by the gate: the Win32 `Get`/`Import`
  commands, `vkGetMemoryWin32HandlePropertiesKHR` (the device-local
  memory types; inferred), the external properties queries and
  `vkGetPhysicalDeviceImageFormatProperties2`.
- A second group of commands carries handle types in its structures:
  `vkQueueSubmit`, `vkCreateBuffer`, `vkCreateImage`, `vkAllocateMemory`,
  `vkFreeMemory`, `vkCreate/DestroySemaphore`, `vkCreate/DestroyFence` and
  `vkGetDevice*MemoryRequirements`.
  - These stay direct for a device that enabled none of the three
    extensions.
  - A device that enabled one gets no direct call for them: its
    directory words stay 0, and the gate rewrites the structures.
  - Gating them for every device would have cost every program the gate
    on its submits and creations.

## Consequences

- vkd3d-proton's shared heaps and fences, and DXVK's shared resources,
  work within a process. Case `m11_vulkan_win32_handles` passes on RADV:
  memory is shared through an NT handle, a duplicate, a name and a KMT
  handle, and a D3D12-fence timeline semaphore takes values from
  `vkSignalSemaphore` and from a submit.
- DXVK and vkd3d-proton enable these extensions when offered. Their
  devices take the gate for the commands listed above, which are not
  per-draw commands. No benchmark was run for this change.
- The NT layer gains a generic object (`nt-layer::gpushare`) that keeps a
  host descriptor. It holds nothing specific to Vulkan.

## Ruled out

- Proton's D3D12 fence emulation over shared memory.
- Cross-process sharing.
- Serving the D3DKMT open-from-handle functions.
- Gating every device's creations and submits.
