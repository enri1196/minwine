# D1022. M11: amdxcffx64.dll 4.1.1, pinned, fetched by the user, never shipped

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** D1023, D1056
- **Superseded by:** —

AMD's FSR 4 provider DLL, `amdxcffx64.dll` version 4.1.1, is a pinned,
unmodified component that the user installs with a minwine command. minwine
downloads it, checks it against its pinned hash, and uses it as the
provider behind `amdxc64.dll` (D1021). It is never part of minwine's
package, its prefix template or the repository. The user chose a pinned
user download on 2026-12-21.

## The pin

- **Version.** 4.1.1, the newest provider listed. It exports exactly
  `UpdateFfxApiProvider` and `UpdateFfxApiProviderEx`.
- **The DLL.** 65,657,608 bytes:
  - SHA-256 `4e7dc37aebea3a90e3d3cc43e24cb2b54176b2535315f20dbe63b3b7cfc56b1e`;
  - MD5 `398EA93C15D554EFB7ECE1F4CD057554` (equal to the mirror manifest's).
- **The download.** An xz file of 14,104,760 bytes, SHA-256
  `5de9b6d9f5475a0f2622e4cbce88cde46c68929d9bd0bbc353c70056997bb771`,
  from
  `https://loathingKernel.github.io/proton-upscalers/amdxcffx64_v4.1.1_398EA93C15D554EFB7ECE1F4CD057554.xz`.
  - This is the mirror that umu-protonfixes uses for Proton-GE and
    proton-cachyos (`fsr_40_drv` in its `manifest.json`).
  - AMD's own address (`download.amd.com/dir/bin/amdxcffx64.dll/<id>/`)
    answered 404 on 2026-12-21, so it is not used.
- **Both hashes are checked.** The download is rejected unless the xz file
  and the unpacked DLL both match. A copy the user already has (from an
  Adrenalin installation) may be installed instead, under the same DLL
  hash.
- **What it imports.** `dxgi`, `wintrust`, `version`, `crypt32`, `kernel32`,
  `msvcp140`, `winmm`, `vcruntime140`, `vcruntime140_1` and the
  `api-ms-win-crt-*` sets, all of them minwine's. Missing exports are found
  with `api-status --corpus` over the DLL.

## Licence: the user fetches it

`amdxcffx64.dll` is a component of AMD's Windows display driver, under AMD's
driver licence. That licence grants no redistribution. Proton's forks
download it on the user's side for the same reason (Proton-EM's release
notes say so). Consequences:

- `cargo xtask package` and the Steam compatibility tool never include it.
- minwine never downloads it on its own, not even under `--steam`: only the
  install command does, when the user runs it.
- The command names the file, the source, the size and AMD's licence
  before it downloads.
- The installed copy lives in minwine's per-user data directory, outside
  every prefix, and is shown in a prefix's System32 only on an AMD host,
  like the vendor DLLs of D848.

## What this rules out

- Any other version without a new entry: a newer provider is a new pin.
- Taking the DLL from an unpinned address, or without its hash check.
