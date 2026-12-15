# D895. M11 installer slice 3e: the MSI engine's exit, the fixture and the Visual C++ runtime install under msiexec /quiet

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Slice 3 of D874 meets D887's exit, so the MSI engine is done for slice 3.
- **The synthetic package.** `msiexec /i install.msi /quiet` installs the fixture, and `/x` with `/quiet` removes it, in the `m11_msi_install` conformance case.
- **The Visual C++ runtime.** `vc_runtimeMinimum_x64.msi` of the 14.52.37025.0 x64 redistributable installs from the user's copy with `msiexec /i vc_runtimeMinimum_x64.msi /quiet NOVSUI=1 MSIFASTINSTALL=7`. It ran under the System32 overlay, as `steam-compat` runs. The self-checking program `tests/guest-progs/m11_msi_vc_runtime.c` makes 84 checks, all passed. Its output is filed under `docs/m11-evidence/msi-engine/`.

Two changes came out of that run:
- where a write to `C:\Windows\System32` goes under the overlay (D894, the user's call);
- registry seed level 16, below.

## The command line

The package can't be installed with `/quiet` alone. Its custom action `CA_LaunchCondition_4.3643236F_FC70_11D3_A536_0090278A1BB8` (type 19, sequence 799) stops the install with "To install this product, please run Setup.exe", unless one of these holds:
- `ADDEPLOY`, `NOVSUI`, `VSEXTUI` or `ADVERTISED` is 1;
- `ProductState` is 1 or more.

The bundle passes `NOVSUI=1` and `MSIFASTINSTALL=7` to each of its packages (the `MsiProperty` rows of its BurnManifest, `c0-0` of `VC_redist.x64.exe`). The exit command passes the same two properties. Without them, minwine's install fails with 1603 at that action, which is what the condition says Windows does too. No native run was made of it.

The package's external `cab1.cab` is the bundle's payload `a4` (`packages\vcRuntimeMinimum_amd64\cab1.cab` in the manifest). It sits beside the package, as Burn lays it out.

## Seed level 16: `PROCESSOR_ARCHITECTURE`

`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment` gets `PROCESSOR_ARCHITECTURE` = `AMD64` (`REG_SZ`), at registry seed level 16 (`crates/registry/src/seed.rs`). Two AppSearches read it with a `RegLocator` row:
- the runtime package's `ARM64CHECK`, which conditions every file's component (`ARM64CHECK <> "ARM64"`);
- the fixture's `ARCH`.

Native run 49606840429 shows `ARCH` = `AMD64`. D893 left this as a follow-up, with an expected failure (D533) on `install-app-search`. The expected failure is gone.

The key's other values (`NUMBER_OF_PROCESSORS`, `PROCESSOR_IDENTIFIER`, `PROCESSOR_LEVEL`, ...) describe the host's processor. They are not seeded.

## What the run shows

- **The execute sequence.** The whole sequence runs, including `FindRelatedProducts` over the two `Upgrade` rows, `RemoveExistingProducts`, the two type 19 actions (their conditions false) and `RegisterUser` (no effect, D892).
- **Files.** minwine's own `msvcp140.dll`, `vcruntime140.dll` and `vcruntime140_1.dll` carry the package's version and language (D855), so they are kept (D891's versioning rules).
  - minwine's `msvcp140_2.dll` has no version resource. The install replaces it, in the prefix's System32 (D894), but a read still finds minwine's.
  - The other 8 DLLs land in the prefix's System32 with Microsoft's bytes. They are what loads for those names (D859).
  - The overlay directory is unchanged, byte for byte.
- **Registry.** Every value of the `Registry` table is written in the view its component asks for: the runtime key, `DevDiv\VC\Servicing`, and the WiX dependency provider key under `SOFTWARE\Classes\Installer\Dependencies`. The product is registered in D892's layout: the `Uninstall` key, `MsiGetProductInfo`, and the upgrade code.
- **The two rows named `-`.** These are `SOFTWARE\Microsoft\Updates\<ProductName>`. They create nothing at install, because the Registry table's `-` only deletes a key at uninstall.
- **A repeat install** of the same package exits 0.

## Uninstall

`msiexec /x {CE16724D-0E59-47A4-9E10-6C836A8C069D} /quiet` fails with 1603 and rolls back.

On removal, the sequence runs `WixDependencyCheck` (condition `(REMOVE OR MsiPatchRemovalList) AND NOT (UPGRADINGPRODUCTCODE OR IGNOREDEPENDENCIES="ALL")`). It is a type 1 custom action in the `WixDepCA` DLL. D891 leaves DLL custom actions to slice 4, so minwine fails it visibly.

With `IGNOREDEPENDENCIES=ALL`, the property the condition names, the uninstall completes:
- the package's files go;
- minwine's own DLLs stay, because they are the overlay's;
- the values go, the seeded `VC\Runtimes\X64` values included, as Windows removes a component's values.

After that, a program that checks the runtime key finds it empty, though minwine's DLLs are still there. Windows behaves the same after an uninstall.

## Not covered

- `vc_runtimeAdditional_x64.msi`, the bundle itself (Burn), and DLL custom actions. Those are slice 4 or later (D874, D891).
- Running a program against Microsoft's DLLs in the prefix. The run checks their files and versions only.
- No native run of the runtime package was made. Its expected results come from the package's own tables and Microsoft's documentation of them.
