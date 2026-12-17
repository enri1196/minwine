# D948. M11: vkd3d-proton's shader cache, one folder per GPU, set by vulkan-1.dll's vkCreateDevice (amends D754, D814)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

When `vkCreateDevice` succeeds and the guest's `VKD3D_SHADER_CACHE_PATH`
is set, minwine's `vulkan-1.dll` points the variable at a folder of the
device's GPU, `<base>\<vendor>-<device>`, and creates that folder if it is
missing. The names are the GPU's Vulkan vendor and device ids in lowercase
hex, at least 4 digits each (`1002-7550`, `10de-2684`). vkd3d-proton then
keeps one cache file per GPU instead of one shared by every GPU. The game
still sees every adapter, as on Windows. The user chose a cache folder per
GPU on 2026-12-17.

## Context

A tester ran Clair Obscur: Expedition 33 under Steam on an NVIDIA card with
an AMD iGPU (RADV). The game creates three Direct3D 12 devices in a row:
NVIDIA, the iGPU, then NVIDIA again. vkd3d-proton 3.2 (pinned and
unmodified, D765) keeps one cache file per program,
`<VKD3D_SHADER_CACHE_PATH>\vkd3d-proton.<exe>.cache`, for every device.
Its cache checks the GPU's vendor and device ids, the driver and the
pipeline cache UUID. The iGPU device found the NVIDIA file invalid,
logged `Write cache is invalid (hr #887e0001), nuking it.` and `Cannot
load existing on-disk cache due to driver version mismatch.`, and deleted
it. So the NVIDIA cache was lost at every launch.

vkd3d-proton's upstream source at tag v3.2 (read for behaviour only, D1)
shows where the value is read:

- `vkd3d_pipeline_library_init_disk_cache` (`libs/vkd3d/cache.c`) reads
  `VKD3D_SHADER_CACHE_PATH` through `vkd3d_get_env_var`. That is
  `GetEnvironmentVariableA` on Windows, into a `MAX_PATH` (260 byte)
  buffer.
- `d3d12_device_init` calls it for each new device, after
  `vkd3d_create_vk_device` has called `vkCreateDevice`, on the same thread.
- `vkd3d_create_device` holds `d3d12_device_map_mutex` across the whole
  creation. So two vkd3d-proton devices are never created at the same
  time.
- It does not create the folder. It only maps the `/`-rooted host paths
  it accepts to `Z:\`.

Local runs on this machine reproduce the bug and show the fix. The host
has an RX 9070 XT (`1002:7550`) and a Radeon 610M (`1002:13c0`), both
RADV. Before the change, both runs printed the tester's two lines; after
it, neither did, and each GPU's file stayed in its own folder across
runs: `docs/m11-evidence/shader-cache-per-gpu/local-runs.txt`. The
program is `cache_gpus.c` in the same folder.

## The rules

- **When.** After a successful `vkCreateDevice`, on the creating thread.
  vkd3d-proton reads the value later in the same creation, so each device
  reads its own GPU's folder. An SRW lock in the DLL covers two threads
  creating devices at once.
- **The base.** `<base>` is the value found when the first device was
  created: what minwine set under Steam (`shadercache/<appid>/vkd3d-proton`,
  D814), a launch option or `--env`. The DLL remembers it while the
  variable still holds the value the DLL set. If the program sets the
  variable itself, its value becomes the base.
- **The separator.** A base that starts with `/` (a host path, which
  vkd3d-proton takes as `Z:`) gets `/`. Any other base gets `\`, and none
  is added when the base already ends with one. The folder is created
  through `CreateDirectoryW`, with a `/`-rooted path as `Z:` plus the
  path.
- **When nothing changes.**
  - An unset or empty variable stays as it is, and vkd3d-proton uses its
    own default (the working directory).
  - A value of more than 259 characters stays as it is (vkd3d-proton
    reads such a value as unset).
  - When the folder cannot be made, or the joined path would pass 259
    characters, the value is set back to `<base>`.
- **Whose ids.** The ids come from `vkGetPhysicalDeviceProperties`. Two
  identical cards share a folder, and with the same driver their caches
  are the same. A driver update keeps the folder: vkd3d-proton finds the
  old file invalid and replaces it, as it did before.
- **In code.** The generated `vkCreateDevice` thunk is no longer
  exported. `vk-gen`'s `WRAPPED` list names it. `lib.rs` exports the
  wrapper, which calls the thunk and then `cache::device_created`.
  `vulkan-1.dll` now imports `RtlAcquireSRWLockExclusive` and
  `RtlReleaseSRWLockExclusive` from ntdll, and `GetEnvironmentVariableW`,
  `SetEnvironmentVariableW`, `CreateDirectoryW` and `GetLastError` from
  kernelbase. Its import direction in `check-guest-binaries` allows both.
  The path rules are host-tested in `nt_types::vulkan::shader_cache`.

## DXVK

DXVK 3.2.1 is not affected. Its shader cache (`DXVK_SHADER_CACHE_PATH`,
`<hash>.dxvk.lut` and `.dxvk.bin`, `src/dxvk/dxvk_shader_cache.cpp` at tag
v3.2.1, read for behaviour only) holds DXVK's own shader IR, which does
not depend on the GPU. Its header checks only the DXVK version. It is one
process-wide instance, not one per device. The rest is left to the
drivers' own caches (Mesa's and NVIDIA's), which already key on the GPU.
So D814's DXVK folder is unchanged.

## What this amends

- **D754.** `vulkan-1.dll` is no longer import-free. `vkCreateDevice` is
  the one command whose export is a hand-written wrapper over its
  generated thunk.
- **D814.** vkd3d-proton's cache folder under Steam's launch,
  `<shader path>/vkd3d-proton/`, now holds one subfolder per GPU.

## Ruled out

- **Patching vkd3d-proton** to name its file after the GPU. Reused
  components are never modified (D89, D765).
- **Hiding the iGPU** from the game. On Windows the game sees every
  adapter, and that is what the user chose to keep.
- **Setting the variable from the host.** The guest environment is a
  block in guest memory that ntdll changes under the PEB lock. Only guest
  code can change it safely.
- **Changing `GetEnvironmentVariable`** to answer per thread. That would
  put a vkd3d-proton rule into kernelbase for every program.
- **A folder named by `pipelineCacheUUID`.** It changes with every driver
  update and would leave a dead folder behind each time.

## Risks

- **DXVK and vkd3d-proton at once.** If a DXVK device on one thread is
  created between a vkd3d-proton device's `vkCreateDevice` and its read
  of the variable on another thread, the vkd3d-proton device reads the
  DXVK device's GPU folder. vkd3d-proton then finds that file invalid,
  as it did before this change. No game is known to do this.
- **A program that reads `VKD3D_SHADER_CACHE_PATH` itself** sees the
  folder of the last GPU it created a device on. The variable is
  vkd3d-proton's, so no program depends on it on Windows.
- **Old caches.** A cache file left at `<base>` by a launch before this
  change is no longer read. Each GPU builds its own again.
