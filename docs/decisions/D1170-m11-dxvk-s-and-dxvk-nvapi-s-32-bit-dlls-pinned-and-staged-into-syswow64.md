# D1170. M11 DXVK's and DXVK-NVAPI's 32-bit DLLs, pinned and staged into SysWOW64 (amends D762, D1080)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`cargo xtask dxvk-stage` and `nvapi-stage` also put the 32-bit DLLs of the
archives that are already pinned into `target/guest/syswow64`, unmodified:
DXVK's d3d8, d3d9, d3d10core, d3d11 and dxgi, and DXVK-NVAPI's nvapi.dll. They
are what a 32-bit program finds as the system's Direct3D 8 to 11 and NVAPI. No
32-bit vkd3d-proton is staged (D1155).

## Rules

- `xtask/deps.toml` gives each component a `dll32_dir` and a `dlls32` list with
  one SHA-256 per DLL, beside the 64-bit ones. A DLL with another hash stops the
  stage.
- The licence files are the 64-bit set's: one archive, one licence. Each
  `docs/third-party/<component>/SOURCE.txt` names both sets, and a test checks
  that it holds every hash.
- `compattool::staged` lists both sets, so the package, the Steam
  compatibility tool and `package-check` refuse a missing or changed 32-bit DLL as
  they do a 64-bit one.
- `package-check` runs `m11_wow64_d3d_load.exe` from the extracted package: a
  32-bit program loads each of DXVK's DLLs and d3dcompiler_47.dll. It makes no
  device, so it needs neither a Vulkan driver nor a display.

## What this does not do

The DLLs load, but a Direct3D call that needs Vulkan ends the program until
32-bit programs have a vulkan-1.dll. DXVK logs `vkGetInstanceProcAddr not found`
and calls a null function. Its 64-bit build does the same when vulkan-1.dll is
taken away, so this is DXVK's own behaviour and not a 32-bit defect.
