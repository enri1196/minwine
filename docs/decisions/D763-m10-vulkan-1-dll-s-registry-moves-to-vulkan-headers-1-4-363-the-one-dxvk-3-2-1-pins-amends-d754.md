# D763. M10: vulkan-1.dll's registry moves to Vulkan-Headers 1.4.363, the one DXVK 3.2.1 pins (amends D754)

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask vk-gen` reads `vk.xml` of Vulkan-Headers
1.4.363 (commit `6802bb4733b63ed5efd3adb308a6c885ef180ea1`, SHA-256
`55ec60950cfb18c3575dcf5fd52741b2bb70eb1e466408f803a91049973ee6fb`)
instead of 1.3.275. The command table keeps the 677 indexes it had and
appends 165 commands (842 in all). `vulkan-1.dll` exports the core
commands of Vulkan 1.0 to 1.4 (258 names), and minwine reports versions
up to 1.4.363.

## Why now

D754 said the move to a 1.4 registry would come "before a guest asks
for a 1.4 command". DXVK 3.2.1 (D762) asks for something the old
registry cannot name, which is enough:

- DXVK's device creation requires `VK_KHR_load_store_op_none` (its
  `dxvk_device_info.cpp` lists it as a required extension). That
  extension came after 1.3.275.
- D754's filter offers only extensions in the generated table, so under
  the old registry a host driver that has the extension would still hide
  it, and DXVK would refuse the device.

These are read from DXVK's source at the tag
(`docs/m10-evidence/dxvk/README.md`); no run is needed to see them.

## Why this version

- It is the registry DXVK 3.2.1 itself builds against: its
  `include/vulkan` submodule is Vulkan-Headers at the same commit, and
  its `vk.xml` has the same hash.
- It is the registry of the host loader on the development machine
  (Arch `vulkan-headers` 1.4.363), at `/usr/share/vulkan/registry/vk.xml`.
- The licence is unchanged: Apache-2.0 OR MIT.

## What changes with it

- **Generator.** From the 1.4 registries on, a function pointer type's
  name is inside its `<proto>`. `vk-gen` reads it there, so structures
  with a `PFN_vk*` member keep a known size (1263 structures, against
  1258 without this). The same six structures carry function pointers as
  before.
- **Filter.** `VK_NV_external_compute_queue` joins the hidden list. It
  brings a dispatchable handle of its own (`VkExternalComputeQueueNV`)
  that D754's dispatch does not map, so its commands would be
  dispatched as global ones. This is minwine's rule (inferred).
- **Exports.** The 19 core commands of Vulkan 1.4 join the exports, as
  the Khronos loader exports each core version's commands (inferred from
  its documentation, as in D754).
- **Versions.** `vkEnumerateInstanceVersion` and the physical device
  versions are clamped to 1.4.363 instead of 1.3.275. `m10_vulkan_headless`
  checks the new bound.

## Amends D754

This replaces D754's registry pin (`vk.xml` 1.3.275) and its version
clamp, and the export set "core 1.0 to 1.3" becomes "core 1.0 to 1.4".
The indexes D754 assigned are unchanged, as D754 requires.

## Rules out

- Keeping 1.3.275 and offering extensions outside the generated table:
  the filter's whole point is that minwine knows the shapes of what it
  offers.
- A registry newer than the one DXVK pins, until a guest needs one.
