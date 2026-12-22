# D846. M11: the AMD driver identity is a chosen Adrenalin release, 26.11.2, overridable in the prefix

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1062
- **Superseded by:** —

An AMD card's class key (D845) and `atiadlxx.dll` answer as AMD Software:
Adrenalin Edition 26.11.2: `DriverVersion` 32.0.32029.2010 (the Windows
Driver Store Version), driver version 26.20.29.02 and Adrenalin version
26.11.2. The release is chosen, a real one AMD published; it is not
observed on the host (Linux has no Adrenalin). The user chose it on
2026-12-13. A prefix key overrides any value.

## Context

AGS 6.1 reads `ADLVersionsInfoX2` and compares the Radeon Software
version with the game's minimum (22.40.51 in AGS's check). A Windows host
always has a real release; a made-up version would answer checks no real
driver ever answered.

## The decision

- **Source.** AMD's release notes for 26.11.2, "Packaged Contents": "Driver
  Version 26.20.29.02 ... (Windows Driver Store Version 32.0.32029.2010)".
  The URL, date, verbatim excerpt and the page's sha256 are in
  `docs/m11-evidence/amd-adrenalin-26.11.2.md`. The page lists a second
  package (25.10.45.29, 32.0.21045.29003) without saying which products it
  is for; minwine uses the first, which the page offers under "Systems
  with RDNA series graphics products".
- **Where each appears.** `DriverVersion` = 32.0.32029.2010;
  `ADLVersionsInfo(X2).strDriverVer` and the class key's `ReleaseVersion`
  = 26.20.29.02; `strCrimsonVersion` and the class key's
  `RadeonSoftwareVersion` = 26.11.2. `strCatalystVersion` and
  `strCatalystWebLink` are empty: the page publishes neither.
- **No `DriverDate`.** The page publishes no driver date, so the class key
  has no `DriverDate` or `DriverDateData`; none is invented.
- **Override.** The values of
  `HKLM\SOFTWARE\minwine\DisplayDriver\VEN_1002` in the prefix replace
  the class key's values of the same name (compared case-insensitively) or
  are added to it, for every AMD card. The same key form,
  `VEN_10DE`, works for NVIDIA. The override is read when the runtime
  starts.

## Documented, inferred, not observed

- **Documented** (AMD's page): the three version strings and that they
  belong to one release.
- **Documented** (ADL SDK, `adl_structures.h`): the fields of
  `ADLVersionsInfoX2`.
- **Inferred:** that AMD's installer writes `ReleaseVersion` and
  `RadeonSoftwareVersion` into the class key under these names (from
  published registry dumps); the `ProviderName`, "Advanced Micro Devices,
  Inc."; and that `strDriverVer` is the packaging version rather than the
  store version.
- **Not observed:** no native AMD run exists.

## What this rules out

- The host's Mesa or amdgpu version is never turned into an Adrenalin
  number.
- No value is invented where AMD publishes none.
