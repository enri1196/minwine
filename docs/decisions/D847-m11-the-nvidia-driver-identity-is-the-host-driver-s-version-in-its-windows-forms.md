# D847. M11: the NVIDIA driver identity is the host driver's version in its Windows forms

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1080
- **Superseded by:** —

An NVIDIA card under NVIDIA's own driver gets the host driver's real
version, read read-only from `/sys/module/nvidia/version` (else the
"Kernel Module" line of `/proc/driver/nvidia/version`). It is written in
its Windows forms. For 565.77 the forms are: `NvU32` 56577, branch
`r565_00`, and the class key's `DriverVersion` 32.0.15.6577. NVIDIA ships
one version number on both systems, so no release is chosen for NVIDIA.
The user asked for this on 2026-12-13.

## The mapping

- **`NvU32`.** Major times 100, plus the minor: 565.77 gives 56577.
- **Three-digit minors.** A Linux minor of three digits (570.124.04) is
  taken as 99, since Windows minors have two digits: 57099.
- **`DriverVersion`.** `32.0.{10 + v / 10000}.{v % 10000:04}`, so 56577
  gives 32.0.15.6577.
- **The reverse.** `nvapi64.dll` reads the `NvU32` back from the class
  key: the third field's last digit and the fourth field.
- **Branch.** `r{major}_00`.

## Documented, inferred, not observed

- **Documented** (NVAPI's public `nvapi.h`): `NvAPI_SYS_GetDriverAndBranchVersion`
  returns the version as an `NvU32` "in the form of" 56577 for 565.77, and
  the branch as an `NvAPI_ShortString`.
- **Inferred** from published Windows installs, not observed:
  - the `DriverVersion` form 32.0.1X.YYYY, with the last five digits being the `NvU32`;
  - the branch form `r<major>_00`;
  - the clamp of a three-digit minor to 99;
  - `ProviderName` "NVIDIA";
  - `NvAPI_GetInterfaceVersionString`'s "NVidia Complete Version 1.10";
  - `GetPCIIdentifiers`' device id with the vendor in its low half.
- **Not observed:** no NVIDIA hardware was available for this work. Neither
  this host nor GitHub's Windows runners have one.

## Consequences

- Linux exposes no VRAM size for NVIDIA cards without NVML, so their class
  key has no `HardwareInformation.qwMemorySize`. In that case
  `NvAPI_GPU_GetPhysicalFrameBufferSize` returns `NVAPI_NOT_SUPPORTED`.
- The card's name is the `Model` line of the NVIDIA driver's
  `/proc/driver/nvidia/gpus/*/information`; without it, minwine uses
  "NVIDIA Graphics Device".
