# D856. M11: DXVK_ENABLE_NVAPI=1 in the guest environment where nvapi64.dll is present (amends D762, D848)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1062
- **Superseded by:** —

When minwine provides `nvapi64.dll` (D848: an NVIDIA card under NVIDIA's
driver with a readable driver version), the process environment it builds
for the guest holds `DXVK_ENABLE_NVAPI=1`, so DXVK's DXGI reports the
NVIDIA card as NVIDIA (vendor id 0x10DE) instead of hiding it behind an AMD
id. With no such card the variable is not set. The user asked for this on
2026-12-13, closing D848's open item, and left the mechanism to the
implementation.

## Context

DXVK 3.2.1 (`src/dxgi/dxgi_options.cpp`) sets `hideNvidiaGpu` to
`!isNvapiEnabled()`, where `isNvapiEnabled()` is the environment variable
`DXVK_ENABLE_NVAPI` equal to `1` (read through `GetEnvironmentVariableW`,
`src/util/util_env.cpp`). Then a `dxgi.hideNvidiaGpu` from DXVK's
built-in app profiles or the user's configuration replaces it. With
the default, an NVIDIA host showed DXGI an AMD vendor id (0x1002) while
D848 hid `atiadlxx.dll` and offered `nvapi64.dll`, so a game such as The Last
of Us Part I would take its AMD path with no AMD library (D848, "Open").

## The mechanism

- **The variable, not a configuration.** `DXVK_ENABLE_NVAPI=1` is the
  switch DXVK itself provides for this case (Proton sets it the same way
  when it enables NVAPI). It keeps DXVK's own per-game profiles, which a
  `DXVK_CONFIG` or a `dxvk.conf` value would override, and it does not
  clash with a user's or a benchmark's own `DXVK_CONFIG` (D819, D827). No
  file is written anywhere, the game's folder included.
- **Where.** `runtime::run` builds the first process's environment from
  `display_devices::host_driver_environment()` followed by the run's own
  variables (`--env`, the launcher's), which replace it on a matching
  name (`loader::process::environment`). Child processes inherit the
  block (D278). The rule, `display_devices::driver_environment`, asks
  `gpu_driver::driver_files` the same question that decides whether
  `nvapi64.dll` is hidden, so the two cannot disagree; it reads the same
  host identity (`platform::gpu::host`, `MINWINE_TEST_GPUS` in tests).
- **No game or Steam condition.** The gate is only D848's.
- **vkd3d-proton 3.2** has no setting of its own: its D3D12 device takes the
  adapter DXGI gives it and matches it to a Vulkan device by LUID and PCI
  ids (`libs/d3d12core/main.c`), so DXVK's answer covers Direct3D 12 too.
- **Direct3D 9** in DXVK does not hide NVIDIA cards by default; nothing
  changes there.

## Consequences

- A guest sees a variable Windows does not have. It is named in
  `docs/abi.md`, and a user can override it (`--env DXVK_ENABLE_NVAPI=0`).
- DXVK also uses `isNvapiEnabled()` to allow HDR for Unreal Engine 4
  Direct3D 11 games; on an NVIDIA host with HDR enabled in DXVK, that is
  allowed now, as under Proton with NVAPI enabled.
- A game that goes on to call NVAPI functions minwine's `nvapi64.dll`
  lacks gets NULL from `nvapi_QueryInterface` and a log line (D848).
- `tests/guest-progs/m11_gpu_driver.c` prints `env-dxvk-enable-nvapi` and
  checks it against `nvapi64.dll`'s presence: `1` in `m11_gpu_driver` (the
  NVIDIA card under 565.77), absent in `m11_gpu_driver_absent` (nouveau)
  and in the new `m11_gpu_driver_amd` (one AMD card). A host test covers
  the rule (`dxvk_learns_of_nvapi_only_where_nvapi64_is_present`).

## Rules out

- A `dxvk.conf` or `DXVK_CONFIG` written or set by minwine, and anything
  written into a game's folder.
- Setting the variable on a host without `nvapi64.dll` (an AMD, Intel or
  nouveau host), where DXVK's default stays.
- Patching DXVK (D762: it stays unmodified; this only sets a variable it
  reads).
