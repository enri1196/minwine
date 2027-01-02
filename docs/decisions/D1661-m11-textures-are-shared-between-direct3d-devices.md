# D1661. M11: textures, keyed mutexes and fences are shared between Direct3D devices (amends D764, D938, D1171)

- **Status:** active
- **Recorded:** 2027-01-02
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

gdi32's D3DKMT functions for resources, keyed mutexes and synchronization objects work on the
shared GPU objects of D938, in both widths. A resource's description is kept with the shared
object, so whoever has a handle can open the texture. Until now these functions were stubs
(D764), and a texture shared by one Direct3D device could not be opened by another.

## Why

The memory of a shared texture crosses through Vulkan (D938). What the texture is (its size,
format, layout) does not: on Windows it is the resource's "private runtime data" in the kernel.
The pinned DXVK 3.2.1 and vkd3d-proton 3.2 use these calls, by their sources:

- **Sharing:** `vkGetMemoryWin32HandleKHR`, `D3DKMTOpenResourceFromNtHandle` or
  `D3DKMTOpenResource2` for a D3DKMT handle, `D3DKMTEscape` to leave the description, then
  `D3DKMTShareObjects` for the program's handle. A texture with a keyed mutex is shared with the
  mutex and its semaphore in one call.
- **Opening:** `D3DKMTQueryResourceInfoFromNtHandle` twice, for the size and for the description,
  then an import of the memory and `D3DKMTOpenResourceFromNtHandle`. By global handle:
  `D3DKMTQueryResourceInfo` and `D3DKMTOpenResource2`.
- **Fences:** `D3DKMTOpenSyncObjectFromNtHandle` and `D3DKMTShareObjects`.

Crimson Desert makes a video's target in Direct3D 12 and opens it in Direct3D 11. The open
failed (`Failed to query resource`), and the game never asked the Media Engine for a picture.
With this, both logos and the menu's background show (2027-01-02).

## The rules

- **One private system call**, `MinwineGpuShare` (290, `docs/abi.md`), on a block that is the
  same in both widths. The objects, their names and their global numbers stay in the NT layer.
- **The description is the payload's.** Every object over the same memory has it. It is at most
  4096 bytes; the two libraries write at most 0x108.
- **`D3DKMTEscape` with type `0x80000000`** sets it. Those libraries define the type
  (`D3DKMT_ESCAPE_UPDATE_RESOURCE_WINE`) for what stands in for the kernel. It is not Windows'. Any other
  escape fails as before and is logged once.
- **Sharing with a name or with others** makes an object of its own over the same payload, which
  has the mutex and the semaphore. Vulkan gets the plain object behind it, so an import and an
  export of one memory are one object.
- **A keyed mutex** is an object without a host descriptor: a key, a holder or none, and the
  value that the last release left for the semaphore. A wait notes an event in the same call
  that finds the mutex taken, so no release is missed.
- **Global (KMT) handles** are `0x4000_0000 + 4n`, one per object of any kind, never used again.
  They moved from the Vulkan engine to the NT layer, so gdi32 and Vulkan mean the same object.
- **Child processes.** A resource and a synchronization object cross at a child's creation, by
  inheritance or as a duplicate (bootstrap record 23): the descriptor, the description and the name.
  This replaces D938's rule that none crosses. The child's own changes of the description are
  its own.
- **Bad arguments.** No such handle is `STATUS_INVALID_HANDLE`, another object
  `STATUS_OBJECT_TYPE_MISMATCH`, too little room `STATUS_BUFFER_TOO_SMALL` with the size. No open
  device, a bad pointer, an unknown global handle or a count other than 1 or 3 is
  `STATUS_INVALID_PARAMETER`.

## Inferred

Learn lists the statuses these functions can return, but not which mistake gives which. The
statuses above are inferred, but for the bad pointer (native run C50). So is the type name
`DxgkSharedKeyedMutexObject`. `tests/guest-progs/m11_mf_engine_probe.c` asks for them (section
`kmt`) and has not run on Windows.

## Left out

- A keyed mutex, and a texture shared with one, do not cross to a child: its creation fails with
  `STATUS_NOT_SUPPORTED`, or the duplicate is NULL, as before. The state would have to lie in
  memory of both processes.
- Opening by name or by global handle in another process, and a duplicate into a process that
  already runs.
- `WAIT_ABANDONED`: a device that goes while it holds a mutex does not let go of it.
- Opening by name through Direct3D: `OpenSharedResourceByName` and `OpenSharedHandleByName` are
  not written in the pinned libraries. DXVK also gives an unnamed handle when the name is taken.
- More than one allocation and driver data: a resource has one allocation and none.
- The security descriptor given to `D3DKMTShareObjects`.
- 32-bit Direct3D 12, which there is none of (D1155).

Cases: `m11_shared_texture` (D3D12 to D3D11 and back, `TransferVideoFrame`, a fence, a keyed mutex,
a global handle, a child process, the error cases) and `m11_wow64_shared_texture`.
