# D1062. M11: display devices read at the first use that needs them (amends D845, D846, D848, D856)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** A process no longer reads the host's graphics cards, the
monitors' EDIDs and the prefix's driver override at start-up. What they
decide is computed once, at the first use that can see it:

- **the device keys** (monitors' `Device Parameters`, D825; display class
  keys, D845), at the first open or create of a registry name that can be
  one;
- **the hidden `System32` files** (D848, D1021), at the first lookup of one
  of the vendor DLL names in `System32`, or the first listing of `System32`;
- **`DXVK_ENABLE_NVAPI`** (D856), still at start-up, since the environment
  block is made then, but the cards are read for it only on a host with an
  NVIDIA driver version. Without one `nvapi64.dll` is hidden whatever the
  cards are (D847, D848).

## Why

Every process paid for it, each `CreateProcess` child too: about 1.6 ms in a
child. Most was opening the prefix's registry store, only to look for
`HKLM\SOFTWARE\minwine\DisplayDriver`; the rest was sysfs and parsing
libdrm's `amdgpu.ids`. Most processes never look at any of it.

## How

- `NtLayer::set_device_keys` takes a function, kept in
  `nt_layer::registry::Registry`. `device_at`, the only way to a device key,
  first looks at the name's last component (`Device Parameters` or four
  digits), then at the whole name (`DeviceKey::may_name`), and only then runs
  it. Every key the runtime makes satisfies `may_name`; a unit test and a
  debug assertion check it.
- **No re-entrancy.** The function gets the registry it runs in, for the
  override values (`Registry::machine_values`), and is taken out before it
  runs. That read goes to the hive directly, not through `device_at`, and no
  second lock is taken.
- `Vfs::hide_system32` takes the candidate names and a function. Path queries
  run without the NT-layer lock, so the function reads only the host and may
  not call the NT layer. Concurrent first lookups wait for one decision.

## What changes

Names, values, order and statuses are the same as before. Two times of
reading move:

- **The override** is read at the first open of a device key instead of the
  process's start. A program that changes
  `HKLM\SOFTWARE\minwine\DisplayDriver` before its first look sees its own
  change; before, only the next process did. The key is minwine's own, meant
  for the user to set beforehand.
- **EDIDs and cards** are the ones present at the first use, once per
  process, as before.

## Tests

- nt-layer: other names, the same names under other keys and other classes
  compute nothing; a device name computes once, found or not; the override is
  read from inside; a device name can be the process's first registry use;
  the hidden files are decided once, by a lookup or a listing.
- runtime: set-up reads no card; every served key and hidden file is one the
  NT layer asks for.
- Conformance, unchanged: `m11_gpu_driver`, `_amd`, `_absent`,
  `m11_amdxc64`, `_absent`, `_fsr`, `_fsr_off`, `m11_setupapi`,
  `gdi_display`, `m10_dxgi_factory`, `m9_registry`, `m9_createprocess`.
- A system call trace of `bench_startup.exe` and `bench_create_process.exe`
  opens nothing under `/sys/class/drm`, no `amdgpu.ids` and no registry hive
  beyond the 32 bytes D1061 reads.

## Measured

Release builds, interleaved, on a Ryzen 7 9800X3D with an AMD card, against
the commit before (D1061):

| | before | after |
|---|---|---|
| `minwine run bench_startup.exe` (200 runs, median) | 4.98 ms | 3.66 ms |
| `create-process`, per operation (40 runs, median) | 4.90 ms | 3.33 ms |

## Rules out

- Passing the parent's result to the child: a child that needs it computes
  it, and most do not.
- A device key outside `DeviceKey::may_name`'s names: a new kind extends that
  function.
